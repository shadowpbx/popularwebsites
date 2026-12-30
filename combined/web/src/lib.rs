//! One packed snapshot per worker, with reusable input and output buffers.
use atlas_combined::{Hit, Index, Mode, Sort};
use std::{
    cell::{OnceCell, RefCell},
    fmt::Write,
};
#[path = "../wire.rs"]
mod wire;
use wire::*;

const MAX_INPUT: usize = 8192;
thread_local! {
    static STAGE:RefCell<Vec<u8>>=const {RefCell::new(Vec::new())};
    static OPEN:OnceCell<Option<Index<'static>>>=const {OnceCell::new()};
    static INPUT:RefCell<[u8;MAX_INPUT]>=const {RefCell::new([0;MAX_INPUT])};
    static CHARS:RefCell<[u16;UNITS]>=const {RefCell::new([0;UNITS])};
    static OUTPUT:RefCell<String>=const {RefCell::new(String::new())};
}

/// For the raw .idx workflow, copy the file at this offset and call open_index.
#[no_mangle]
pub extern "C" fn allocate(n: usize) -> *mut u8 {
    if !(29..=atlas_combined::MAX_FILE).contains(&n) || OPEN.with(|s| s.get().is_some()) {
        return std::ptr::null_mut();
    }
    STAGE.with_borrow_mut(|data| {
        if !data.is_empty() {
            return std::ptr::null_mut();
        }
        data.resize(n, 0);
        data.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn block_buffer() -> *mut u16 {
    CHARS.with_borrow_mut(|b| b.as_mut_ptr())
}
const DIGITS: [u8; 256] = {
    let mut map = [255; 256];
    let mut n = 0;
    let mut i = 0;
    while i < 256 {
        if allowed(i as u8) {
            map[i] = n;
            n += 1;
        }
        i += 1;
    }
    map
};
fn unpack(out: &mut [u8], text: &[u16]) -> Option<()> {
    let mut it = text.iter();
    let mut next = || {
        let digit = DIGITS[byte(*it.next()?)? as usize] as u32;
        (digit < RADIX).then_some(digit)
    };
    let mut state = next()? * RADIX * RADIX + next()? * RADIX + next()?;
    if !(BASE..BASE * RADIX).contains(&state) {
        return None;
    }
    for x in out {
        *x = state as u8;
        state >>= 8;
        while state < BASE {
            state = state * RADIX + next()?;
        }
    }
    (state == BASE && it.next().is_none()).then_some(())
}
/// Used by the self-contained page only. Decode into the final allocation.
#[no_mangle]
pub extern "C" fn accept_block(pos: usize, n: usize) -> usize {
    if !(3..=UNITS).contains(&n) {
        return 0;
    }
    STAGE.with_borrow_mut(|data| {
        if pos >= data.len() {
            return 0;
        }
        let end = (pos + CHUNK).min(data.len());
        CHARS.with_borrow(|text| {
            if unpack(&mut data[pos..end], &text[..n]).is_some() {
                end
            } else {
                0
            }
        })
    })
}
#[no_mangle]
pub extern "C" fn open_index() -> usize {
    OPEN.with(|slot| {
        // One immutable allocation lives for the lifetime of this instance.
        // A failed load also seals the instance. No repeated leaks on retry.
        let db = slot.get_or_init(|| {
            let raw = STAGE.take();
            Index::open(Box::leak(raw.into_boxed_slice())).ok()
        });
        db.as_ref().map_or(0, Index::len)
    })
}
#[no_mangle]
pub extern "C" fn directory_size() -> usize {
    OPEN.with(|s| {
        s.get()
            .and_then(Option::as_ref)
            .map_or(0, Index::extra_bytes)
    })
}
#[no_mangle]
pub extern "C" fn query_buffer() -> *mut u8 {
    INPUT.with_borrow_mut(|b| b.as_mut_ptr())
}
#[no_mangle]
pub extern "C" fn response_buffer() -> *const u8 {
    OUTPUT.with_borrow(|o| o.as_ptr())
}

fn rows(out: &mut String, hits: Vec<Hit>) {
    for h in hits {
        writeln!(
            out,
            "{}\t{}\t{}",
            h.signals.tranco,
            h.name,
            h.signals.crux()
        )
        .unwrap();
    }
}

#[no_mangle]
pub extern "C" fn suggest(len: usize, limit: usize) -> usize {
    OUTPUT.with_borrow_mut(|out| {
        out.clear();
        if len > MAX_INPUT || !(1..=100).contains(&limit) {
            return 0;
        }
        OPEN.with(|s| {
            INPUT.with_borrow(|b| {
                if let (Some(db), Ok(q)) = (
                    s.get().and_then(Option::as_ref),
                    std::str::from_utf8(&b[..len]),
                ) {
                    rows(out, db.suggest(q, limit));
                }
            })
        });
        out.len()
    })
}

/// 'after' is an opaque integer cursor represented exactly by JS Number.
#[no_mangle]
pub extern "C" fn query(len: usize, mode: usize, sort: usize, after: f64, limit: usize) -> usize {
    OUTPUT.with_borrow_mut(|out| {
        out.clear();
        let ok = OPEN.with(|s| {
            INPUT.with_borrow(|b| {
                let db = s.get()?.as_ref()?;
                let mode = *[Mode::Prefix, Mode::Exact, Mode::Contains, Mode::Rank].get(mode)?;
                let sort = *[Sort::Relevance, Sort::Alphabetical, Sort::Tranco].get(sort)?;
                if !after.is_finite() || after as u64 as f64 != after {
                    return None;
                }
                let text = std::str::from_utf8(b.get(..len)?).ok()?;
                match db.query(text, mode, sort, after as u64, limit) {
                    Ok(answer) => {
                        let page = answer.page;
                        writeln!(
                            out,
                            "{}\t{}\t{}\t{}",
                            page.total, answer.mode as u8, answer.term, page.next
                        )
                        .unwrap();
                        rows(out, page.rows);
                    }
                    Err(e) => write!(out, "error\t{e}").unwrap(),
                }
                Some(())
            })
        });
        if ok.is_none() {
            out.push_str("error\tInvalid search settings.");
        }
        out.len()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn load() {
        let raw =
            std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../domains.idx"))
                .unwrap();
        assert!(allocate(10_000_000).is_null());
        assert!(!allocate(raw.len()).is_null());
        assert!(allocate(raw.len()).is_null());
        STAGE.with_borrow_mut(|v| v.copy_from_slice(&raw));
        assert_eq!(open_index(), 1_613_937);
        assert!(allocate(1000).is_null());
        assert_eq!(open_index(), 1_613_937);
        assert!(directory_size() + raw.len() < 10_000_000);
    }
    fn put(t: &str) -> usize {
        INPUT.with_borrow_mut(|b| b[..t.len()].copy_from_slice(t.as_bytes()));
        t.len()
    }
    fn get(n: usize) -> String {
        OUTPUT.with_borrow(|o| {
            assert_eq!(n, o.len());
            o.clone()
        })
    }
    #[test]
    fn buffer_contract_and_paging() {
        load();
        assert_eq!(get(suggest(put("AMA"), 1)), "30\tamazon.com\t1000\n");
        assert_eq!(get(suggest(put("docs"), 1)), "0\tdocs.google.com\t1000\n");
        assert_eq!(
            get(suggest(put("amazonaws.com"), 1)),
            "3\tamazonaws.com\t0\n"
        );
        for (n, limit) in [(8193, 5), (0, 5), (1, 0), (1, 101)] {
            assert_eq!(suggest(n, limit), 0);
        }
        INPUT.with_borrow_mut(|b| b[0] = 0xff);
        assert_eq!(suggest(1, 5), 0);
        let len = put("ama");
        let a = get(query(len, 0, 0, 0., 10));
        assert!(a.starts_with("1008\t0\tama\t"));
        let cursor = a
            .lines()
            .next()
            .unwrap()
            .split('\t')
            .next_back()
            .unwrap()
            .parse()
            .unwrap();
        let b = get(query(len, 0, 0, cursor, 10));
        assert_eq!(b.lines().count(), 11);
        assert!(b.lines().skip(1).all(|line| !a.contains(line)));
        for bad in [f64::NAN, -1., 0.5, 9_007_199_254_740_992.] {
            assert!(get(query(len, 0, 0, bad, 10)).starts_with("error\t"));
        }
        assert!(get(query(8193, 0, 0, 0., 10)).starts_with("error\t"));
        assert!(get(query(len, 0, 3, 0., 10)).starts_with("error\t"));
        assert!(get(query(len, 9, 0, 0., 10)).starts_with("error\t"));
    }
    #[test]
    fn reject_corrupt_upload() {
        assert_eq!(accept_block(0, 3), 0);
        assert!(!allocate(100).is_null());
        assert_eq!(accept_block(usize::MAX, 3), 0);
        assert_eq!(accept_block(0, 3), 0);
        assert_eq!(accept_block(0, UNITS + 1), 0);
        assert_eq!(open_index(), 0);
        assert!(allocate(100).is_null());
        assert_eq!(suggest(put("ama"), 5), 0);
    }
}
