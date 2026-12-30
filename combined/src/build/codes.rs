//! Deterministic canonical prefix codes. Lengths appear in symbol order.
//! Sparse tables store gaps between nonzero entries.
use crate::format::bad;
use std::{cmp::Reverse, collections::BinaryHeap, io::Result};

fn put_len(bytes: &mut Vec<u8>, mut n: usize) {
    while n >= 128 {
        bytes.push(n as u8 | 128);
        n >>= 7;
    }
    bytes.push(n as u8);
}
#[derive(Default)]
pub(super) struct Writer {
    bytes: Vec<u8>,
    acc: u64,
    bits: u8,
}
impl Writer {
    pub(super) fn put(&mut self, x: u32, n: u8) {
        debug_assert!(n <= 24 && (x >> n) == 0);
        self.acc |= (x as u64) << self.bits;
        self.bits += n;
        while self.bits >= 8 {
            self.bytes.push(self.acc as u8);
            self.acc >>= 8;
            self.bits -= 8;
        }
    }
}
fn huffman(counts: &[u32]) -> Vec<u8> {
    let n = counts.len();
    let mut heap = BinaryHeap::new();
    let mut parent = vec![0usize; n * 2];
    for (i, &c) in counts.iter().enumerate() {
        if c != 0 {
            heap.push(Reverse((c, i)));
        }
    }
    let mut next = n;
    while heap.len() > 1 {
        let Reverse((a, x)) = heap.pop().unwrap();
        let Reverse((b, y)) = heap.pop().unwrap();
        parent[x] = next;
        parent[y] = next;
        heap.push(Reverse((a + b, next)));
        next += 1;
    }
    (0..n)
        .map(|i| {
            if counts[i] == 0 {
                return 0;
            }
            let mut j = i;
            let mut depth = 0;
            while parent[j] != 0 {
                depth += 1;
                j = parent[j];
            }
            depth.max(1)
        })
        .collect()
}
#[derive(Clone, Copy, Default)]
pub(super) struct Code {
    val: u32,
    pub len: u8,
}
fn canonical(lens: &[u8]) -> Result<Vec<Code>> {
    let mut codes = vec![Code::default(); lens.len()];
    let mut code = 0;
    for len in 1..=24 {
        for (i, &l) in lens.iter().enumerate() {
            if l != len {
                continue;
            }
            if code >= 1u32 << len {
                return Err(bad("Invalid prefix code"));
            }
            codes[i] = Code {
                val: code.reverse_bits() >> (32 - len),
                len,
            };
            code += 1;
        }
        code <<= 1;
    }
    if lens.iter().any(|&l| l > 24) {
        return Err(bad("Code length exceeds 24 bits"));
    }
    Ok(codes)
}

impl Writer {
    pub fn send(&mut self, code: Code) {
        assert_ne!(code.len, 0);
        self.put(code.val, code.len);
    }
    pub fn finish(mut self) -> Vec<u8> {
        if self.bits != 0 {
            self.bytes.push(self.acc as u8);
        }
        self.bytes.extend([0; 8]);
        self.bytes
    }
}

pub fn book(counts: &[u32], output: &mut Vec<u8>, sparse: bool, cap: u8) -> Result<Vec<Code>> {
    if counts.iter().filter(|&&n| n != 0).count() > 1usize << cap {
        return Err(bad("Too many symbols for this codebook"));
    }
    let mut lengths = huffman(counts);
    // A shallow second lookup is cheaper than a large table for rare codes.
    // Raise only the smallest nonzero weights until the depth fits.
    let mut floor = 2;
    while lengths.iter().any(|&len| len > cap) {
        let padded: Vec<_> = counts
            .iter()
            .map(|&n| if n == 0 { 0 } else { n.max(floor) })
            .collect();
        lengths = huffman(&padded);
        floor = floor
            .checked_mul(2)
            .ok_or_else(|| bad("Code weights overflowed"))?;
    }
    if sparse {
        put_len(output, lengths.iter().filter(|&&x| x != 0).count());
        let mut next = 0;
        for (i, &len) in lengths.iter().enumerate() {
            if len > 0 {
                put_len(output, i - next);
                output.push(len);
                next = i + 1;
            }
        }
    } else {
        output.extend_from_slice(&lengths);
    }
    canonical(&lengths)
}
