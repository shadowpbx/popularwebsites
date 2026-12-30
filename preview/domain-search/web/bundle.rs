//! Assemble a dependency-free file that opens via file://.
use std::{
    env, fs,
    io::{self, BufWriter, Write},
    path::PathBuf,
};
const MAP: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

// The preview builds live together one directory below the original.
const PREVIEW: bool = true;

fn page_template(data: &[u8]) -> String {
    let current = r#"aria-current="page""#;
    let original = r#"href="../domains.html""#;
    let combined = if PREVIEW {
        r#"href="../combined/domains.html""#
    } else {
        r#"href="combined/domains.html""#
    };
    let crux_link = if PREVIEW && data[8] == 7 {
        r#" <a class="link-btn" style="white-space:nowrap" href="../google-crux/domains.html#from-tranco" title="Search domain names from the Chrome UX Report">Google CrUX search →</a>"#
    } else {
        ""
    };
    let (version, info, links) = if !PREVIEW {
        (
            "Original",
            "The standard search engine and index, kept for comparison.",
            [
                current,
                r#"href="preview/domains.html""#,
                r#"href="preview/domains-compact.html""#,
            ],
        )
    } else if data[8] == 9 {
        // In DIX3, byte 8 is the number of names per block. The low-memory
        // preview pairs the optimized engine with the original index.
        (
            "Compact",
            "This preview uses the original nine-name blocks. Choose Autocomplete for suggestions while typing.",
            [original, r#"href="domains.html""#, current],
        )
    } else {
        (
            "Fast preview",
            "Smaller blocks let the engine check fewer names per exact lookup.",
            [original, current, r#"href="domains-compact.html""#],
        )
    };
    include_str!("page.html")
        .replace("@@VERSION@@", version)
        .replace("@@VERSION_INFO@@", info)
        .replace("@@CRUX_LINK@@", crux_link)
        .replace("@@ORIGINAL_LINK@@", links[0])
        .replace("@@COMBINED_LINK@@", combined)
        .replace("@@FAST_LINK@@", links[1])
        .replace("@@COMPACT_LINK@@", links[2])
}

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
    let template = page_template(&data)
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
