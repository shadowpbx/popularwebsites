//! Linux CLI. Search data is loaded once per process.
use atlas_combined::{load, Index, Mode, Signals, Sort};
use std::{
    env, fs,
    io::{self, BufRead, Read, Write},
    path::PathBuf,
};

const HELP: &str = "Offline Tranco and CrUX search

  domains [options] [TEXT ...]
  domains --suggest ama
  domains --prefix goo --limit 10
  domains --exact https://www.google.com/search
  domains --rank 25

Options
  --suggest           Up to five suggestions per bare prefix (default)
  --exact             Match a whole hostname
  --prefix            Full prefix search without a suggestion threshold
  --contains          Search for a fragment anywhere in a name
  --rank              Find a Tranco rank
  --alpha, --tranco   Order full results by name or by Tranco position
  --limit N           Return 1 to 100 rows
  --index PATH        Read another combined index
  --stats             Report index and process memory
  --export            Write the entire sorted TSV
  --help              Show this message

Output is Tranco rank, hostname and CrUX group separated by tabs.
Zero means the source has no value. Type one query per line on stdin
to keep the index open. Use :quit to finish.";
fn invalid() -> io::Error {
    io::Error::other("Invalid arguments. See --help.")
}
fn row(out: &mut impl Write, name: &str, s: Signals) -> io::Result<()> {
    writeln!(out, "{}\t{}\t{}", s.tranco, name, s.crux())
}
fn stats(db: &Index<'_>, out: &mut impl Write) -> io::Result<()> {
    writeln!(
        out,
        "{} domains, {} Tranco ranks, {} CrUX names",
        db.len(),
        db.ranked(),
        db.crux_names()
    )?;
    writeln!(
        out,
        "Index bytes      {}\nLookup bytes     {}\nSearch data      {}",
        db.file_bytes(),
        db.extra_bytes(),
        db.file_bytes() + db.extra_bytes()
    )?;
    if let Ok(s) = fs::read_to_string("/proc/self/status") {
        for line in s.lines().filter(|s| {
            s.starts_with("VmHWM:") || s.starts_with("VmRSS:") || s.starts_with("VmPeak:")
        }) {
            let kib = line
                .split_ascii_whitespace()
                .nth(1)
                .and_then(|n| n.parse::<u64>().ok())
                .unwrap_or_default();
            writeln!(
                out,
                "{:<16} {}",
                match &line[..5] {
                    "VmHWM" => "Peak RAM",
                    "VmRSS" => "Current RAM",
                    _ => "Peak address",
                },
                kib * 1024
            )?;
        }
    }
    Ok(())
}
fn main() -> io::Result<()> {
    let mut args = env::args().skip(1);
    let mut mode = None;
    let mut sort = Sort::Relevance;
    let mut limit = 5;
    let mut path: Option<PathBuf> = None;
    let mut queries = Vec::new();
    let (mut report, mut export) = (false, false);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            "--index" => path = Some(args.next().ok_or_else(invalid)?.into()),
            "--limit" => {
                limit = args
                    .next()
                    .and_then(|n| n.parse().ok())
                    .filter(|n| (1..=100).contains(n))
                    .ok_or_else(invalid)?
            }
            "--alpha" => sort = Sort::Alphabetical,
            "--tranco" => sort = Sort::Tranco,
            "--stats" => report = true,
            "--export" => export = true,
            "--suggest" => mode = None,
            "--exact" => mode = Some(Mode::Exact),
            "--prefix" => mode = Some(Mode::Prefix),
            "--contains" => mode = Some(Mode::Contains),
            "--rank" => mode = Some(Mode::Rank),
            "--" => {
                queries.extend(args);
                break;
            }
            opt if opt.starts_with("--") => return Err(invalid()),
            _ => queries.push(arg),
        }
    }
    let path = match path {
        Some(v) => v,
        None => env::current_exe()?.with_file_name("domains.idx"),
    };
    let data = load(path)?;
    let db = Index::open(&data)?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    if export {
        let mut result = Ok(());
        db.visit(|key, s| {
            result = row(
                &mut out,
                std::str::from_utf8(key).expect("validated name"),
                s,
            );
            result.is_ok()
        });
        result?;
        return out.flush();
    }
    let mut run = |query: &str| -> io::Result<()> {
        let rows = if mode.is_none() && !query.contains(['#', '*', '/', ':', '?', '@']) {
            db.suggest(query, limit)
        } else {
            db.query(query, mode.unwrap_or(Mode::Prefix), sort, 0, limit)?
                .page
                .rows
        };
        if rows.is_empty() {
            writeln!(out, "No match")?;
        }
        for hit in rows {
            row(&mut out, &hit.name, hit.signals)?;
        }
        out.flush()
    };
    if queries.is_empty() && !report {
        let mut stdin = io::stdin().lock();
        let mut text = String::new();
        loop {
            text.clear();
            let n = stdin.by_ref().take(8195).read_line(&mut text)?;
            if n == 0 || text.trim() == ":quit" {
                break;
            }
            if n > 8194 {
                return Err(io::Error::other("Query too long"));
            }
            run(text.trim())?;
        }
    } else {
        for q in queries {
            run(&q)?;
        }
    }
    if report {
        stats(&db, &mut out)?;
    }
    out.flush()
}
