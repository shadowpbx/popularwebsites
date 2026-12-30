//! Single-instance browser adapter for the same Packed index used by domains.
//! JavaScript supplies the byte buffers and renders the returned text.
use domain_search::{normalize, Packed};
use std::{
    cell::{OnceCell, RefCell},
    collections::BinaryHeap,
    fmt::Write,
};

const PREFIX: u32 = 0;
const EXACT: u32 = 1;
const CONTAINS: u32 = 2;
const RANK: u32 = 3;
const MAX_QUERY: usize = 8192;
type Hit = (u32, Vec<u8>);

thread_local! {
    static STAGING:RefCell<Vec<u8>>=const {RefCell::new(Vec::new())};
    static INDEX:OnceCell<Packed<'static>>=const {OnceCell::new()};
    static INPUT:RefCell<[u8;MAX_QUERY]>=const {RefCell::new([0;MAX_QUERY])};
    static RESPONSE:RefCell<String>=const {RefCell::new(String::new())};
}

/// The worker fills the allocated buffer once, before calling open_index.
#[no_mangle]
pub extern "C" fn allocate(size: usize) -> *mut u8 {
    if !(24..=7_740_000).contains(&size) || INDEX.with(|i| i.get().is_some()) {
        return std::ptr::null_mut();
    }
    STAGING.with_borrow_mut(|v| {
        v.resize(size, 0);
        v.as_mut_ptr()
    })
}

#[no_mangle]
pub extern "C" fn open_index() -> usize {
    INDEX.with(|store| {
        if let Some(p) = store.get() {
            return p.len();
        }
        let bytes = STAGING.take();
        if bytes.is_empty() {
            return 0;
        }
        // A worker owns exactly one immutable snapshot for its lifetime.
        // Terminating the worker frees the entire WebAssembly instance.
        let Ok(index) = Packed::from_bytes(Box::leak(bytes.into_boxed_slice())) else {
            return 0;
        };
        let n = index.len();
        let _ = store.set(index);
        n
    })
}

#[no_mangle]
pub extern "C" fn directory_size() -> usize {
    INDEX.with(|s| s.get().map_or(0, Packed::extra_bytes))
}

#[no_mangle]
pub extern "C" fn query_buffer() -> *mut u8 {
    INPUT.with_borrow_mut(|b| b.as_mut_ptr())
}
#[no_mangle]
pub extern "C" fn response_buffer() -> *const u8 {
    RESPONSE.with_borrow(|out| out.as_ptr())
}

struct Request<'a> {
    text: &'a str,
    mode: u32,
    alpha: bool,
    offset: usize,
    after: u32,
    limit: usize,
}

struct Results {
    total: usize,
    mode: u32,
    term: String,
    rows: Vec<Hit>,
}

fn top(p: &Packed<'_>, q: &Request<'_>) -> Vec<Hit> {
    let stop = (q.offset + q.limit).min(p.len());
    let mut rows = Vec::with_capacity(q.limit);
    if q.alpha {
        let mut i = 0;
        p.prefix(b"", stop, |k, r| {
            if i >= q.offset {
                rows.push((r, k.to_vec()));
            }
            i += 1;
        });
    } else if stop <= 8192 {
        for r in q.offset + 1..=stop {
            if let Some(k) = p.at_rank(r as u32) {
                rows.push((r as u32, k));
            }
        }
    } else {
        p.walk(|k, r| {
            if (q.offset + 1..=stop).contains(&(r as usize)) {
                rows.push((r, k.to_vec()));
            }
            rows.len() < q.limit
        });
        rows.sort_unstable_by_key(|x| x.0);
    }
    rows
}

// Keep a single page of names, including for searches matching the entire list.
// A rank cursor retrieves the next page without holding earlier match sets.
fn collect(p: &Packed<'_>, q: &Request<'_>, mode: u32, key: &[u8]) -> (usize, Vec<Hit>) {
    if mode == PREFIX && q.offset == 0 && q.after == 0 {
        if let Some(total) = p.short_prefix_count(key) {
            let rows = if q.alpha {
                let mut rows = Vec::with_capacity(q.limit.min(total));
                p.prefix(key, q.limit, |k, r| rows.push((r, k.to_vec())));
                rows
            } else {
                p.best(key, false, q.limit)
            };
            return (total, rows);
        }
    }
    let mut best = BinaryHeap::<Hit>::new();
    let mut alpha = Vec::new();
    let mut count = 0;
    let mut hit = |name: &[u8], rank: u32| {
        count += 1;
        if q.alpha {
            if count > q.offset && alpha.len() < q.limit {
                alpha.push((rank, name.to_vec()));
            }
        } else if rank > q.after {
            if best.len() < q.limit {
                best.push((rank, name.to_vec()));
            } else if best.peek().is_some_and(|x| rank < x.0) {
                *best.peek_mut().unwrap() = (rank, name.to_vec());
            }
        }
    };
    if mode == CONTAINS {
        p.containing(key, |k, r| {
            hit(k, r);
            true
        });
    } else {
        p.prefix(key, usize::MAX, &mut hit);
    }
    (
        count,
        if q.alpha {
            alpha
        } else {
            best.into_sorted_vec()
        },
    )
}

fn rank_number(text: &str, count: usize) -> Result<u32, String> {
    let error = || {
        let mut digits = count.to_string();
        for i in (1..digits.len()).rev().skip(2).step_by(3) {
            digits.insert(i, ',');
        }
        format!("Enter a rank from 1 to {digits}.")
    };
    if text.contains(',') {
        let mut groups = text.split(',');
        let first = groups.next().unwrap_or_default();
        if !(1..=3).contains(&first.len()) || groups.any(|g| g.len() != 3) {
            return Err(error());
        }
    }
    let digits = text.replace(',', "");
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(error());
    }
    digits
        .parse::<u32>()
        .ok()
        .filter(|&r| r >= 1 && r as usize <= count)
        .ok_or_else(error)
}

fn search(p: &Packed<'_>, q: &Request<'_>) -> Result<Results, String> {
    let s = q.text.trim();
    let (mode, part) = if let Some(rank) = s.strip_prefix('#') {
        (RANK, rank.trim())
    } else if s.ends_with('*') && !s.contains('/') {
        (
            if s.starts_with('*') && s.len() > 1 {
                CONTAINS
            } else {
                PREFIX
            },
            s.trim_matches('*'),
        )
    } else {
        (q.mode, s)
    };
    if part.is_empty() && !s.starts_with('#') {
        return Ok(Results {
            total: p.len(),
            mode,
            term: String::new(),
            rows: top(p, q),
        });
    }
    if mode == RANK {
        let r = rank_number(part, p.len())?;
        let name = p.at_rank(r).ok_or("Rank not found")?;
        return Ok(Results {
            total: 1,
            mode,
            term: r.to_string(),
            rows: vec![(r, name)],
        });
    }
    let term = normalize(part, mode == EXACT)
        .map_err(|e| e.to_string())?
        .into_owned();
    let key = term.as_bytes();
    let (total, rows) = if mode == EXACT {
        if let Some(r) = p.exact(key) {
            (1, vec![(r, key.to_vec())])
        } else {
            (0, vec![])
        }
    } else {
        collect(p, q, mode, key)
    };
    Ok(Results {
        total,
        mode,
        term,
        rows,
    })
}

fn write_rows(out: &mut String, rows: Vec<Hit>) {
    for (rank, name) in rows {
        writeln!(
            out,
            "{}\t{}",
            rank,
            std::str::from_utf8(&name).expect("validated name")
        )
        .unwrap();
    }
}

/// Autocomplete for a host application's search bar. Same buffers as query.
/// Output contains only rank-tab-hostname rows, with no total-count header.
#[no_mangle]
pub extern "C" fn suggest(len: usize, limit: usize) -> usize {
    RESPONSE.with_borrow_mut(|out| {
        out.clear();
        if !(1..=100).contains(&limit) || len > MAX_QUERY {
            return 0;
        }
        INPUT.with_borrow(|buf| {
            INDEX.with(|store| {
                if let (Some(index), Ok(prefix)) = (store.get(), std::str::from_utf8(&buf[..len])) {
                    write_rows(out, index.suggest(prefix, limit));
                }
            })
        });
        out.len()
    })
}

#[no_mangle]
pub extern "C" fn query(
    len: usize,
    mode: u32,
    alpha: bool,
    offset: usize,
    after: u32,
    limit: usize,
) -> usize {
    RESPONSE.with_borrow_mut(|out| {
        out.clear();
        let result = INPUT.with_borrow(|buf| {
            INDEX.with(|store| {
                let index = store.get().ok_or("Index is unavailable")?;
                if len > buf.len()
                    || mode > RANK
                    || !(1..=100).contains(&limit)
                    || offset > index.len()
                {
                    return Err("Invalid query settings".to_owned());
                }
                let text = std::str::from_utf8(&buf[..len]).map_err(|_| "Use a valid domain")?;
                search(
                    index,
                    &Request {
                        text,
                        mode,
                        alpha,
                        offset,
                        after,
                        limit,
                    },
                )
            })
        });
        match result {
            Ok(r) => {
                // Normalized ASCII names cannot contain tab or newline.
                writeln!(out, "{}\t{}\t{}", r.total, r.mode, r.term).unwrap();
                write_rows(out, r.rows);
            }
            Err(message) => {
                write!(out, "error\t{message}").unwrap();
            }
        }
        out.len()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "uses the original one-million-row snapshot"]
    fn autocomplete_buffer_reuse_and_boundaries() {
        let bytes = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../top-1m.idx"),
        )
        .unwrap();
        STAGING.with_borrow_mut(|staging| *staging = bytes);
        assert_eq!(open_index(), 1_000_000);
        let complete = |text: &[u8], limit| {
            INPUT.with_borrow_mut(|buf| buf[..text.len()].copy_from_slice(text));
            let n = suggest(text.len(), limit);
            RESPONSE.with_borrow(|out| {
                assert_eq!(n, out.len());
                out.clone()
            })
        };
        assert_eq!(complete(b"GOO", 2), "1\tgoogle.com\n8\tgoogleapis.com\n");
        assert_eq!(complete(b"amazon", 2), "30\tamazon.com\n3\tamazonaws.com\n");
        assert_eq!(complete(b"facebook.com", 1), "6\tfacebook.com\n");
        assert_eq!(complete(b"a", 100).lines().count(), 100);
        for invalid in [
            &b""[..],
            b"no-such-domain-12345.invalid",
            b"*pedia*",
            b"#25",
            &[0xff],
        ] {
            assert_eq!(complete(invalid, 5), "");
        }
        assert_eq!(suggest(MAX_QUERY + 1, 5), 0);
        assert_eq!(complete(b"a", 0), "");
        assert_eq!(complete(b"a", 101), "");
        assert_eq!(complete(b"fb", 1), "711\tfb.com\n");
        let n = query(2, PREFIX, false, 0, 0, 1);
        RESPONSE.with_borrow(|out| {
            assert_eq!(out.len(), n);
            assert!(out.ends_with("\n7\tfbcdn.net\n"));
        });
    }

    #[test]
    fn rank_validation() {
        for good in ["1000000", "1,000,000", "1", "123,456"] {
            assert_eq!(
                rank_number(good, 1_000_000).unwrap(),
                good.replace(',', "").parse::<u32>().unwrap()
            );
        }
        for bad in [
            "0", "-1", "+1", "1000001", "1,00,000", "1,,", "", ",000,001", "a1",
        ] {
            assert_eq!(
                rank_number(bad, 1_000_000).unwrap_err(),
                "Enter a rank from 1 to 1,000,000."
            );
        }
    }

    #[test]
    fn damaged_data_is_rejected() {
        assert!(Packed::from_bytes(&[]).is_err());
        assert!(Packed::from_bytes(&[0; 120]).is_err());
    }

    #[test]
    #[ignore = "uses the original one-million-row snapshot"]
    fn browser_search_matches_snapshot() {
        let bytes = std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../top-1m.idx"),
        )
        .unwrap();
        let p = Packed::from_bytes(&bytes).unwrap();
        assert_eq!(p.len(), 1_000_000);
        let mut query = Request {
            text: "",
            mode: PREFIX,
            alpha: false,
            offset: 0,
            after: 0,
            limit: 10,
        };
        let top_ten = search(&p, &query).unwrap();
        assert_eq!(top_ten.rows.len(), 10);
        assert_eq!(top_ten.rows[0], (1, b"google.com".to_vec()));
        query.text = "#25";
        let rank = search(&p, &query).unwrap();
        assert_eq!(rank.mode, RANK);
        assert_eq!(rank.rows[0], (25, b"googletagmanager.com".to_vec()));
        query.text = "HTTPS://GitHub.COM:443/explore?theme=1";
        query.mode = EXACT;
        assert_eq!(
            search(&p, &query).unwrap().rows[0],
            (31, b"github.com".to_vec())
        );
        query.text = "absent.test.invalid";
        assert_eq!(search(&p, &query).unwrap().total, 0);
        query.text = "goo*";
        let first = search(&p, &query).unwrap();
        assert_eq!(first.mode, PREFIX);
        assert_eq!(first.total, 1134);
        query.offset = 10;
        query.after = first.rows.last().unwrap().0;
        let second = search(&p, &query).unwrap();
        assert_eq!(second.total, first.total);
        assert!(second
            .rows
            .iter()
            .all(|(r, n)| *r > query.after && n.starts_with(b"goo")));
        assert_eq!(second.rows[0], (257, b"googleblog.com".to_vec()));
        query.offset = 0;
        query.after = 0;
        query.text = "*pedia*";
        let found = search(&p, &query).unwrap();
        assert_eq!(found.mode, CONTAINS);
        assert_eq!(found.total, 662);
        assert_eq!(found.rows[0], (34, b"wikipedia.org".to_vec()));
        query.alpha = true;
        let alphabetical = search(&p, &query).unwrap();
        assert!(alphabetical.rows.windows(2).all(|w| w[0].1 < w[1].1));
        query.text = "";
        query.alpha = false;
        query.offset = 999_990;
        assert_eq!(
            search(&p, &query).unwrap().rows[9],
            (1_000_000, b"datensysteme.de".to_vec())
        );
    }
}
