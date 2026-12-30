use super::*;
use crate::index::{CONTAINS, EXACT, PREFIX, SUFFIX};
use std::io::Cursor;

fn build(csv: &str) -> Index {
    let (n, rows) = train::load(Cursor::new(csv)).unwrap();
    let encoded = train::pack(n, &rows).unwrap();
    let index = Index::open(encoded).unwrap();
    verify(&index, n, &rows).unwrap();
    index
}

#[test]
fn collapse_aliases_and_keep_an_observed_origin() {
    let index = build("origin,rank\nhttp://example.org,1000\nhttps://www.example.org,5000\nhttps://m.example.org:8443,5000\nhttps://www.com,10000\nhttp://alt.test:8080,1000\n");
    assert_eq!((index.count, index.origins), (4, 5));
    for (term, expected, link) in [
        (
            "HTTPS://WWW.ExAmple.Org:443/path?q=yes#item",
            "example.org",
            "https://www.example.org",
        ),
        (
            "m.example.org",
            "m.example.org",
            "https://m.example.org:8443",
        ),
        ("www.com", "www.com", "https://www.com"),
        ("alt.test.", "alt.test", "http://alt.test:8080"),
    ] {
        let q = Search::parse(term, EXACT).unwrap();
        let page = index.page(&q, 0, 10, false);
        assert_eq!(page.total, 1);
        let (name, addr) = &page.rows[0];
        assert_eq!(name, expected);
        assert_eq!(addr.url(name), link);
    }
}

#[test]
fn sorting_and_link_selection_ignore_the_input_order_and_rank_group() {
    let a =
        "origin,rank\nhttps://www.abc.com,1000\nhttps://abc.com,1000000\nhttps://xyz.test,1000\n";
    let b =
        "origin,rank\nhttps://xyz.test,1000000\nhttps://abc.com,1000\nhttps://www.abc.com,1000\n";
    let encode = |csv: &str| {
        let (n, rows) = train::load(Cursor::new(csv)).unwrap();
        assert_eq!(rows[0].addr.url(&rows[0].name), "https://abc.com");
        train::pack(n, &rows).unwrap()
    };
    assert_eq!(encode(a), encode(b));
}

#[test]
fn block_boundaries_and_pagination_match_a_direct_scan() {
    // Many identical four-byte heads, many blocks, a partial last block and
    // prefixes ending before, between, and after the indexed names.
    let mut csv = String::from("origin,rank\n");
    let mut expected = Vec::new();
    for i in 0..181 {
        let tld = if i % 3 == 0 { "org" } else { "com" };
        let name = format!("example-{i:03}.{tld}");
        csv.push_str(&format!("https://{name},1000\n"));
        expected.push(name);
    }
    let index = build(&csv);
    for (text, mode) in [
        ("", PREFIX),
        ("ex", PREFIX),
        ("a", PREFIX),
        ("z", PREFIX),
        ("example-01*", EXACT),
        ("example-015.org", EXACT),
        ("example-016.org", EXACT),
        ("example-000.org", EXACT),
        ("example-180.org", EXACT),
        ("*.org", PREFIX),
        ("*le-0*", SUFFIX),
        ("0", CONTAINS),
        ("com", SUFFIX),
        ("x", SUFFIX),
    ] {
        let q = Search::parse(text, mode).unwrap();
        let mut matches: Vec<String> = expected
            .iter()
            .filter(|s| match q.mode {
                EXACT => **s == q.term,
                PREFIX => s.starts_with(&q.term),
                CONTAINS => s.contains(&q.term),
                SUFFIX => s.ends_with(&q.term),
                _ => unreachable!(),
            })
            .cloned()
            .collect();
        for reverse in [false, true] {
            if reverse {
                matches.reverse();
            }
            for offset in [0, 1, 15, 16, 17, 32, 60, 93, 169, 180, 181] {
                let page = index.page(&q, offset, 17, reverse);
                assert_eq!(page.total, matches.len());
                assert_eq!(
                    page.rows.iter().map(|r| &r.0).collect::<Vec<_>>(),
                    matches.iter().skip(offset).take(17).collect::<Vec<_>>(),
                    "{text} page {offset}"
                );
            }
        }
    }
}

#[test]
fn malformed_data_and_queries_are_rejected() {
    for text in [
        "bad name",
        "x*y",
        "ftp://example.org",
        "https://user@example.com",
        "x:70000",
        "#25",
        "<b>",
    ] {
        assert!(Search::parse(text, PREFIX).is_err(), "{text}");
    }
    for row in [
        "broken",
        "http://example.com:0,1000",
        "https://..,1000",
        "https://x.org,0",
        "file://host.local,100",
        "https://x.org/path,100",
    ] {
        assert!(train::load(Cursor::new(format!("origin,rank\n{row}\n"))).is_err());
    }
    let (n, rows) = train::load(Cursor::new("origin,rank\nhttps://example.org,1000\n")).unwrap();
    let mut buf = train::pack(n, &rows).unwrap();
    assert!(Index::open(buf.clone()).is_ok());
    for i in 0..buf.len() {
        assert!(Index::open(buf[..i].to_vec()).is_err());
    }
    buf[12] ^= 128;
    assert!(Index::open(buf.clone()).is_err());
    buf.truncate(buf.len() - 4);
    buf.extend(codec::checksum(&buf).to_le_bytes());
    assert!(Index::open(buf).is_err());
}

#[test]
fn shipped_snapshot() {
    let data = fs::read("domains.idx").unwrap();
    let size = data.len();
    let index = Index::open(data).unwrap();
    assert_eq!((index.origins, index.count), (1_000_000, 986_818));
    let complete = |s| index.completions(&Search::parse(s, PREFIX).unwrap());
    assert_eq!(complete("facebook"), ["facebook.com"]);
    assert_eq!(complete("google"), ["google.com", "google.org"]);
    assert!(complete("ezviz7").is_empty());
    assert!(size + index.extra_bytes() < 10_000_000);
    for (text, n) in [
        ("https://www.facebook.com", 1),
        ("ezviz7.com", 0),
        ("goo*", 1447),
        ("*pedia*", 601),
        ("*.co.uk", 9812),
    ] {
        let q = Search::parse(text, PREFIX).unwrap();
        assert_eq!(index.page(&q, 0, 10, false).total, n, "{text}");
    }
}
