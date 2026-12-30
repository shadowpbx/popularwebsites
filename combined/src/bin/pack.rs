//! Offline build. Run with the decompressed CrUX CSV on standard input.
use atlas_combined::{build, source::merge, Index};
use std::{
    env, fs,
    io::{self, Read, Write},
};

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [file, dest] = args.as_slice() else {
        return Err(io::Error::other(
            "Usage: pack top-1m.csv domains.idx < crux.csv",
        ));
    };
    let tranco = fs::read_to_string(file)?;
    let mut crux = String::new();
    io::stdin().read_to_string(&mut crux)?;
    let data = merge(&tranco, &crux)?;
    let bytes = build::encode(&data, build::STRIDE, build::ENDS, build::TOKENS)?;
    // Reopen the entire candidate before publishing it. A malformed file,
    // a changed row or an oversized database must never replace a good copy.
    let index = Index::open(&bytes)?;
    let mut i = 0;
    index.visit(|name, s| {
        if !data
            .get(i)
            .is_some_and(|&(k, expected)| k.as_bytes() == name && expected == s)
        {
            return false;
        }
        i += 1;
        true
    });
    if i != data.len() || index.len() != i {
        return Err(io::Error::other("Encoded data changed"));
    }
    eprintln!(
        "{} names, {} index bytes, {} bytes with directory",
        i,
        bytes.len(),
        bytes.len() + index.extra_bytes()
    );
    let mut out = fs::File::create_new(dest)?;
    out.write_all(&bytes)?;
    out.sync_all()
}
