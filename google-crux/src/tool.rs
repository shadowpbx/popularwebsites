//! Offline command-line tools for the standalone Google CrUX folder.
#![forbid(unsafe_code)]
mod codec;
mod index;
#[cfg(test)]
mod tests;
mod train;
use codec::invalid;
use index::{Index, Search};
use std::{
    env, fs,
    io::{self, Write},
};

fn verify(index: &Index, origins: usize, rows: &[train::Entry]) -> io::Result<()> {
    if index.count != rows.len() || index.origins != origins {
        return Err(invalid("Wrong row count"));
    }
    let mut source = rows.iter();
    let mut correct = true;
    index.visit(0..index.count, |name, addr| {
        let row = source.next().unwrap();
        correct = name == row.name.as_bytes() && addr == row.addr;
        correct
    });
    if !correct || source.next().is_some() {
        return Err(invalid("Decoded name or origin mismatch"));
    }
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let (op, rest) = args
        .split_first()
        .ok_or_else(|| invalid("Choose a command"))?;
    match (op.as_str(), rest) {
        ("build", [file]) => {
            let (n, rows) = train::load(io::stdin().lock())?;
            let raw = train::pack(n, &rows)?;
            let index = Index::open(raw.clone())?;
            verify(&index, n, &rows)?;
            eprintln!(
                "{} origins, {} names, {} index bytes, {} lookup bytes",
                n,
                rows.len(),
                raw.len(),
                index.extra_bytes()
            );
            fs::write(file, raw)?;
        }
        ("check", [file]) => {
            let index = Index::open(fs::read(file)?)?;
            let (n, rows) = train::load(io::stdin().lock())?;
            verify(&index, n, &rows)?;
            println!("Checked all {} names and their original links", index.count);
        }
        ("names", [file]) => {
            let index = Index::open(fs::read(file)?)?;
            let mut out = io::BufWriter::new(io::stdout().lock());
            let mut result = Ok(());
            index.visit(0..index.count, |name, _| {
                result = out.write_all(name).and_then(|()| out.write_all(b"\n"));
                result.is_ok()
            });
            result?;
            out.flush()?;
        }
        ("find", [file, term]) => {
            let index = Index::open(fs::read(file)?)?;
            let query = Search::parse(term, index::PREFIX).map_err(invalid)?;
            let page = index.page(&query, 0, 10, false);
            let choices = index.completions(&query);
            if !choices.is_empty() {
                eprintln!("Complete names include {}", choices.join(", "));
            }
            for (name, addr) in page.rows {
                println!("{name}\t{}", addr.url(&name));
            }
            eprintln!("{} matches", page.total);
        }
        _ => {
            return Err(invalid(
                "Use build|check|names <index> or find <index> <query>",
            ))
        }
    }
    Ok(())
}
