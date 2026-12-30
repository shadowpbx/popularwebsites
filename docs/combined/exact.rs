//! Time successful exact lookups across the full combined snapshot.
//! Stage a short batch so source iteration and verification are outside the timer.
use atlas_combined::{load, Index, Signals};
use std::{hint::black_box, io, time::Instant};

const BATCH: usize = 128;

fn main() -> io::Result<()> {
    let data = load("combined/domains.idx")?;
    let db = Index::open(&data)?;
    let mut keys = [[0u8; 253]; BATCH];
    let mut lengths = [0usize; BATCH];
    let mut expected = [Signals::default(); BATCH];
    let mut actual = [None; BATCH];

    println!("pass,lookups,total_ns,mean_us");
    for pass in 1..=5 {
        let mut total = 0;
        let mut filled = 0;
        let mut nanos = 0;
        db.visit(|name, signals| {
            keys[filled][..name.len()].copy_from_slice(name);
            lengths[filled] = name.len();
            expected[filled] = signals;
            filled += 1;
            if filled == BATCH || total + filled == db.len() {
                let start = Instant::now();
                for i in 0..filled {
                    actual[i] = db.exact(black_box(&keys[i][..lengths[i]]));
                }
                nanos += start.elapsed().as_nanos();
                for i in 0..filled {
                    assert_eq!(actual[i], Some(expected[i]), "record {}", total + i);
                }
                total += filled;
                filled = 0;
            }
            true
        });
        assert_eq!(total, db.len());
        let mean = nanos as f64 / (total as f64 * 1000.0);
        println!("{pass},{total},{nanos},{mean:.4}");
    }
    Ok(())
}
