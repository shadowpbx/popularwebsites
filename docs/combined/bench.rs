//! Compile once per engine. Measurements include allocation of up to five hits.
//! Run as a single process per sample, with a hard address-space limit.
use std::{hint::black_box, io, time::Instant};

fn main() -> io::Result<()> {
    let start = Instant::now();
    #[cfg(tranco)]
    let bytes = domain_search::load(std::path::Path::new("top-1m.idx"))?;
    #[cfg(tranco)]
    let db = bytes.compact()?;
    #[cfg(not(tranco))]
    let bytes = atlas_combined::load("combined/domains.idx")?;
    #[cfg(not(tranco))]
    let db = atlas_combined::Index::open(&bytes)?;
    let open = start.elapsed();
    let engine = if cfg!(tranco) { "tranco" } else { "combined" };
    let batch = std::env::args().nth(1).unwrap();
    let sites = include_str!("targets.txt").lines().collect::<Vec<_>>();
    for (names, loops) in [(14, 64), (sites.len(), 8)] {
        let keys: Vec<_> = sites[..names]
            .iter()
            .flat_map(|s| (1..=s.len()).map(move |i| &s[..i]))
            .collect();
        let mut time = 0;
        for _ in 0..4 {
            let t = Instant::now();
            for _ in 0..loops {
                for &key in &keys {
                    black_box(db.suggest(black_box(key), 5));
                }
            }
            time = t.elapsed().as_nanos();
        }
        let n = keys.len() * loops;
        println!(
            "{engine},{names},{batch},{n},{:.4},{:.4}",
            time as f64 / 1000.0 / n as f64,
            open.as_secs_f64() * 1e3
        );
    }
    Ok(())
}
