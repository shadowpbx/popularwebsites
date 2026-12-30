use atlas_combined::{build, load, source::merge, Index, Mode, Sort};

#[test]
fn small_roundtrip_with_overlapping_sources() {
    let tranco="1,a.io\n2,b.io\n3,only.org\n4,example.com\n5,example.com.au\n6,example.com.br\n7,www.example.com";
    let crux="origin,rank\nhttp://www.example.com:8080,50000\nhttps://example.com,5000\nhttps://login.example.com,1000\nhttps://b.io,500000\nhttps://www.com,1000";
    let rows = merge(tranco, crux).unwrap();
    for step in [1, 2, 3, 5, 96, 255] {
        let raw = build::encode(&rows, step, 256, 256).unwrap();
        let db = Index::open(&raw).unwrap();
        assert_eq!((db.len(), db.ranked(), db.crux_names()), (9, 7, 4));
        for &(k, s) in &rows {
            assert_eq!(db.exact(k.as_bytes()), Some(s));
            assert_eq!(db.suggest(k, 5)[0].name, k);
        }
        assert_eq!(db.prefix(b"example.", 100, Sort::Alphabetical, 0).total, 3);
        assert_eq!(
            db.query(
                "https://www.example.com/?q=x",
                Mode::Prefix,
                Sort::Relevance,
                0,
                5
            )
            .unwrap()
            .page
            .rows[0]
                .signals
                .tranco,
            7
        );
        assert_eq!(
            db.query("example.com.", Mode::Exact, Sort::Tranco, 0, 5)
                .unwrap()
                .page
                .rows[0]
                .signals
                .crux(),
            5000
        );
        assert!(db.suggest("absent", 5).is_empty());
    }
}

#[test]
fn damaged_index_is_not_searched() {
    let mut raw = load("domains.idx").unwrap();
    for len in [0, 1, 16, 28, 55, 1260, raw.len() - 1] {
        assert!(Index::open(&raw[..len]).is_err());
    }
    for i in [0, 4, 12, 500, raw.len() / 2, raw.len() - 1] {
        raw[i] ^= 0x80;
        assert!(Index::open(&raw).is_err());
        raw[i] ^= 0x80;
    }
}

#[test]
fn real_suggestions_and_reachability() {
    let raw = load("domains.idx").unwrap();
    let db = Index::open(&raw).unwrap();
    assert_eq!(db.len(), 1_613_937);
    assert_eq!(db.ranked(), 1_000_000);
    assert_eq!(db.crux_names(), 986_818);
    assert!(db.file_bytes() + db.extra_bytes() < 10_000_000);
    for (q, goal) in [
        ("a", "apple.com"),
        ("ama", "amazon.com"),
        ("gOo", "google.com"),
        ("FB", "fb.com"),
        (" wha ", "whatsapp.com"),
        ("ez", "ezgif.com"),
        ("discord", "discord.com"),
        ("dis", "discord.com"),
        ("wik", "wikipedia.org"),
        ("gma", "gmail.com"),
        ("docs", "docs.google.com"),
        ("off", "office.com"),
        ("mail.g", "mail.google.com"),
        ("amazonaw", "amazonaws.com"),
        ("googleapis.com", "googleapis.com"),
        ("fbcdn.net", "fbcdn.net"),
        ("ezviz7.com", "ezviz7.com"),
    ] {
        let five = db.suggest(q, 5);
        assert_eq!(five[0].name, goal, "{q}");
        assert_eq!(db.suggest(q, 1), five[..1]);
        let prefix = q.trim().to_ascii_lowercase();
        assert!(five.iter().all(|h| h.name.starts_with(&prefix)));
        assert!(db
            .prefix(prefix.as_bytes(), 5, Sort::Relevance, 0)
            .rows
            .starts_with(&five));
    }
    for q in [
        "",
        "?test",
        "#7",
        "*foo",
        "http://google.com",
        "hello world",
        "é",
        "no-such-domain.invalid",
    ] {
        assert!(db.suggest(q, 5).is_empty());
    }
    for limit in [0, 101, usize::MAX] {
        assert!(db.suggest("a", limit).is_empty());
    }
    let t = db.prefix(b"ama", 10, Sort::Tranco, 0);
    assert_eq!(t.total, 1008);
    assert_eq!(t.rows[0].name, "amazonaws.com");
    assert_eq!(
        db.prefix(b"wha", 1, Sort::Tranco, 0).rows[0].name,
        "whatsapp.net"
    );
}
#[test]
fn rank_url_modes_and_bad_queries() {
    let raw = load("domains.idx").unwrap();
    let db = Index::open(&raw).unwrap();
    let search = |text: &str| db.query(text, Mode::Prefix, Sort::Relevance, 0, 10);
    for (q, name) in [
        ("#3", "amazonaws.com"),
        ("#1,000,000", "datensysteme.de"),
        ("HTTPS://WWW.GOOGLE.COM:443/path?x#test", "google.com"),
        ("https://www.gov.uk", "www.gov.uk"),
        ("https://user@MAIL.Google.COM/", "mail.google.com"),
    ] {
        let a = search(q).unwrap();
        assert_eq!(a.page.total, 1);
        assert_eq!(a.page.rows[0].name, name);
    }
    for q in [
        "#0",
        "#1,00",
        "#",
        "#1,000,001",
        "https://",
        "file:///bad",
        "https://name:65536",
        "foo bar",
    ] {
        assert!(search(q).is_err(), "{q}");
    }
    assert_eq!(search("goo*").unwrap().page.total, 2109);
    let found = search("*pedia*").unwrap();
    assert_eq!(found.mode, Mode::Contains);
    assert!(found.page.total >= 662);
    assert!(found.page.rows.iter().all(|h| h.name.contains("pedia")));
    assert_eq!(
        search("google.com").unwrap().page.rows[0].name,
        "google.com"
    );
}
#[test]
fn page_cursors_never_skip_or_repeat_a_name() {
    let raw = load("domains.idx").unwrap();
    let db = Index::open(&raw).unwrap();
    let keys = [
        "",
        "a",
        "go",
        "goo",
        "ama",
        "login.",
        "login.m",
        "google.com",
        "xxx.invalid",
        "z",
        "0",
        "zzzzz",
        "-",
        ".",
        "_",
    ];
    let mut sizes = vec![0; keys.len()];
    let mut expected = Vec::new();
    db.visit(|k, s| {
        for (i, q) in keys.iter().enumerate() {
            if k.starts_with(q.as_bytes()) {
                sizes[i] += 1;
            }
        }
        if k.starts_with(b"ama") {
            expected.push((k.to_vec(), s));
        }
        true
    });
    for (&k, n) in keys.iter().zip(sizes) {
        for sort in [Sort::Relevance, Sort::Alphabetical] {
            let p = db.prefix(k.as_bytes(), 100, sort, 0);
            assert_eq!(p.total, n, "{k}");
            assert_eq!(p.rows.len(), n.min(100));
        }
    }
    for sort in [Sort::Alphabetical, Sort::Tranco, Sort::Relevance] {
        let mut after = 0;
        let mut got = vec![];
        while got.len() < expected.len() {
            let page = db.prefix(b"ama", 37, sort, after);
            assert_eq!(page.total, expected.len());
            assert!(page.next > after);
            after = page.next;
            got.extend(
                page.rows
                    .into_iter()
                    .map(|h| (h.name.into_bytes(), h.signals)),
            );
        }
        assert!(db.prefix(b"ama", 37, sort, after).rows.is_empty());
        if sort == Sort::Tranco {
            assert!(got.windows(2).all(|w| {
                let rank = |i: usize| match w[i].1.tranco {
                    0 => u32::MAX,
                    t => t,
                };
                rank(0) <= rank(1)
            }));
        }
        if sort != Sort::Alphabetical {
            got.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        }
        assert_eq!(got, expected);
    }
}
