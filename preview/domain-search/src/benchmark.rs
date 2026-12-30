use domain_search::{Packed, Result};
use std::{
    hint::black_box,
    io::{self, Write},
    time::Instant,
};

struct Key {
    bytes: Vec<u8>,
    rank: u32,
}

#[derive(Default)]
struct Measurement {
    nanos: u128,
    count: usize,
}
impl Measurement {
    fn add(&mut self, keys: &[Key], query: impl Fn(&[u8]) -> u64, expected: u64) -> Result<()> {
        let start = Instant::now();
        let actual = keys
            .iter()
            .map(|key| query(black_box(&key.bytes)))
            .sum::<u64>();
        self.nanos += start.elapsed().as_nanos();
        self.count += keys.len();
        if black_box(actual) != expected {
            return Err(io::Error::other("Incorrect benchmark result"));
        }
        Ok(())
    }

    fn print(&self, label: &str, out: &mut impl Write) -> Result<()> {
        if self.count > 0 {
            writeln!(
                out,
                "{label:<20}{:>6.0} ns/query   {} queries",
                self.nanos as f64 / self.count as f64,
                self.count
            )?;
        }
        Ok(())
    }
}

fn shuffle(keys: &mut [Key], seed: &mut u64) {
    // Repeatable order for timing. Each domain is sampled at most once.
    for i in (1..keys.len()).rev() {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        keys.swap(i, *seed as usize % (i + 1));
    }
}

pub(crate) fn run(index: &Packed<'_>, out: &mut impl Write) -> Result<()> {
    const BATCH: usize = 4096;
    let mut seed = 0xada21bb9875u64;
    let mut hits = Measurement::default();
    let mut misses = Measurement::default();
    let mut prefixes = Measurement::default();
    let exact = |k: &[u8]| index.exact(k).unwrap_or(0) as u64;
    let prefix = |k: &[u8]| {
        let mut total = 0u64;
        index.prefix(&k[..3.min(k.len())], 10, |_, r| total += r as u64);
        total
    };
    let groups = index.len().div_ceil(BATCH);
    let target = index.len().min(200_000);
    let mut keys = Vec::with_capacity(index.len().min(BATCH));
    for group in 0..groups {
        // Interleave different ranks in each sample. Selection, input
        // preparation and correctness checks are outside the timed sections.
        keys.clear();
        index.walk(|name, r| {
            if (r as usize - 1) % groups == group {
                let mut bytes = Vec::with_capacity(name.len() + 8);
                bytes.extend_from_slice(name);
                keys.push(Key { bytes, rank: r });
            }
            true
        });
        shuffle(&mut keys, &mut seed);
        keys.truncate(target - hits.count);
        let expected = keys.iter().map(|k| k.rank as u64).sum();
        hits.add(&keys, exact, expected)?;
        if prefixes.count < 20_000 {
            let sample = &keys[..keys.len().min(20_000 - prefixes.count)];
            let expected = sample.iter().map(|k| prefix(&k.bytes)).sum();
            prefixes.add(sample, prefix, expected)?;
        }
        if misses.count < 100_000 {
            keys.truncate(100_000 - misses.count);
            for k in &mut keys {
                k.bytes.extend_from_slice(b".invalid");
            }
            keys.retain(|k| index.exact(&k.bytes).is_none());
            misses.add(&keys, exact, 0)?;
        }
        if hits.count >= target {
            break;
        }
    }
    hits.print("Exact hits", out)?;
    misses.print("Exact misses", out)?;
    prefixes.print("Prefix (10 max)", out)?;
    writeln!(out,"Average warm search time, excluding startup and I/O. Prefixes use up to three characters and return alphabetical matches.")
}
