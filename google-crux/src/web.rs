//! Rust WebAssembly entry points. One instance lives in a dedicated worker.
//! The HTML feeds the embedded database into the allocated buffer in chunks.
#[forbid(unsafe_code)]
mod codec;
#[forbid(unsafe_code)]
mod index;

use index::{Index, Search, MAX_INPUT};
use std::{cell::RefCell, fmt::Write};

#[derive(Default)]
struct State {
    upload: Vec<u8>,
    index: Option<Index>,
    answer: String,
}
thread_local! {
    static STATE: RefCell<State> = RefCell::default();
    static TEXT: RefCell<[u8;MAX_INPUT]> = const { RefCell::new([0;MAX_INPUT]) };
}

#[unsafe(no_mangle)]
pub extern "C" fn allocate(bytes: usize) -> *mut u8 {
    STATE.with_borrow_mut(|state| {
        if state.index.is_some() || !(28..=7_800_000).contains(&bytes) {
            return std::ptr::null_mut();
        }
        state.upload = vec![0; bytes];
        state.upload.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn open_index() -> usize {
    STATE.with_borrow_mut(|state| {
        if state.index.is_none() {
            state.index = Index::open(std::mem::take(&mut state.upload)).ok();
        }
        state.index.as_ref().map_or(0, |p| p.count)
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn directory_size() -> usize {
    STATE.with_borrow(|state| state.index.as_ref().map_or(0, Index::extra_bytes))
}
#[unsafe(no_mangle)]
pub extern "C" fn origins() -> usize {
    STATE.with_borrow(|state| state.index.as_ref().map_or(0, |p| p.origins))
}
#[unsafe(no_mangle)]
pub extern "C" fn query_buffer() -> *mut u8 {
    TEXT.with_borrow_mut(|buf| buf.as_mut_ptr())
}
#[unsafe(no_mangle)]
pub extern "C" fn response_buffer() -> *const u8 {
    STATE.with_borrow(|state| state.answer.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn query(
    len: usize,
    mode: u32,
    descending: bool,
    offset: usize,
    limit: usize,
) -> usize {
    let parsed = TEXT.with_borrow(|buf| {
        let input = buf.get(..len).ok_or("Try a shorter URL.")?;
        let text = std::str::from_utf8(input).map_err(|_| "Use a valid hostname.")?;
        Search::parse(text, mode)
    });
    STATE.with_borrow_mut(|state| {
        let out = &mut state.answer;
        out.clear();
        let result = parsed.and_then(|search| {
            let index = state.index.as_ref().ok_or("Index unavailable.")?;
            if offset > index.count || !(1..=100).contains(&limit) {
                return Err("Invalid page.");
            }
            let page = index.page(&search, offset, limit, descending);
            // Only validated ASCII names and generated HTTP(S) origins cross
            // the bridge. No search result is ever interpreted as HTML.
            write!(out, "{}\t{}\t{}", page.total, search.mode, search.term).unwrap();
            for name in index.completions(&search) {
                write!(out, "\t{name}").unwrap();
            }
            out.push('\n');
            for (name, addr) in page.rows {
                writeln!(out, "{name}\t{}", addr.url(&name)).unwrap();
            }
            Ok(())
        });
        if let Err(e) = result {
            write!(out, "error\t{e}").unwrap();
        }
        out.len()
    })
}
