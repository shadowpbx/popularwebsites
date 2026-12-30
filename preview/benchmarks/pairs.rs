use std::{
    env::args,
    fs::File,
    hint::black_box,
    io::{BufRead, BufReader},
    path::Path,
    time::Instant,
};
fn main() {
    let filename = args().nth(1).unwrap_or_else(|| "top-1m.idx".into());
    let t = Instant::now();
    let snapshot = domain_search::load(Path::new(&filename)).unwrap();
    let index = snapshot.compact().unwrap();
    let elapsed = t.elapsed().as_micros();
    let mut inp = BufReader::new(File::open("top-1m.csv").unwrap());
    let mut buf = Vec::with_capacity(300);
    const N: usize = 2048;
    let mut keys = Vec::<(Vec<u8>, u32)>::with_capacity(N);
    let mut actual = [0; N];
    let mut total = 0;
    let mut nanos = 0;
    loop {
        keys.clear();
        for _ in 0..N {
            buf.clear();
            if inp.read_until(b'\n', &mut buf).unwrap() == 0 {
                break;
            }
            let line = std::str::from_utf8(&buf).unwrap().trim_end();
            let (rank, name) = line.split_once(',').unwrap();
            keys.push((name.as_bytes().to_vec(), rank.parse().unwrap()));
        }
        if keys.is_empty() {
            break;
        }
        let start = Instant::now();
        for (i, (name, _)) in keys.iter().enumerate() {
            actual[i] = index.exact(black_box(name)).unwrap();
        }
        nanos += start.elapsed().as_nanos();
        for (i, (_, r)) in keys.iter().enumerate() {
            assert_eq!(actual[i], *r);
        }
        total += keys.len();
    }
    assert_eq!(total, index.len());
    println!(
        "{},{:.2},{:.2}",
        total,
        elapsed as f64 / 1e3,
        nanos as f64 / total as f64
    );
}
