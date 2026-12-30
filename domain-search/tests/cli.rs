use domain_search::{build, load, normalize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const CSV:&str="1,zeta.org\r\n2,google.com\r\n3,goo.gl\r\n4,alphabet.net\r\n5,docs.google.com\r\n6,googledemo.net\r\n7,good.org\r\n";

struct Fixture {
    dir: PathBuf,
    source: PathBuf,
    index: PathBuf,
}
impl Fixture {
    fn new(data: impl AsRef<[u8]>) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("domain-search-{}-{n}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let source = dir.join("names.csv");
        fs::write(&source, data).unwrap();
        let index = dir.join("data.idx");
        Self { dir, source, index }
    }
    fn build(&self) {
        self.ok(&["--build", "names.csv"]);
    }
    fn cmd(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_domains"));
        c.current_dir(&self.dir).env("TRANCO_INDEX", &self.index);
        c
    }
    fn ok(&self, args: &[&str]) -> String {
        let result = self.cmd().args(args).output().unwrap();
        stdout(result)
    }
    fn fail(&self, args: &[&str]) {
        let o = self.cmd().args(args).output().unwrap();
        assert_eq!(o.status.code(), Some(1), "{args:?} {o:?}");
        assert!(!o.stderr.is_empty());
    }
    fn stdin(&self, input: &str) -> String {
        let mut p = self
            .cmd()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        p.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
        stdout(p.wait_with_output().unwrap())
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.dir).unwrap();
    }
}
fn stdout(result: Output) -> String {
    assert!(result.status.success(), "{result:?}");
    String::from_utf8(result.stdout).unwrap()
}

#[test]
fn exact_and_url_queries() {
    let f = Fixture::new(CSV);
    f.build();
    assert_eq!(
        f.ok(&[
            "GOOGLE.COM.",
            "https://user:p@docs.GOOGLE.com:443/p?q=foo#bar",
            "no.example"
        ]),
        "2\tgoogle.com\n5\tdocs.google.com\nNo match\n"
    );
    assert_eq!(
        f.ok(&["#4", "goo.gl", "#8"]),
        "4\talphabet.net\n3\tgoo.gl\nNo match\n"
    );
    assert_eq!(f.ok(&["--rank", "1"]), "1\tzeta.org\n");
    assert_eq!(
        f.ok(&["--check", "names.csv"]),
        "Verified 7 domain and rank pairs.\n"
    );
    assert_eq!(f.ok(&["--export"]), CSV);
    assert_eq!(
        f.ok(&["--list"]),
        "zeta.org\ngoogle.com\ngoo.gl\nalphabet.net\ndocs.google.com\ngoogledemo.net\ngood.org\n"
    );
    assert_eq!(
        normalize(" //Example.Org:443/test ", true).unwrap(),
        "example.org"
    );
    assert_eq!(normalize("domain.", false).unwrap(), "domain.");
    for bad in [
        "ftp://google.com",
        "http://",
        "a:65536",
        "bad address",
        "+",
        "é.com",
    ] {
        assert!(normalize(bad, true).is_err());
    }
}

#[test]
fn result_order_and_limits() {
    let f = Fixture::new(CSV);
    f.build();
    assert_eq!(
        f.ok(&["--limit", "2", "GOO*"]),
        "2\tgoogle.com\n3\tgoo.gl\n"
    );
    assert_eq!(
        f.ok(&["--prefix", "goo", "--alpha", "-n", "2"]),
        "3\tgoo.gl\n7\tgood.org\n"
    );
    assert_eq!(
        f.ok(&["--contains", "google", "--top"]),
        "2\tgoogle.com\n5\tdocs.google.com\n6\tgoogledemo.net\n"
    );
    assert_eq!(
        f.ok(&["*google*", "--alpha", "-n", "1"]),
        "5\tdocs.google.com\n"
    );
    assert_eq!(f.ok(&["--limit", "1", "*"]), "1\tzeta.org\n");
    assert_eq!(f.ok(&["nothing*", "*nothing*"]), "No match\nNo match\n");
    assert!(f.ok(&["--stats"]).contains("7 ranked domains"));
    assert!(f.ok(&["--bench"]).contains("Exact hits"));
    assert_eq!(
        f.stdin("zeta.org\n\n#2\n:q\n#3\n"),
        "1\tzeta.org\n2\tgoogle.com\n"
    );
    let batch = f.stdin("bad query\n#0\nGOO.GL\n");
    assert_eq!(batch.matches("Invalid query").count(), 2);
    assert!(batch.ends_with("3\tgoo.gl\n"));
    for args in [
        &["--limit", "0"][..],
        &["--rank", "0"],
        &["--prefix"],
        &["--replace"],
        &["--unknown"],
        &["--limit", "1001"],
        &["--list", "x"],
        &["--rank", "--prefix", "x"],
    ] {
        f.fail(args);
    }
}

#[test]
fn tiny_and_unranked_input() {
    for (data, expected) in [
        ("a", "1,a\r\n"),
        ("\u{feff}z\nab\nabc\n", "1,z\r\n2,ab\r\n3,abc\r\n"),
        (
            "1,a.b\r\n2,a.bg\n3,abcd.x",
            "1,a.b\r\n2,a.bg\r\n3,abcd.x\r\n",
        ),
        (
            "foo.bar\nfoo.baz\nfoo.net\n",
            "1,foo.bar\r\n2,foo.baz\r\n3,foo.net\r\n",
        ),
    ] {
        let f = Fixture::new(data);
        f.build();
        assert_eq!(f.ok(&["--export"]), expected);
        f.ok(&["--check", "names.csv"]);
    }
}

#[test]
fn failed_build_preserves_previous_index() {
    let f = Fixture::new(CSV);
    f.build();
    let original = fs::read(&f.index).unwrap();
    f.fail(&["--build", "names.csv"]);
    for invalid in [
        "",
        "a.com\n\n",
        "1,a.com\n3,b.com",
        "a.com\nb.com\na.com",
        "1,a.com\nb.com",
        "1,a.com,x",
        "https://a.com",
        "GOOGLE.COM",
        &"a".repeat(254),
        &"x".repeat(3000),
    ] {
        fs::write(&f.source, invalid).unwrap();
        f.fail(&["--build", "names.csv", "--replace"]);
        assert_eq!(fs::read(&f.index).unwrap(), original);
        assert_eq!(fs::read_dir(&f.dir).unwrap().count(), 2);
    }
    fs::write(&f.source, "ok.org").unwrap();
    f.fail(&["--check", "names.csv"]);
    f.ok(&["--build", "names.csv", "--replace"]);
    assert_eq!(f.ok(&["--export"]), "1,ok.org\r\n");
    f.fail(&["--build", "names.csv", "--index", "names.csv", "--replace"]);
    assert_eq!(fs::read_to_string(&f.source).unwrap(), "ok.org");
}

#[test]
fn autocomplete_is_a_shortlist_and_keeps_original_ranks() {
    let f = Fixture::new(
        "marketplace.org\nmarket.com\nmarketing.net\nmarker.com\nmark.net\nmarket.com.au\nmarket.com.cn\nmarket.com.br\nmarket.co\n",
    );
    f.build();
    assert_eq!(
        f.ok(&["--suggest", "MaRkeT", "--limit", "1"]),
        "2\tmarket.com\n"
    );
    assert_eq!(
        f.stdin(":suggest market\n:quit\n").lines().next(),
        Some("2\tmarket.com")
    );
    // The low-ranked full label 'mark' is outside the three candidates.
    assert_eq!(
        f.ok(&["--suggest", "mark", "-n", "1"]),
        "1\tmarketplace.org\n"
    );
    assert_eq!(
        f.ok(&["--prefix", "market", "-n", "1"]),
        "1\tmarketplace.org\n"
    );
    // Even when exact is outside the requested shortlist, it wins once.
    assert_eq!(
        f.ok(&["--suggest", "market.co", "-n", "2"]),
        "9\tmarket.co\n2\tmarket.com\n"
    );
    assert_eq!(
        f.ok(&["--suggest", "market.co"])
            .matches("\tmarket.co\n")
            .count(),
        1
    );
    for text in [
        "#1",
        "market*",
        "*mark*",
        "bad name",
        "https://market.com",
        "foo@market.com",
        "absent",
    ] {
        assert_eq!(f.ok(&["--suggest", text]), "No match\n");
    }
}

#[test]
fn reject_corrupt_or_incomplete_index() {
    let f = Fixture::new(CSV);
    f.build();
    let mut bytes = fs::read(&f.index).unwrap();
    bytes[9] ^= 1;
    fs::write(&f.index, &bytes).unwrap();
    f.fail(&["--stats"]);
    f.fail(&["--build", "names.csv", "--replace"]);
    for n in [0, 10, bytes.len() - 1] {
        fs::write(&f.index, &bytes[..n]).unwrap();
        assert!(load(&f.index).is_err());
    }
}

#[cfg(unix)]
#[test]
fn refuse_symlink_replacement() {
    let f = Fixture::new(CSV);
    f.build();
    let link = f.dir.join("link.idx");
    std::os::unix::fs::symlink(&f.index, &link).unwrap();
    assert!(build(&f.source, &link, true).is_err());
    assert!(link.is_symlink());
}

fn validate_file(source: &Path, dest: &Path, ranked: &[String]) {
    build(source, dest, false).unwrap();
    let snapshot = load(dest).unwrap();
    assert_eq!(snapshot.verify(source).unwrap(), ranked.len());
    let p = snapshot.compact().unwrap();
    assert_eq!(p.at_rank(0), None);
    assert_eq!(p.at_rank((ranked.len() + 1) as u32), None);
    for i in [0, 1, 4095, 4096, ranked.len() - 1] {
        assert_eq!(
            p.at_rank((i + 1) as u32),
            Some(ranked[i].as_bytes().to_vec())
        );
    }
    let mut ordered: Vec<_> = ranked
        .iter()
        .enumerate()
        .map(|(i, s)| (s.as_bytes(), (i + 1) as u32))
        .collect();
    ordered.sort_unstable();
    let mut pos = 0;
    p.walk(|k, r| {
        assert_eq!((k, r), ordered[pos]);
        pos += 1;
        true
    });
    assert_eq!(pos, ranked.len());
    pos = 0;
    p.ranked(|key, rank| {
        assert_eq!(key, ranked[pos].as_bytes());
        assert_eq!(rank, pos as u32 + 1);
        pos += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(pos, ranked.len());
    for needle in [
        "",
        "d",
        "do",
        "dom",
        "doma",
        "domain-00",
        "domain-00000",
        "domain-000001",
        "domain-0000012.",
        "domain-0000013.",
        "domain-1000",
        "domain-zzzz",
        "z",
        "-",
        "_",
        "...",
    ] {
        for limit in [0, 1, 13, 100_000] {
            let mut expected = ordered
                .iter()
                .filter(|(k, _)| k.starts_with(needle.as_bytes()))
                .take(limit);
            p.prefix(needle.as_bytes(), limit, |k, r| {
                assert_eq!(expected.next(), Some(&(k, r)))
            });
            assert_eq!(expected.next(), None);
        }
    }
    for missing in [
        "domain-00000120",
        "domain-0000012.xyz",
        "domain-0000012",
        "dom",
        "domain-a.com",
        "zz",
        "zza",
    ] {
        assert_eq!(p.exact(missing.as_bytes()), None);
    }
}

#[test]
fn merge_multiple_runs_and_round_trip_long_shared_prefixes() {
    // Cross both the external sort boundary and the rank export batch size.
    let mut names: Vec<_> = (0..65_555)
        .rev()
        .map(|i| format!("domain-{i:07}.com"))
        .collect();
    names.extend(
        [
            "d",
            "do",
            "dom.x",
            "dom.zz",
            "-example.org",
            "_test.org",
            "zzb",
        ]
        .map(String::from),
    );
    names.push(format!("{}.org", "x".repeat(249)));
    names.push(format!("{}y.org", "x".repeat(248)));
    let f = Fixture::new(names.join("\n"));
    validate_file(&f.source, &f.index, &names);
}

/// Run with cargo test --release --test cli snapshot_memory -- --ignored
/// Linux enforces the limit on each complete CLI process from the instant
/// it starts, including the executable, stack, allocator and index buffers.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires the local million-domain CSV, a release build and prlimit"]
fn snapshot_memory() {
    use std::io::{BufRead, BufReader};
    let f = Fixture::new([]);
    let csv = Path::new(env!("CARGO_MANIFEST_DIR")).join("../top-1m.csv");
    let limited = || {
        let mut cmd = Command::new("prlimit");
        cmd.args(["--as=9999999", "--", env!("CARGO_BIN_EXE_domains")])
            .env("TRANCO_INDEX", &f.index);
        cmd
    };
    for args in [&["--build"][..], &["--build", "--replace"], &["--check"]] {
        let log = stdout(limited().args(args).arg(&csv).output().unwrap());
        assert!(log.contains("1000000"));
    }
    let stats = stdout(limited().arg("--bench").output().unwrap());
    assert!(stats.contains("200000 queries"));
    assert!(stats.contains("Peak program RAM"));
    let hits = stdout(
        limited()
            .args(["--limit", "1000", "*", "*wiki*", "goo*", "#25", "#999999"])
            .output()
            .unwrap(),
    );
    assert!(hits.lines().count() >= 1002);
    let mut exported = limited()
        .arg("--export")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut result = BufReader::new(exported.stdout.take().unwrap());
    let mut source = BufReader::new(fs::File::open(&csv).unwrap());
    let (mut got, mut expected) = (Vec::new(), Vec::new());
    loop {
        got.clear();
        expected.clear();
        result.read_until(b'\n', &mut got).unwrap();
        source.read_until(b'\n', &mut expected).unwrap();
        assert_eq!(got, expected);
        if expected.is_empty() {
            break;
        }
    }
    assert!(exported.wait().unwrap().success());
}
