//! Time a live Rust index on successive prefixes, with no terminal I/O in the loop.
use std::{hint::black_box, path::Path, time::Instant};

fn main() -> std::io::Result<()> {
    let snapshot = domain_search::load(Path::new("top-1m.idx"))?;
    let index = snapshot.compact()?;
    let sites = [
        "google.com",
        "amazon.com",
        "github.com",
        "youtube.com",
        "wikipedia.org",
        "facebook.com",
        "netflix.com",
        "instagram.com",
        "openai.com",
        "reddit.com",
        "x.com",
        "bbc.com",
        "microsoft.com",
        "apple.com",
    ];
    let keys: Vec<_> = sites
        .iter()
        .flat_map(|s| (1..=s.len()).map(|n| &s[..n]))
        .collect();
    for &prefix in &keys {
        let hits = index.suggest(prefix, 5);
        assert!(!hits.is_empty() && hits.len() <= 5);
        for (i, (rank, name)) in hits.iter().enumerate() {
            assert!(name.starts_with(prefix.as_bytes()));
            assert_eq!(index.exact(name), Some(*rank));
            assert!(!hits[..i].iter().any(|(r, _)| r == rank));
        }
    }
    for site in sites {
        assert_eq!(index.suggest(site, 1)[0].1, site.as_bytes());
    }
    println!("round,queries,mean_us,results");
    let mut expected = None;
    for round in 0..14 {
        let start = Instant::now();
        let mut rows = 0;
        for _ in 0..64 {
            for &key in &keys {
                rows += black_box(index.suggest(black_box(key), 5)).len();
            }
        }
        let queries = keys.len() * 64;
        let micros = start.elapsed().as_secs_f64() * 1e6 / queries as f64;
        assert_eq!(rows, *expected.get_or_insert(rows));
        if round >= 3 {
            println!("{},{queries},{micros:.6},{rows}", round - 3);
        }
    }
    Ok(())
}
