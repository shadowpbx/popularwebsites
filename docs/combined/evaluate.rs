//! Compare identical keystrokes using the same domain targets and two search engines.
//! Run from the repository root. This measures a fixture, not click-through behavior.
use atlas_combined::Index;
use domain_search::Packed;
use std::{
    fs,
    io::{self, Write},
    path::Path,
};

#[derive(Default, Clone, Copy)]
struct Scores {
    events: usize,
    one: usize,
    five: usize,
    chars: usize,
    names: usize,
}
fn compare(
    old: &Packed<'_>,
    db: &Index<'_>,
    list: &[&str],
    label: &str,
    mut details: Option<&mut dyn Write>,
) -> io::Result<()> {
    let mut sum = [[Scores::default(); 2]; 2];
    let mut covered = [0; 2];
    for &goal in list {
        let match_old = old.exact(goal.as_bytes()).is_some();
        let match_new = db.exact(goal.as_bytes()).is_some();
        covered[0] += match_old as usize;
        covered[1] += match_new as usize;
        let mut first = [0; 2];
        for k in 1..goal.len() {
            let q = &goal[..k];
            let mut seen = [0; 2];
            let a = old.suggest(q, 5);
            let b = db.suggest(q, 5);
            seen[0] = a
                .iter()
                .position(|(_, name)| name == goal.as_bytes())
                .map_or(0, |i| i + 1);
            seen[1] = b.iter().position(|h| h.name == goal).map_or(0, |i| i + 1);
            for (id, &pos) in seen.iter().enumerate() {
                if pos > 0 && first[id] == 0 {
                    first[id] = k;
                }
                for s in sum.iter_mut().take(1 + usize::from(match_old && match_new)) {
                    let r = &mut s[id];
                    r.events += 1;
                    r.one += usize::from(pos == 1);
                    r.five += usize::from(pos != 0);
                }
            }
            if let Some(out) = details.as_deref_mut() {
                let before =
                    String::from_utf8_lossy(a.first().map(|r| r.1.as_slice()).unwrap_or_default());
                let after = b.first().map_or("", |h| h.name.as_str());
                writeln!(out, "{goal},{q},{},{},{before},{after}", seen[0], seen[1])?;
            }
        }
        for (id, &chars) in first.iter().enumerate() {
            for s in sum.iter_mut().take(1 + match_old as usize) {
                s[id].chars += if chars == 0 { goal.len() } else { chars };
                s[id].names += 1;
            }
        }
    }
    for (group, totals) in sum.iter().enumerate() {
        for (id, r) in totals.iter().enumerate() {
            println!(
                "{label},{},{},{},{},{},{},{},{},{:.3},{:.3},{:.3}",
                ["all", "shared"][group],
                ["tranco", "combined"][id],
                r.names,
                if group == 1 { r.names } else { covered[id] },
                r.events,
                r.one,
                r.five,
                r.chars,
                100. * r.one as f64 / r.events as f64,
                100. * r.five as f64 / r.events as f64,
                r.chars as f64 / r.names as f64
            );
        }
    }
    Ok(())
}
fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() != 2 {
        return Err(io::Error::other(
            "Expected combined index and output CSV paths",
        ));
    }
    let tr = domain_search::load(Path::new("top-1m.idx"))?;
    let old = tr.compact()?;
    let raw = atlas_combined::load(&args[0])?;
    let db = Index::open(&raw)?;
    let mut detailed = io::BufWriter::new(fs::File::create(&args[1])?);
    writeln!(
        detailed,
        "target,prefix,tranco_pos,combined_pos,tranco_first,combined_first"
    )?;
    let list = include_str!("targets.txt").lines().collect::<Vec<_>>();
    println!("targets,subset,engine,names,covered,keystrokes,top1,top5,chars,top1_pct,top5_pct,mean_chars");
    assert!(list
        .iter()
        .all(|s| s.is_ascii() && s.len() > 1 && !s.contains(',')));
    compare(&old, &db, &list, "destinations", Some(&mut detailed))?;
    detailed.flush()?;
    // Report two complementary popularity lists and a sample down the
    // Tranco list. This exposes the cost of demoting service names.
    let mut groups = [Vec::new(), Vec::new(), Vec::new()];
    db.visit(|k, s| {
        for (g, yes) in groups.iter_mut().zip([
            s.band == 1,
            (1..=1000).contains(&s.tranco),
            s.tranco % 1000 == 500,
        ]) {
            if yes {
                g.push(std::str::from_utf8(k).unwrap().to_owned());
            }
        }
        true
    });
    for (group, label) in groups
        .iter()
        .zip(["crux_1000", "tranco_1000", "tranco_sample"])
    {
        compare(
            &old,
            &db,
            &group.iter().map(String::as_str).collect::<Vec<_>>(),
            label,
            None,
        )?;
    }
    Ok(())
}
