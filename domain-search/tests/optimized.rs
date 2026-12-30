use domain_search::{contains_fragment, load};
use std::path::Path;

#[test]
fn fragment_search_matches_reference() {
    let mut seed = 11253217u64;
    let mut byte = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((seed >> 32) % 5) as u8 + b'a'
    };
    for length in 0..=253 {
        let key: Vec<_> = (0..length).map(|_| byte()).collect();
        for n in 0..=length.min(25) {
            for at in [0, (length - n) / 2, length - n] {
                assert!(contains_fragment(&key, &key[at..at + n]));
            }
        }
        for n in 1..=33 {
            let q: Vec<_> = (0..n).map(|_| byte()).collect();
            assert_eq!(contains_fragment(&key, &q), key.windows(n).any(|p| p == q));
        }
    }
}

#[test]
#[ignore = "uses the original million-domain snapshot"]
fn suggestions_and_bucket_counts_match_csv() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let snapshot = load(&root.join("top-1m.idx")).unwrap();
    let p = snapshot.compact().unwrap();
    let csv = std::fs::read_to_string(root.join("top-1m.csv")).unwrap();
    for (text, expected) in [
        ("g", "google.com"),
        ("goo", "google.com"),
        ("Google", "google.com"),
        ("fb", "fb.com"),
        ("face", "facebook.com"),
        ("amazon", "amazon.com"),
        ("wiki", "wikipedia.org"),
        ("github", "github.com"),
        ("x", "x.com"),
        ("google.com.hk", "google.com.hk"),
    ] {
        let first = p.suggest(text, 1);
        assert_eq!(first[0].1, expected.as_bytes());
        assert_eq!(first, p.suggest(text, 5)[..1]);
    }
    for text in [
        "a", "g", "go", "goo", "zzz", "www", "xn-", "1", "a.", "aa", "_", "-", ".",
    ] {
        let matches: Vec<_> = csv
            .lines()
            .filter_map(|line| {
                let (rank, name) = line.split_once(',').unwrap();
                name.starts_with(text)
                    .then(|| (rank.parse::<u32>().unwrap(), name.as_bytes().to_vec()))
            })
            .collect();
        let key = text.as_bytes();
        assert_eq!(p.short_prefix_count(key), Some(matches.len()), "{text}");
        for limit in [1, 5, 10, 25, 50, 100, 1000] {
            let results = p.best(key, false, limit);
            assert_eq!(
                results,
                matches[..matches.len().min(limit)],
                "{text}/{limit}"
            );
        }
    }
    assert_eq!(p.short_prefix_count(b""), Some(p.len()));
    assert_eq!(p.short_prefix_count(b"wiki"), None);
    assert_eq!(p.short_prefix_count(b"!"), None);
    assert!(p.suggest("goo", 0).is_empty());
    assert!(p.suggest("", 5).is_empty());
    assert!(p.suggest(&"a".repeat(254), 5).is_empty());
}

// Verify ranks for the early-return path, a mix of cached and uncached hits,
// the full scan path, and alphabetical prefix boundaries against the raw CSV.
#[test]
#[ignore = "uses the original million-domain snapshot"]
fn popularity_matches_csv() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let snapshot = load(&root.join("top-1m.idx")).unwrap();
    let p = snapshot.compact().unwrap();
    let csv = std::fs::read_to_string(root.join("top-1m.csv")).unwrap();
    for term in [
        "",
        "a",
        "go",
        "goo",
        "googl",
        "google",
        "google.",
        "x",
        "-",
        "_",
        "8",
        "amazon",
        "wiki",
        "pedia",
        "api",
        "datensysteme.de",
        "fox",
        "microsoftpersonalcontent.com",
        "microsoftpersonalcontent",
        "personalcontent.com",
        "clinicaltrialrecruiting.com",
        "trialrecruiting.com",
        "no-such-domain-here-12345",
        "xn--",
        "ads",
        "example",
        "server",
        "cdn",
        "github",
        "bank",
        "edu",
        "openai",
        "co.uk",
        ".com",
    ] {
        for inner in [false, true] {
            let enough = 1000;
            let hits: Vec<_> = csv
                .lines()
                .enumerate()
                .filter_map(|(i, row)| {
                    let (_, name) = row.split_once(',').unwrap();
                    let ok = if inner {
                        name.contains(term)
                    } else {
                        name.starts_with(term)
                    };
                    ok.then(|| ((i + 1) as u32, name.as_bytes().to_vec()))
                })
                .take(enough)
                .collect();
            if inner && term.len() > 16 {
                let mut found = Vec::new();
                p.containing(term.as_bytes(), |k, r| {
                    found.push((r, k.to_vec()));
                    true
                });
                found.sort_unstable();
                assert_eq!(found, hits);
            }
            for limit in [0, 1, 10, 37, enough] {
                assert_eq!(
                    p.best(term.as_bytes(), inner, limit),
                    hits[..limit.min(hits.len())],
                    "term={term} inner={inner} limit={limit}"
                );
            }
        }
    }
}
