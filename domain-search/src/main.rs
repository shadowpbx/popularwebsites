//! Command line frontend for the local, offline domain index.
mod backend;
mod benchmark;
use backend::Order;
use domain_search::{build, load, normalize, Packed, Result};
use std::{
    env,
    io::{self, BufRead, IsTerminal, Write},
    path::PathBuf,
    process::ExitCode,
};

const HELP: &str = r#"domains   Search the local Tranco snapshot

    domains                         Interactive search or one query per input line
    domains google.com              Exact domain and popularity rank
    domains 'https://google.com/'   Search the hostname from a URL
    domains 'goo*'                  Top matching domains by popularity
    domains '*pedia*'               Search anywhere in a name
    domains '#25'                   Show the domain at rank 25

    --prefix TEXT                   Same as 'TEXT*'
    --suggest TEXT                  Complete a typed hostname using Tranco ranks
    --contains TEXT                 Same as '*TEXT*'
    --rank NUMBER                   Same as '#NUMBER'
    --limit NUMBER                  Show 1 to 1000 results per search, default 10
    --alpha                         Order matches alphabetically
    --top                           Order by popularity, default
    --index PATH                    Index file, default top-1m.idx beside the program

    --stats                         Show file size on disk and memory use in RAM
    --bench                         Benchmark warm exact and prefix searches
    --check FILE                    Verify every domain and rank against FILE
    --export                        Write the ranked CSV to standard output
    --list                          Write one domain per line, in popularity order
    --build FILE                    Create a verified index from Tranco CSV or ranked lines
    --replace                       Allow --build to replace a valid index
    --help                          Show this help

A smaller rank means a more popular domain. Quote wildcards in the shell.
Search never contacts websites. Try :suggest ama, :stats, :help or :quit in the prompt."#;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Action {
    Search,
    Help,
    Stats,
    Bench,
    Export,
    List,
    Build,
    Check,
    Prefix,
    Suggest,
    Contains,
    Rank,
}
struct Options {
    action: Action,
    path: PathBuf,
    args: Vec<String>,
    limit: usize,
    order: Order,
    replace: bool,
}
fn bad(s: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, s.into())
}
fn parse() -> Result<Options> {
    let mut opts = Options {
        action: Action::Search,
        path: env::var_os("TRANCO_INDEX")
            .map(PathBuf::from)
            .unwrap_or(env::current_exe()?.with_file_name("top-1m.idx")),
        args: Vec::new(),
        limit: 10,
        order: Order::Popularity,
        replace: false,
    };
    let mut args = env::args_os()
        .skip(1)
        .map(|s| {
            s.into_string()
                .map_err(|_| bad("Arguments must be valid UTF-8"))
        })
        .collect::<Result<Vec<_>>>()?
        .into_iter();
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or_else(|| bad(format!("Missing argument after {arg}")))
        };
        let action = match arg.as_str() {
            "-h" | "--help" => Action::Help,
            "--stats" => Action::Stats,
            "--bench" => Action::Bench,
            "--export" => Action::Export,
            "--list" => Action::List,
            "--build" => Action::Build,
            "--check" => Action::Check,
            "--rank" => Action::Rank,
            "--prefix" => Action::Prefix,
            "--suggest" => Action::Suggest,
            "--contains" => Action::Contains,
            "--top" => {
                opts.order = Order::Popularity;
                continue;
            }
            "--alpha" => {
                opts.order = Order::Alphabetical;
                continue;
            }
            "--replace" => {
                opts.replace = true;
                continue;
            }
            "--index" => {
                opts.path = value()?.into();
                continue;
            }
            "--limit" | "-n" => {
                opts.limit = value()?
                    .parse()
                    .ok()
                    .filter(|n| (1..=1000).contains(n))
                    .ok_or_else(|| bad("Limit must be 1 to 1000"))?;
                continue;
            }
            "--" => {
                opts.args.extend(args);
                break;
            }
            _ if arg.starts_with('-') => {
                return Err(bad(format!("Unknown option {arg}. Use --help for usage.")))
            }
            _ => {
                opts.args.push(arg);
                continue;
            }
        };
        if opts.action != Action::Search {
            return Err(bad("Choose only one action"));
        }
        opts.action = action;
    }
    if opts.replace && opts.action != Action::Build {
        return Err(bad("--replace requires --build"));
    }
    match opts.action {
        Action::Search => {}
        Action::Build
        | Action::Check
        | Action::Rank
        | Action::Prefix
        | Action::Contains
        | Action::Suggest
            if opts.args.len() != 1 =>
        {
            return Err(bad("Expected one argument for this action"))
        }
        Action::Help | Action::Stats | Action::Bench | Action::Export | Action::List
            if !opts.args.is_empty() =>
        {
            return Err(bad("Unexpected argument"))
        }
        _ => {}
    }
    Ok(opts)
}
fn query(idx: &Packed<'_>, opts: &Options, q: &str, out: &mut impl Write) -> Result<()> {
    let q = q.trim();
    if q.is_empty() {
        return Err(bad("Empty query"));
    }
    let suggestion = match opts.action {
        Action::Suggest => Some(q),
        Action::Search => q.strip_prefix(":suggest "),
        _ => None,
    };
    let found = if let Some(text) = suggestion {
        let matches = idx.suggest(text, opts.limit);
        for (rank, key) in &matches {
            writeln!(
                out,
                "{rank}\t{}",
                std::str::from_utf8(key).expect("validated hostname")
            )?;
        }
        !matches.is_empty()
    } else if opts.action == Action::Rank || q.starts_with('#') {
        let r = q
            .strip_prefix('#')
            .unwrap_or(q)
            .parse::<u32>()
            .ok()
            .filter(|&r| r != 0)
            .ok_or_else(|| bad("Use a positive rank number"))?;
        backend::rank(idx, r, out)?
    } else if opts.action == Action::Prefix
        || opts.action == Action::Contains
        || (q.ends_with('*') && !q.contains('/'))
    {
        let contains = opts.action == Action::Contains || (q.starts_with('*') && q.len() > 1);
        let part = q.trim_matches('*');
        let p = if part.is_empty() {
            std::borrow::Cow::Borrowed("")
        } else {
            normalize(part, false)?
        };
        backend::list(idx, p.as_bytes(), contains, opts.order, opts.limit, out)?
    } else {
        let key = normalize(q, true)?;
        if let Some(r) = idx.exact(key.as_bytes()) {
            writeln!(out, "{r}\t{key}")?;
            true
        } else {
            false
        }
    };
    if !found {
        writeln!(out, "No match")?;
    }
    Ok(())
}
fn stats(idx: &Packed<'_>, disk: usize, out: &mut impl Write) -> Result<()> {
    let ram = disk + idx.extra_bytes();
    writeln!(out, "{} ranked domains", idx.len())?;
    writeln!(
        out,
        "Index file on disk     {:>7.2} MB   ({disk} bytes)",
        disk as f64 / 1e6
    )?;
    writeln!(
        out,
        "Search data in RAM     {:>7.2} MB   ({ram} bytes)",
        ram as f64 / 1e6
    )?;
    #[cfg(target_os = "linux")]
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for (key, label) in [
            ("VmRSS:", "Whole program RAM now"),
            ("VmHWM:", "Peak program RAM"),
        ] {
            if let Some(kib) = status
                .lines()
                .find_map(|s| s.strip_prefix(key))
                .and_then(|rest| rest.split_whitespace().next()?.parse::<u64>().ok())
            {
                writeln!(out, "{label:<23}{:>7.2} MB", kib as f64 * 1024.0 / 1e6)?;
            }
        }
    }
    writeln!(out, "RAM is temporary. The program releases it on exit.")
}
fn search(idx: Packed<'_>, opts: &Options, disk: usize, out: &mut impl Write) -> Result<()> {
    if matches!(opts.action, Action::Stats | Action::Bench) {
        if opts.action == Action::Bench {
            benchmark::run(&idx, out)?;
        }
        return stats(&idx, disk, out);
    }
    if !opts.args.is_empty() {
        for q in &opts.args {
            query(&idx, opts, q, out)?;
        }
        return Ok(());
    }
    let terminal = io::stdin().is_terminal() && io::stdout().is_terminal();
    if terminal {
        writeln!(
            out,
            "\nDomain search   ·   {} names   ·   compressed index",
            idx.len()
        )?;
        writeln!(
            out,
            "Try google.com, goo*, *pedia* or #25. Type :help for options, :quit to exit.\n"
        )?;
    }
    let mut input = io::stdin().lock();
    let mut buf = Vec::new();
    loop {
        if terminal {
            write!(out, "Search › ")?;
        }
        out.flush()?;
        buf.clear();
        let n = std::io::Read::take(&mut input, 8194).read_until(b'\n', &mut buf)?;
        if n == 0 {
            break;
        }
        if n >= 8194 {
            return Err(bad("Input line too long"));
        }
        let line = std::str::from_utf8(&buf)
            .map_err(|_| bad("Input must be UTF-8"))?
            .trim();
        match line {
            "" => continue,
            ":quit" | ":q" => break,
            ":stats" => {
                stats(&idx, disk, out)?;
                continue;
            }
            ":help" | ":h" => {
                writeln!(out, "{HELP}")?;
                continue;
            }
            _ => {}
        }
        if let Err(e) = query(&idx, opts, line, out) {
            if !matches!(
                e.kind(),
                io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData
            ) {
                return Err(e);
            }
            writeln!(out, "Invalid query. {e}")?;
        }
    }
    Ok(())
}
fn run() -> Result<()> {
    let opts = parse()?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    if opts.action == Action::Help {
        writeln!(out, "{HELP}")?;
        return out.flush();
    }
    if opts.action == Action::Build {
        let (count, bytes) = build(opts.args[0].as_ref(), &opts.path, opts.replace)?;
        writeln!(
            out,
            "Saved {} verified domains in {} bytes to {}",
            count,
            bytes,
            opts.path.display()
        )?;
        return out.flush();
    }
    let snap = load(&opts.path).map_err(|e| {
        io::Error::new(
            e.kind(),
            format!("Cannot open {}. {e}", opts.path.display()),
        )
    })?;
    let disk = snap.bytes();
    if opts.action == Action::Check {
        let n = snap.verify(opts.args[0].as_ref())?;
        writeln!(out, "Verified {n} domain and rank pairs.")?;
    } else if matches!(opts.action, Action::Export | Action::List) {
        snap.compact()?.ranked(|key, r| {
            let name = std::str::from_utf8(key).expect("validated domain");
            if opts.action == Action::List {
                writeln!(out, "{name}")
            } else {
                write!(out, "{r},{name}\r\n")
            }
        })?;
    } else {
        search(snap.compact()?, &opts, disk, &mut out)?;
    }
    out.flush()
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("domains: {e}");
            ExitCode::FAILURE
        }
    }
}
