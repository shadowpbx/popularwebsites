//! Assemble a dependency-free file that opens via file://.
use std::{
    env, fs,
    io::{self, BufWriter, Write},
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

fn main() -> io::Result<()> {
    let args = env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    let [engine, index, output] = args.as_slice() else {
        return Err(io::Error::other(
            "Expected paths to the WASM module, index and output HTML",
        ));
    };
    let wasm = fs::read(engine)?;
    let data = fs::read(index)?;
    if !wasm.starts_with(b"\0asm")
        || data.len() < 9
        || !data.starts_with(b"DIX3")
        || output.extension().is_none_or(|v| v != "html")
    {
        return Err(io::Error::other(
            "Expected a WebAssembly module, version 3 index and .html output",
        ));
    }
    let template = include_str!("page.html")
        .replace("@@WASM@@", &base64(&wasm))
        .replace("@@BYTES@@", &data.len().to_string());
    let (head, tail) = template
        .split_once("@@DATA@@")
        .expect("missing template marker");
    let mut out = BufWriter::new(fs::File::create(output)?);
    out.write_all(head.as_bytes())?;
    // Short, individually removable text nodes avoid creating a second
    // full-size binary buffer while loading from a local HTML document.
    for part in data.chunks(96 * 1024) {
        writeln!(
            out,
            r#"<script type="application/octet-stream" class="block">{}</script>"#,
            base64(part)
        )?;
    }
    out.write_all(tail.as_bytes())?;
    out.flush()
}
