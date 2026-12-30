//! Assemble a dependency-free file that opens via file://.
use std::{
    env, fs,
    io::{self, Write},
    path::PathBuf,
};
const MAP: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn base64(input: &[u8]) -> String {
    let mut encoded = Vec::with_capacity(input.len().div_ceil(3) * 4);
    for a in input.chunks(3) {
        let (b, c, d) = (
            a[0],
            a.get(1).copied().unwrap_or(0),
            a.get(2).copied().unwrap_or(0),
        );
        encoded.push(MAP[(b >> 2) as usize]);
        encoded.push(MAP[(((b & 3) << 4) | (c >> 4)) as usize]);
        encoded.push(if a.len() > 1 {
            MAP[(((c & 15) << 2) | (d >> 6)) as usize]
        } else {
            b'='
        });
        encoded.push(if a.len() > 2 {
            MAP[(d & 63) as usize]
        } else {
            b'='
        });
    }
    String::from_utf8(encoded).unwrap()
}

#[path = "../../web/wire.rs"]
mod wire;
use wire::*;

fn markup(out: &mut impl Write, s: &str) -> io::Result<()> {
    for c in s.encode_utf16() {
        let b = byte(c)
            .ok_or_else(|| io::Error::other("Use HTML entities for non-Windows-1252 characters"))?;
        out.write_all(&[b])?;
    }
    Ok(())
}
// Never emit '<', carriage return, NUL or an undefined code point. The
// browser can remove each short text node as soon as it reaches the worker.
fn block(input: &[u8]) -> Vec<u8> {
    let map: Vec<_> = (0..=255).filter(|&c| allowed(c)).collect();
    assert_eq!(map.len(), RADIX as usize);
    let mut encoded = Vec::with_capacity(UNITS);
    let mut state = BASE;
    for &b in input.iter().rev() {
        while state >= (BASE >> 8) * RADIX {
            encoded.push(map[(state % RADIX) as usize]);
            state /= RADIX;
        }
        state = (state << 8) | b as u32;
    }
    for _ in 0..3 {
        encoded.push(map[(state % RADIX) as usize]);
        state /= RADIX;
    }
    assert_eq!(state, 0);
    assert!(encoded.len() <= UNITS);
    encoded.reverse();
    encoded
}
fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [wasm, index, file] = args.as_slice() else {
        return Err(io::Error::other(
            "Usage: bundle domains.wasm domains.idx domains.html",
        ));
    };
    let engine = fs::read(wasm)?;
    let raw = atlas_combined::load(index)?;
    let db = atlas_combined::Index::open(&raw)?;
    if !engine.starts_with(b"\0asm") || PathBuf::from(file).extension().is_none_or(|e| e != "html")
    {
        return Err(io::Error::other(
            "Expected a WebAssembly module and an HTML output path",
        ));
    }
    let template = include_str!("../../web/page.html")
        .replace("@@WASM@@", &base64(&engine))
        .replace("@@BYTES@@", &raw.len().to_string())
        .replace("@@COUNT@@", &db.len().to_string())
        .replace("@@TRANCOS@@", &db.ranked().to_string())
        .replace("@@CRUX@@", &db.crux_names().to_string());
    let (start, end) = template
        .split_once("@@DATA@@")
        .expect("missing data placeholder");
    // Check the size before creating any destination. This offline build
    // intentionally uses more RAM than the search engine.
    let mut out = Vec::with_capacity(10_000_000);
    markup(&mut out, start)?;
    for bytes in raw.chunks(CHUNK) {
        out.write_all(br#"<script type="application/octet-stream" class="block">"#)?;
        out.write_all(&block(bytes))?;
        out.write_all(b"</script>\n")?;
    }
    markup(&mut out, end)?;
    if out.len() >= 10_000_000 {
        return Err(io::Error::other("Standalone page exceeds the 10 MB limit"));
    }
    let mut dest = fs::File::create_new(file)?;
    dest.write_all(&out)?;
    dest.sync_all()
}
