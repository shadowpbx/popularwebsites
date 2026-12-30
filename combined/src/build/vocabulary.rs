//! Build-time only. Count substrings of changed text by sorting one
//! eight-byte key per input character. Prune by savings over a re-parse.
use super::Row;
use crate::format::{width, LETTERS, MAX_NAME, ORD};

struct Node {
    next: [u32; LETTERS],
    id: Option<u16>,
}
pub struct Vocabulary {
    pub text: Vec<u64>,
    nodes: Vec<Node>,
}
impl Vocabulary {
    fn from(words: &[Candidate]) -> Self {
        let blank = || Node {
            next: [0; LETTERS],
            id: None,
        };
        let mut nodes = vec![blank()];
        let mut text = Vec::with_capacity(words.len());
        for (id, w) in words.iter().enumerate() {
            let mut node = 0;
            text.push(w.word);
            for b in w.word.to_le_bytes().into_iter().take(width(w.word)) {
                let letter = ORD[b as usize] as usize;
                if nodes[node].next[letter] == 0 {
                    nodes[node].next[letter] = nodes.len() as u32;
                    nodes.push(blank());
                }
                node = nodes[node].next[letter] as usize;
            }
            nodes[node].id = Some(id as u16);
        }
        Self { text, nodes }
    }
    #[inline]
    pub fn matches(&self, bytes: &[u8], mut visit: impl FnMut(usize, usize)) {
        let mut node = 0;
        for (i, &b) in bytes.iter().take(8).enumerate() {
            node = self.nodes[node].next[ORD[b as usize] as usize] as usize;
            if node == 0 {
                break;
            }
            if let Some(id) = self.nodes[node].id {
                visit(id as usize, i + 1);
            }
        }
    }
    // Dynamic programming for the cheapest parse at a given price per fragment.
    pub fn split(&self, bytes: &[u8], price: &[u32], out: &mut Vec<usize>) -> u32 {
        let mut cost = [0; MAX_NAME + 1];
        let mut choice = [0u16; MAX_NAME];
        for i in (0..bytes.len()).rev() {
            let mut best = u32::MAX;
            self.matches(&bytes[i..], |id, len| {
                let bits = price[id] + cost[i + len];
                if bits < best {
                    best = bits;
                    choice[i] = id as u16;
                }
            });
            assert_ne!(best, u32::MAX);
            cost[i] = best;
        }
        out.clear();
        let mut i = 0;
        while i < bytes.len() {
            let id = choice[i] as usize;
            out.push(id);
            i += width(self.text[id]);
        }
        cost[0]
    }
}

struct Candidate {
    word: u64,
    count: u32,
    benefit: u64,
}
fn candidates(rows: &[Row<'_>]) -> Vec<Candidate> {
    let mut keys = Vec::with_capacity(rows.iter().map(|r| r.body.len()).sum());
    for row in rows {
        let mut x = 0u64;
        for &b in row.body.iter().rev() {
            x = (x >> 8) | (b as u64) << 56;
            keys.push(x);
        }
    }
    keys.sort_unstable();
    let mut words = Vec::new();
    for len in 1..=8 {
        let shift = 64 - len * 8;
        let mut i = 0;
        while i < keys.len() {
            let k = keys[i] >> shift;
            let mut end = i + 1;
            while end < keys.len() && keys[end] >> shift == k {
                end += 1;
            }
            let n = end - i;
            if k as u8 != 0 && (len == 1 || n >= 9) {
                let word = (k << shift).swap_bytes();
                let benefit = if len == 1 {
                    u64::MAX
                } else {
                    n as u64 * (len - 1)
                };
                words.push(Candidate {
                    word,
                    count: n as u32,
                    benefit,
                });
            }
            i = end;
        }
    }
    words
}

fn prices(words: &[Candidate], first: bool) -> Vec<u32> {
    let total = words.iter().map(|c| c.count as f64).sum::<f64>();
    words
        .iter()
        .map(|c| {
            let bits = ((total + 1.) / (c.count as f64 + 0.25)).log2();
            let len = width(c.word);
            let bits = if first && len > 1 {
                bits.min(4.25 * len as f64)
            } else {
                bits
            };
            (bits * 256.).round() as u32
        })
        .collect()
}
pub fn train(rows: &[Row<'_>], limit: usize) -> (Vocabulary, Vec<u32>) {
    let mut words = candidates(rows);
    let mut parts = Vec::new();
    let stages = [32768, 16384, 8192, limit, limit, limit];
    for (step, n) in stages.into_iter().enumerate() {
        words.sort_unstable_by_key(|w| (std::cmp::Reverse(w.benefit), w.word));
        words.truncate(n);
        let vocab = Vocabulary::from(&words);
        let mut price = prices(&words, step == 0);
        if step + 1 == stages.len() {
            return (vocab, price);
        }
        for w in &mut words {
            w.count = 0;
        }
        for r in rows {
            vocab.split(r.body, &price, &mut parts);
            for &id in &parts {
                words[id].count += 1;
            }
        }
        for (id, w) in words.iter_mut().enumerate() {
            let len = width(w.word);
            if len == 1 {
                continue;
            }
            let old = std::mem::replace(&mut price[id], 1 << 26);
            let retry = vocab.split(&w.word.to_le_bytes()[..len], &price, &mut parts);
            price[id] = old;
            let saved = (retry + 224 * (parts.len() as u32 - 1)).saturating_sub(old);
            w.benefit = u64::from(w.count) * u64::from(saved.max(1));
        }
        words.retain(|w| w.count != 0 || width(w.word) == 1);
    }
    unreachable!()
}
