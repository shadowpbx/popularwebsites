//! Independent source check. The temporary reference map is for testing
//! only. The reader never expands its index or loads these CSVs in service.
use atlas_combined::{load, Index};
use std::{collections::HashMap, fs, process::Command};

#[test]
#[ignore = "requires the original source snapshots"]
fn both_sources_and_every_exact_query() {
    let raw = load("domains.idx").unwrap();
    let index = Index::open(&raw).unwrap();
    let csv = fs::read_to_string("../top-1m.csv").unwrap();
    let read = Command::new("gzip")
        .args(["-dc", "../google-crux/data/202611.csv.gz"])
        .output()
        .unwrap();
    assert!(read.status.success());
    let crux = std::str::from_utf8(&read.stdout).unwrap();
    let mut reference = HashMap::with_capacity(1_620_000);
    let mut parents = HashMap::new();
    for (i, row) in csv.lines().enumerate() {
        let (rank, name) = row.split_once(',').unwrap();
        let n = rank.parse::<u32>().unwrap();
        assert_eq!(n, i as u32 + 1);
        assert!(reference.insert(name, (n, 0u32)).is_none());
        if n <= 1000 {
            parents.insert(name, n);
        }
    }
    assert_eq!(reference.len(), 1_000_000);
    let mut origins = 0;
    for row in crux.lines().skip(1) {
        let (origin, number) = row.rsplit_once(',').unwrap();
        let host = origin.split('/').nth(2).unwrap().split(':').next().unwrap();
        let name = if host.starts_with("www.") && host.matches('.').count() >= 2 {
            &host[4..]
        } else {
            host
        };
        let band = number.parse::<u32>().unwrap();
        let pair = reference.entry(name).or_insert((0, 0));
        if pair.1 == 0 || pair.1 > band {
            pair.1 = band;
        }
        origins += 1;
    }
    assert_eq!(origins, 1_000_000);
    assert_eq!(reference.len(), 1_613_937);
    assert_eq!(index.len(), reference.len());
    let mut seen = [0usize; 3];
    index.visit(|key, actual| {
        let name = std::str::from_utf8(key).unwrap();
        let (rank, band) = reference.remove(name).expect("Unexpected or repeated name");
        assert_eq!(actual.tranco, rank, "{name}");
        assert_eq!(actual.crux(), band, "{name}");
        let parent = if rank == 0 {
            match name.split_once('.').and_then(|p| parents.get(p.1)).copied() {
                Some(1..=10) => 1,
                Some(11..=100) => 2,
                Some(101..=1000) => 3,
                _ => 0,
            }
        } else {
            0
        };
        assert_eq!(actual.parent, parent, "{name}");
        seen[if band == 0 {
            0
        } else if rank == 0 {
            1
        } else {
            2
        }] += 1;
        assert_eq!(index.exact(key), Some(actual), "exact {name}");
        let suggested = index.suggest(name, 1);
        assert_eq!(suggested.len(), 1);
        assert_eq!(suggested[0].name, name);
        assert_eq!(suggested[0].signals, actual);
        true
    });
    assert!(reference.is_empty());
    assert_eq!(seen, [627_119, 613_937, 372_881]);
    println!(
        "All {} records verified against both CSVs and both exact lookup paths.",
        index.len()
    );
}
