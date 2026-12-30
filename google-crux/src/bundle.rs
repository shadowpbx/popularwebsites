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
    let files: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [wasm, database, output] = files.as_slice() else {
        return Err(io::Error::other("Use bundle <wasm> <index> <output.html>"));
    };
    let engine = fs::read(wasm)?;
    let data = fs::read(database)?;
    if !engine.starts_with(b"\0asm")
        || !data.starts_with(b"CRX1")
        || output.extension().is_none_or(|e| e != "html")
    {
        return Err(io::Error::other(
            "Expected WebAssembly, a CRX1 index and an HTML path",
        ));
    }
    let page = include_str!("../web/page.html")
        .replace("@@WASM@@", &base64(&engine))
        .replace("@@BYTES@@", &data.len().to_string());
    let (header, footer) = page.split_once("@@DATA@@").expect("template data marker");
    let mut writer = BufWriter::new(fs::File::create(output)?);
    writer.write_all(header.as_bytes())?;
    // The worker decodes each chunk directly into the single Wasm allocation.
    for chunk in data.chunks(96 * 1024) {
        writeln!(
            writer,
            r#"<script type="application/octet-stream" class="block">{}</script>"#,
            base64(chunk)
        )?;
    }
    writer.write_all(footer.as_bytes())?;
    writer.flush()
}
