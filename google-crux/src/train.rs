//! Offline encoder. Learn frequent fragments on the changed parts of names.
//! The finished index contains no ranks or repeated protocol strings.
use crate::codec::*;
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap},
    io::{self, BufRead},
};

pub struct Entry {
    pub name: String,
    pub addr: Address,
    shared: usize,
}

pub fn load(input: impl BufRead) -> io::Result<(usize, Vec<Entry>)> {
    let mut lines = input.lines();
    if lines.next().transpose()?.as_deref() != Some("origin,rank") {
        return Err(invalid("Expected the origin,rank CrUX CSV header"));
    }
    let mut rows = Vec::new();
    for line in lines {
        let line = line?;
        let (url, bucket) = line
            .split_once(',')
            .ok_or_else(|| invalid("Missing origin or group"))?;
        if !matches!(bucket.parse::<usize>(), Ok(1..=1_000_000)) || rows.len() >= 1_000_000 {
            return Err(invalid("Use a top-million CrUX snapshot"));
        }
        let (host, http) = if let Some(h) = url.strip_prefix("https://") {
            (h, false)
        } else if let Some(h) = url.strip_prefix("http://") {
            (h, true)
        } else {
            return Err(invalid("Unsupported origin scheme"));
        };
        let (host, port) = match host.split_once(':') {
            Some((h, p)) => (
                h,
                p.parse::<u16>()
                    .ok()
                    .filter(|&v| v > 0)
                    .ok_or_else(|| invalid("Invalid port"))?,
            ),
            None => (host, 0),
        };
        if !valid_host(host.as_bytes()) {
            return Err(invalid(&format!("Bad host {host}")));
        }
        let name = simple_name(host);
        let addr = Address {
            www: host != name,
            http,
            port,
        };
        rows.push(Entry {
            name: name.to_string(),
            addr,
            shared: 0,
        });
    }
    if rows.is_empty() {
        return Err(invalid("Empty dataset"));
    }
    let origins = rows.len();
    // Prefer an observed HTTPS origin, then a standard port and the bare host.
    // Both the choice of URL and the sort order are independent of CSV order.
    rows.sort_unstable_by(|a, b| {
        let key = |p: Address| (p.http, p.port != 0, p.www, p.port);
        a.name
            .cmp(&b.name)
            .then_with(|| key(a.addr).cmp(&key(b.addr)))
    });
    rows.dedup_by(|a, b| a.name == b.name);
    for i in 1..rows.len() {
        if i % BLOCK != 0 {
            rows[i].shared = rows[i - 1]
                .name
                .bytes()
                .zip(rows[i].name.bytes())
                .take_while(|(a, b)| a == b)
                .count();
        }
    }
    Ok((origins, rows))
}

impl Entry {
    fn tail(&self) -> &[u8] {
        &self.name.as_bytes()[self.shared..]
    }
    fn shape(&self, tokens: usize) -> u32 {
        (self.shared as u32) << 11
            | (tokens as u32) << 3
            | u32::from(self.addr.port != 0) << 2
            | u32::from(self.addr.http) << 1
            | u32::from(self.addr.www)
    }
}

fn width(x: u64) -> usize {
    8 - x.leading_zeros() as usize / 8
}

fn fragments(text: &[u8]) -> impl Iterator<Item = u64> + '_ {
    let mut x = 0;
    text.iter().take(8).enumerate().map(move |(i, &ch)| {
        x |= u64::from(ch) << (8 * i);
        x
    })
}

struct Lexicon {
    // A fragment is an ASCII byte string of 1..=8 bytes packed little-endian.
    ids: HashMap<u64, (usize, u32)>,
}
impl Lexicon {
    fn new(words: &[(u64, u32)], first: bool) -> Self {
        let total = words.iter().map(|w| w.1 as f64).sum::<f64>();
        let ids = words
            .iter()
            .enumerate()
            .map(|(i, &(x, n))| {
                let mut price = (total / (n as f64 + 0.1)).log2();
                if first && width(x) > 1 {
                    price = price.min(4.3 * width(x) as f64);
                }
                (x, (i, (price * 256.0).round() as u32))
            })
            .collect();
        Self { ids }
    }

    /// Dynamic programming avoids greedy splits that leave expensive tails.
    fn segment(&self, text: &[u8], parts: &mut Vec<usize>) {
        let mut cost = [0u32; MAX_NAME + 1];
        let mut best = [(0u16, 0u8); MAX_NAME];
        for i in (0..text.len()).rev() {
            cost[i] = u32::MAX;
            for (j, x) in fragments(&text[i..]).enumerate() {
                if let Some(&(id, price)) = self.ids.get(&x) {
                    let candidate = price + cost[i + j + 1];
                    if candidate < cost[i] {
                        cost[i] = candidate;
                        best[i] = (id as u16, (j + 1) as u8);
                    }
                }
            }
        }
        parts.clear();
        let mut i = 0;
        while i < text.len() {
            let (id, len) = best[i];
            assert!(len > 0, "missing single character");
            parts.push(id as usize);
            i += len as usize;
        }
    }
}

fn train(rows: &[Entry]) -> Vec<(u64, u32)> {
    let mut freq = HashMap::<u64, u32>::with_capacity(220_000);
    for row in rows {
        if freq.len() > 210_000 {
            let mut cutoff = 2;
            while freq.len() > 170_000 {
                freq.retain(|&x, n| width(x) == 1 || *n >= cutoff);
                cutoff *= 2;
            }
        }
        let part = row.tail();
        for i in 0..part.len() {
            for x in fragments(&part[i..]) {
                *freq.entry(x).or_default() += 1;
            }
        }
    }
    let mut words: Vec<_> = freq
        .into_iter()
        .filter(|&(x, n)| width(x) == 1 || n >= 12)
        .collect();
    let order = |&(x, n): &(u64, u32)| {
        let score = if width(x) == 1 {
            u64::MAX
        } else {
            u64::from(n) * (width(x) - 1) as u64
        };
        (Reverse(score), x)
    };
    words.sort_unstable_by_key(order);
    words.truncate(MAX_TOKENS * 5);
    let mut parts = Vec::new();
    for (step, limit) in [MAX_TOKENS * 2, MAX_TOKENS, MAX_TOKENS]
        .into_iter()
        .enumerate()
    {
        let lex = Lexicon::new(&words, step == 0);
        for (_, n) in &mut words {
            *n = 0;
        }
        for row in rows {
            lex.segment(row.tail(), &mut parts);
            for &i in &parts {
                words[i].1 += 1;
            }
        }
        words.retain(|&(x, n)| width(x) == 1 || n > 0);
        words.sort_unstable_by_key(order);
        words.truncate(limit);
    }
    words
}

#[derive(Default, Clone, Copy)]
struct Code {
    bits: u32,
    width: u8,
}

/// Raise the minimum leaf weight until the longest code fits a direct table.
fn codebook(freq: &[u32], dst: &mut Vec<u8>) -> io::Result<Vec<Code>> {
    let symbols: Vec<_> = freq
        .iter()
        .copied()
        .enumerate()
        .filter(|&(_, n)| n != 0)
        .collect();
    let n = symbols.len();
    if n == 0 || n > 1 << MAX_BITS {
        return Err(invalid("Invalid alphabet size"));
    }
    let mut floor = 1;
    let order = loop {
        let mut heap = BinaryHeap::new();
        let mut parents = vec![0; 2 * n];
        for (i, &(_, weight)) in symbols.iter().enumerate() {
            heap.push(Reverse((weight.max(floor), i)));
        }
        for id in n..2 * n - 1 {
            let Reverse((a, x)) = heap.pop().unwrap();
            let Reverse((b, y)) = heap.pop().unwrap();
            parents[x] = id;
            parents[y] = id;
            heap.push(Reverse((a + b, id)));
        }
        let mut order = Vec::with_capacity(n);
        for (mut i, &(symbol, _)) in symbols.iter().enumerate() {
            let mut depth = 0;
            while parents[i] != 0 {
                i = parents[i];
                depth += 1;
            }
            order.push((depth.max(1), symbol));
        }
        if order.iter().all(|&(len, _)| len <= MAX_BITS) {
            order.sort_unstable();
            break order;
        }
        floor *= 2;
    };
    let mut codes = vec![Code::default(); freq.len()];
    let (mut x, mut prev) = (0u32, 0);
    dst.extend((n as u32).to_le_bytes());
    for (depth, symbol) in order {
        x <<= depth - prev;
        codes[symbol] = Code {
            bits: x.reverse_bits() >> (32 - depth),
            width: depth as u8,
        };
        dst.push(depth as u8);
        dst.extend((symbol as u32).to_le_bytes());
        prev = depth;
        x += 1;
    }
    Ok(codes)
}

#[derive(Default)]
struct Writer {
    buf: Vec<u8>,
    acc: u32,
    used: u8,
}
impl Writer {
    fn write(&mut self, code: Code) {
        self.acc |= code.bits << self.used;
        self.used += code.width;
        while self.used >= 8 {
            self.buf.push(self.acc as u8);
            self.acc >>= 8;
            self.used -= 8;
        }
    }
}

pub fn pack(origins: usize, rows: &[Entry]) -> io::Result<Vec<u8>> {
    let words = train(rows);
    let lex = Lexicon::new(&words, false);
    let mut out = Writer::default();
    out.buf.extend(MAGIC);
    for n in [origins, rows.len(), words.len()] {
        out.buf.extend((n as u32).to_le_bytes());
    }
    for &(x, _) in &words {
        out.buf.push(width(x) as u8);
        out.buf.extend(&x.to_le_bytes()[..width(x)]);
    }
    let mut shapes = vec![0u32; 1 << 19];
    let mut counts = vec![0u32; words.len()];
    let mut parts = Vec::new();
    for row in rows {
        lex.segment(row.tail(), &mut parts);
        shapes[row.shape(parts.len()) as usize] += 1;
        for &id in &parts {
            counts[id] += 1;
        }
    }
    let shapes = codebook(&shapes, &mut out.buf)?;
    let tokens = codebook(&counts, &mut out.buf)?;
    for row in rows {
        lex.segment(row.tail(), &mut parts);
        out.write(shapes[row.shape(parts.len()) as usize]);
        if row.addr.port != 0 {
            out.write(Code {
                bits: row.addr.port.into(),
                width: 16,
            });
        }
        for &id in &parts {
            out.write(tokens[id]);
        }
    }
    if out.used > 0 {
        out.buf.push(out.acc as u8);
    }
    out.buf.extend([0; 4]);
    out.buf.extend(checksum(&out.buf).to_le_bytes());
    Ok(out.buf)
}
