use std::{env, process::Command};
fn main() {
    let inputs: Vec<_> = env::args().skip(2).collect();
    let n = env::args().nth(1).unwrap().parse::<usize>().unwrap();
    println!("round,program,index,hits_ns,misses_ns,prefix_ns,index_bytes,data_bytes,peak_mb");
    for i in 0..n {
        for j in 0..inputs.len() {
            let index = if i % 2 == 0 { j } else { inputs.len() - 1 - j };
            let (name, file) = inputs[index]
                .split_once(':')
                .unwrap_or((&inputs[index], "top-1m.idx"));
            let out = Command::new("prlimit")
                .args([
                    "--as=9999999",
                    "--",
                    &format!("./{name}"),
                    "--index",
                    file,
                    "--bench",
                ])
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{name}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
            let string = String::from_utf8(out.stdout).unwrap();
            let lines: Vec<_> = string.lines().collect();
            let times: Vec<_> = lines[..3]
                .iter()
                .map(|s| {
                    s.split(" ns/query")
                        .next()
                        .unwrap()
                        .split_whitespace()
                        .last()
                        .unwrap()
                })
                .collect();
            let datas: Vec<_> = lines[5..7]
                .iter()
                .map(|s| {
                    s.split('(')
                        .nth(1)
                        .unwrap()
                        .split_whitespace()
                        .next()
                        .unwrap()
                })
                .collect();
            println!(
                "{i},{name},{file},{},{},{},{},{},{}",
                times[0],
                times[1],
                times[2],
                datas[0],
                datas[1],
                lines[8].split_whitespace().nth(3).unwrap()
            );
        }
    }
}
