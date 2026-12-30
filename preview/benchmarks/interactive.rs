//! Usage from the preview root: ./interactive 5 released:compact.idx whole:s7.idx whole:compact.idx
use std::{
    env,
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    time::Instant,
};
fn main() {
    let mut golden: Vec<Vec<u8>> = vec![];
    let mut programs: Vec<_> = env::args().skip(2).collect();
    let rounds = env::args().nth(1).unwrap().parse::<usize>().unwrap();
    println!("round,program,index,query,samples,median_us");
    for round in 0..rounds {
        for name in &programs {
            let (file, index) = name.split_once(':').unwrap_or((name, "top-1m.idx"));
            let mut child = Command::new("prlimit")
                .args(["--as=9999999", "--", &format!("./{file}"), "--index", index])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let mut reader = BufReader::new(child.stdout.take().unwrap());
            let mut writer = child.stdin.take().unwrap();
            let mut buf = Vec::with_capacity(4096);
            let mut request = |q: &str, n, out: &mut Vec<u8>| {
                out.clear();
                writeln!(writer, "{q}").unwrap();
                writer.flush().unwrap();
                for _ in 0..n {
                    assert_ne!(0, reader.read_until(b'\n', out).unwrap());
                }
            };
            request("google.com", 1, &mut buf);
            for (j, (q, lines, times)) in [
                ("google.com", 1, 501),
                ("goo*", 10, 301),
                ("a*", 10, 101),
                ("go*", 10, 101),
                ("google*", 10, 201),
                ("*pedia*", 10, 15),
                ("*com*", 10, 11),
                ("*wiki*", 10, 11),
                ("*qzxq*", 1, 11),
                ("*no-such-domain-here-12345*", 1, 9),
                ("#999999", 1, 21),
                ("#25", 1, 101),
            ]
            .into_iter()
            .enumerate()
            {
                request(q, lines, &mut buf);
                if j >= golden.len() {
                    golden.push(buf.clone());
                }
                assert_eq!(golden[j], buf, "mismatch on {q}");
                let mut us: Vec<_> = (0..times)
                    .map(|_| {
                        let t = Instant::now();
                        request(q, lines, &mut buf);
                        let nanos = t.elapsed().as_nanos();
                        assert_eq!(golden[j], buf, "mismatch on {q}");
                        nanos
                    })
                    .collect();
                us.sort_unstable();
                println!(
                    "{round},{file},{index},{q},{times},{:.3}",
                    us[times / 2] as f64 / 1000.
                );
            }
            drop(writer);
            assert!(child.wait().unwrap().success());
        }
        programs.reverse();
    }
}
