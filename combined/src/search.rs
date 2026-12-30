//! Prefix selection, best-first pages and the keyboard autocomplete path.
use crate::{
    format::{valid_name, LETTERS, MAX_NAME, ORD},
    index::{tag, Index},
    order::Priority,
    Signals,
};
use std::{cmp::Ordering, collections::BinaryHeap};

const CACHE: usize = 2048;
const QUICK: usize = 5;
const NONE: u16 = u16::MAX;
const HEADER: usize = 9;
fn shared(a: &[u8], b: &[u8]) -> u8 {
    a.iter().zip(b).take_while(|(x, y)| x == y).count() as u8
}
const ROW_BITS: usize = 21;
const ROW_MASK: u64 = (1 << ROW_BITS) - 1;
fn order(score: u32, ordinal: usize) -> u64 {
    ((score as u64) << ROW_BITS) | (ordinal + 1) as u64
}
fn unpack(row: u64) -> usize {
    (row & ROW_MASK) as usize - 1
}

// Keep a bounded set of candidates by their best possible score. The cache
// can answer a prefix only if no unseen item can tie the last visible score.
pub(crate) struct Top(BinaryHeap<u64>);
impl Top {
    pub fn new(count: usize) -> Self {
        Self(BinaryHeap::with_capacity(CACHE.min(count)))
    }
    pub fn add(&mut self, id: usize, cost: u32) {
        let key = order(cost, id);
        if self.0.len() < CACHE {
            self.0.push(key);
        } else if self.0.peek().is_some_and(|&n| key < n) {
            *self.0.peek_mut().unwrap() = key;
        }
    }
    pub fn finish(self, db: &Index<'_>) -> Hot {
        let mut selected = self.0.into_vec();
        let cutoff = if selected.len() == db.len() {
            u32::MAX
        } else {
            (selected[0] >> ROW_BITS) as u32
        };
        selected.sort_unstable_by_key(|&r| unpack(r));
        let mut hot = Hot {
            cutoff,
            offset: Vec::with_capacity(selected.len()),
            raw: Vec::with_capacity((selected.len() * 23).min(65535)),
            first: vec![[NONE; QUICK]; LETTERS],
        };
        let mut costs = [[u64::MAX; QUICK]; LETTERS];
        let mut i = 0;
        let mut previous = [0; MAX_NAME];
        while i < selected.len() {
            let start = unpack(selected[i]) / db.stride;
            let mut c = db.cursor(start);
            let first = start * db.stride;
            let end = first + db.block_len(start);
            let mut last_hot = None;
            for row in first..end {
                let s = c.advance(db);
                let target = selected.get(i).map(|&r| unpack(r)).unwrap_or(usize::MAX);
                // Record the lengths of prefixes shared with the two nearest
                // uncached neighbors. At a block boundary, 255 means unknown.
                // This lets a long prefix prove completeness without a seek.
                let next_hot = row == target;
                let adjacent = last_hot.is_some();
                if let Some(pos) = last_hot.take() {
                    hot.raw[pos + 8] = if next_hot {
                        0
                    } else {
                        shared(&hot.raw[pos + HEADER..], c.name())
                    };
                }
                if !next_hot {
                    if target >= end {
                        break;
                    }
                    if row + 1 == target {
                        previous[..c.name().len()].copy_from_slice(c.name());
                        if c.name().len() < MAX_NAME {
                            previous[c.name().len()] = 0;
                        }
                    }
                    continue;
                }
                let text = c.name();
                if hot.raw.len() + HEADER + text.len() > hot.raw.capacity() {
                    // Very long hostnames can always use the ordinary scan.
                    return Hot::default();
                }
                let left = if row == first {
                    u8::MAX
                } else if adjacent {
                    0
                } else {
                    shared(&previous, text)
                };
                last_hot = Some(hot.raw.len());
                hot.offset.push(hot.raw.len() as u16);
                // One letter can match hundreds of cached names. Keep five
                // offsets per character, ordered by cost then by hostname.
                let letter = ORD[text[0] as usize] as usize;
                let cost = u64::from(Priority::new(text, s).cost(1));
                let place = costs[letter].partition_point(|&v| v <= cost);
                if place < QUICK {
                    costs[letter][place..].rotate_right(1);
                    costs[letter][place] = cost;
                    hot.first[letter][place..].rotate_right(1);
                    hot.first[letter][place] = hot.raw.len() as u16;
                }
                hot.raw.extend_from_slice(&(row as u32).to_le_bytes()[..3]);
                let source = if s.tranco == 0 {
                    1 << 23 | s.parent as u32
                } else {
                    s.tranco
                };
                let signals = source | ((s.band as u32) << 20);
                hot.raw.extend_from_slice(&signals.to_le_bytes()[..3]);
                hot.raw
                    .extend_from_slice(&[text.len() as u8, left, u8::MAX]);
                hot.raw.extend_from_slice(text);
                i += 1;
            }
        }
        hot
    }
}

#[derive(Default)]
pub(crate) struct Hot {
    raw: Vec<u8>,
    offset: Vec<u16>,
    cutoff: u32,
    first: Vec<[u16; QUICK]>,
}
impl Hot {
    pub fn bytes(&self) -> usize {
        self.raw.capacity() + (self.offset.capacity() + self.first.capacity() * QUICK) * 2
    }
    fn entry(&self, pos: u16) -> (&[u8], Signals, usize) {
        let r = &self.raw[pos as usize..];
        let row = u32::from_le_bytes([r[0], r[1], r[2], 0]) as usize;
        let m = u32::from_le_bytes([r[3], r[4], r[5], 0]);
        let (tranco, parent) = if m >> 23 == 0 {
            (m & 0xfffff, 0)
        } else {
            (0, m as u8)
        };
        (
            &r[HEADER..HEADER + r[6] as usize],
            Signals {
                tranco,
                band: ((m >> 20) & 7) as u8,
                parent,
            },
            row,
        )
    }
    pub fn rank(&self, rank: u32) -> Option<Vec<u8>> {
        self.offset.iter().find_map(|&pos| {
            let (k, s, _) = self.entry(pos);
            (s.tranco == rank).then(|| k.to_vec())
        })
    }
    fn lookup(&self, db: &Index<'_>, best: &mut Best, completing: bool) -> bool {
        if self.cutoff == 0 {
            return false;
        }
        let q = best.q;
        if q.len() == 1 && best.limit <= QUICK && best.after == 0 {
            for &pos in &self.first[ORD[q[0] as usize] as usize] {
                if pos == NONE {
                    break;
                }
                let (name, s, id) = self.entry(pos);
                best.add(name, s, id);
                if best.heap.len() == best.limit {
                    break;
                }
            }
            return self.offset.len() == db.len()
                || best.worst() < self.cutoff
                || (completing && best.threshold() < self.cutoff);
        }
        let lo = self.offset.partition_point(|&p| self.entry(p).0 < q);
        let mut complete = !q.is_empty();
        let mut possible_exact = true;
        for &pos in &self.offset[lo..] {
            let (name, s, id) = self.entry(pos);
            if !name.starts_with(q) {
                break;
            }
            let left = self.raw[pos as usize + 7] as usize;
            let right = self.raw[pos as usize + 8] as usize;
            if best.heap.is_empty() {
                possible_exact = name != q && left >= q.len();
            }
            complete &= left.max(right) < q.len();
            best.add(name, s, id);
        }
        (complete && !best.heap.is_empty())
            || self.offset.len() == db.len()
            || ((best.worst() < self.cutoff || (completing && best.threshold() < self.cutoff))
                && (!possible_exact
                    || !q.contains(&b'.')
                    || q.ends_with(b".")
                    || db.exact(q).is_none()))
    }
}

#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Sort {
    Relevance,
    Alphabetical,
    Tranco,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Hit {
    pub name: String,
    pub signals: Signals,
}
impl Hit {
    pub(crate) fn new(name: &[u8], signals: Signals) -> Self {
        Self {
            name: String::from_utf8(name.to_vec()).expect("ASCII hostname"),
            signals,
        }
    }
}
#[derive(Default, Debug)]
pub struct Page {
    pub total: usize,
    pub rows: Vec<Hit>,
    /// Pass this to a subsequent page of the same query.
    pub next: u64,
}
struct Ranked(u64, Hit);
impl PartialEq for Ranked {
    fn eq(&self, r: &Self) -> bool {
        self.0 == r.0
    }
}
impl Eq for Ranked {}
impl Ord for Ranked {
    fn cmp(&self, r: &Self) -> Ordering {
        self.0.cmp(&r.0)
    }
}
impl PartialOrd for Ranked {
    fn partial_cmp(&self, r: &Self) -> Option<Ordering> {
        Some(self.cmp(r))
    }
}

struct Best<'a> {
    q: &'a [u8],
    sort: Sort,
    after: u64,
    limit: usize,
    heap: BinaryHeap<Ranked>,
}
impl<'a> Best<'a> {
    fn new(q: &'a [u8], sort: Sort, after: u64, limit: usize) -> Self {
        Self {
            q,
            sort,
            after,
            limit,
            heap: BinaryHeap::with_capacity(limit),
        }
    }
    fn worst(&self) -> u32 {
        if self.heap.len() < self.limit {
            u32::MAX
        } else {
            (self.heap.peek().unwrap().0 >> ROW_BITS) as u32
        }
    }
    fn threshold(&self) -> u32 {
        let first = self
            .heap
            .iter()
            .map(|entry| (entry.0 >> ROW_BITS) as u32)
            .min()
            .unwrap_or(u32::MAX);
        // A longer or dotted prefix conveys more intent. Permit more
        // regional spellings as the query gets more specific.
        let floor = if self.q.contains(&b'.') || self.q.len() >= 5 {
            8192
        } else {
            match self.q.len() {
                1 => 512,
                2 | 3 => 1024,
                _ => 4096,
            }
        };
        let ceiling = first.saturating_mul(4).max(floor);
        // On vague prefixes avoid padding a strong result with entries
        // from the default missing-origin tier. A specific query or a
        // prefix with only weaker matches still finds those names.
        if self.q.len() <= 3 && first < 150_000 {
            ceiling.min(149_999)
        } else {
            ceiling
        }
    }
    fn suggestions(mut self) -> Page {
        let max = self.threshold();
        self.heap.retain(|h| (h.0 >> ROW_BITS) as u32 <= max);
        self.finish(0)
    }
    fn add(&mut self, k: &[u8], s: Signals, id: usize) {
        let score = match self.sort {
            Sort::Relevance if self.q == k => 0,
            Sort::Relevance => Priority::new(k, s).cost(if k.starts_with(self.q) {
                self.q.len()
            } else {
                0
            }),
            Sort::Tranco if s.tranco == 0 => u32::MAX,
            Sort::Tranco => s.tranco,
            Sort::Alphabetical => 0,
        };
        let n = order(score, id);
        if n <= self.after {
            return;
        }
        if self.heap.len() < self.limit {
            self.heap.push(Ranked(n, Hit::new(k, s)));
        } else if self.heap.peek().is_some_and(|r| n < r.0) {
            *self.heap.peek_mut().unwrap() = Ranked(n, Hit::new(k, s));
        }
    }
    fn finish(self, total: usize) -> Page {
        let sorted = self.heap.into_sorted_vec();
        let next = sorted.last().map_or(0, |r| r.0);
        Page {
            total,
            rows: sorted.into_iter().map(|r| r.1).collect(),
            next,
        }
    }
}
fn bounds(q: &[u8]) -> (u32, u32) {
    let lo = tag(q);
    let size = match q.len() {
        0 => 4096000000,
        1 => 102400000,
        2 => 2560000,
        3 => 64000,
        4 => 1600,
        5 => 40,
        _ => 1,
    };
    (lo, lo + size - 1)
}
impl Index<'_> {
    // Find the insertion position of the prefix or the point just after it.
    fn boundary(&self, q: &[u8], end: bool) -> usize {
        let (lo, hi) = bounds(q);
        let before = |name: &[u8]| name < q || (end && name.starts_with(q));
        let bound = if end { hi } else { lo };
        let mut i = self.blocks.partition_point(|b| b.tag < bound);
        if q.len() > 6 {
            let mut z = i + self.blocks[i..].partition_point(|b| b.tag == bound);
            while i < z {
                let mid = (i + z) / 2;
                let mut c = self.cursor(mid);
                c.advance(self);
                if before(c.name()) {
                    i = mid + 1;
                } else {
                    z = mid;
                }
            }
        } else if end {
            i += self.blocks[i..].partition_point(|b| b.tag == bound);
        }
        if i == 0 {
            return 0;
        }
        let mut cursor = self.cursor(i - 1);
        let first = (i - 1) * self.stride;
        for k in 0..self.block_len(i - 1) {
            cursor.advance(self);
            if !before(cursor.name()) {
                return first + k;
            }
        }
        (i * self.stride).min(self.len())
    }
    fn span(&self, q: &[u8]) -> std::ops::Range<usize> {
        if q.is_empty() {
            0..self.len()
        } else {
            self.boundary(q, false)..self.boundary(q, true)
        }
    }
    fn shortlist(
        &self,
        q: &[u8],
        limit: usize,
        sort: Sort,
        after: u64,
        span: Option<std::ops::Range<usize>>,
    ) -> Page {
        let total = span.as_ref().map_or(0, |r| r.len());
        let mut best = Best::new(q, sort, after, limit);
        let (lo, hi) = bounds(q);
        let begin = self
            .blocks
            .partition_point(|b| b.tag < lo)
            .saturating_sub(1);
        let stop = self.blocks.partition_point(|b| b.tag <= hi);
        if begin >= stop {
            return Page {
                total,
                ..Page::default()
            };
        }
        let completing = span.is_none();
        if sort == Sort::Relevance
            && (completing || stop - begin > 1)
            && self.hot.lookup(self, &mut best, completing)
        {
            return if completing {
                best.suggestions()
            } else {
                best.finish(total)
            };
        }
        best.heap.clear();
        let mut start = begin;
        if let Some(range) = span {
            if range.is_empty() {
                return Page::default();
            }
            start = range.start / self.stride;
            if sort == Sort::Alphabetical {
                start = start.max((after as usize & ROW_MASK as usize) / self.stride);
            }
        } else if q.len() > 6 && stop - begin > 2 {
            start = self.locate(q);
        }
        'blocks: for i in start..stop {
            if sort == Sort::Relevance {
                let floor = self.blocks[i].floor();
                if floor > best.worst()
                    || (completing && !best.heap.is_empty() && floor > best.threshold())
                {
                    continue;
                }
            }
            let mut cursor = self.cursor(i);
            for offset in 0..self.block_len(i) {
                let s = cursor.advance(self);
                let key = cursor.name();
                if key.starts_with(q) {
                    best.add(key, s, i * self.stride + offset);
                    if sort == Sort::Alphabetical && best.heap.len() == limit {
                        break 'blocks;
                    }
                } else if key > q {
                    break 'blocks;
                }
            }
        }
        if completing {
            best.suggestions()
        } else {
            best.finish(total)
        }
    }
    /// Return an exact hostname first, then the best prefix matches.
    /// Call once per edit. An empty, invalid or non-hostname query yields no rows.
    pub fn suggest(&self, text: &str, limit: usize) -> Vec<Hit> {
        let text = text.trim();
        if !(1..=100).contains(&limit) || text.len() > MAX_NAME {
            return vec![];
        }
        let mut tmp = [0; MAX_NAME];
        let q = &mut tmp[..text.len()];
        q.copy_from_slice(text.as_bytes());
        q.make_ascii_lowercase();
        if !valid_name(q) {
            return vec![];
        }
        if limit == 1 && q.contains(&b'.') {
            if let Some(s) = self.exact(q) {
                return vec![Hit::new(q, s)];
            }
        }
        self.shortlist(q, limit, Sort::Relevance, 0, None).rows
    }
    pub fn prefix(&self, q: &[u8], limit: usize, sort: Sort, after: u64) -> Page {
        if !(1..=100).contains(&limit) || !q.is_empty() && !valid_name(q) {
            return Page::default();
        }
        let span = self.span(q);
        self.shortlist(q, limit, sort, after, Some(span))
    }
    pub fn contains(&self, q: &[u8], limit: usize, sort: Sort, after: u64) -> Page {
        if q.is_empty() {
            return self.prefix(q, limit, sort, after);
        }
        if !(1..=100).contains(&limit) || !valid_name(q) {
            return Page::default();
        }
        let mut best = Best::new(q, sort, after, limit);
        let mut total = 0;
        let mut id = 0;
        self.visit(|name, s| {
            if name.windows(q.len()).any(|part| part == q) {
                best.add(name, s, id);
                total += 1;
            }
            id += 1;
            true
        });
        best.finish(total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::load;

    #[test]
    fn every_cached_prefix_matches_the_uncached_search() {
        let raw = load("domains.idx").unwrap();
        let mut db = Index::open(&raw).unwrap();
        assert_eq!(db.hot.offset.len(), CACHE);
        let mut keys = std::collections::BTreeSet::new();
        for &pos in &db.hot.offset {
            let (name, _, _) = db.hot.entry(pos);
            for end in 1..=name.len() {
                keys.insert(std::str::from_utf8(&name[..end]).unwrap().to_owned());
            }
        }
        for key in keys {
            let a = db.suggest(&key, 5);
            let b = db.prefix(key.as_bytes(), 10, Sort::Relevance, 0);
            let cached = std::mem::take(&mut db.hot);
            assert_eq!(a, db.suggest(&key, 5), "autocomplete {key}");
            let full = db.prefix(key.as_bytes(), 10, Sort::Relevance, 0);
            assert_eq!(b.rows, full.rows, "page {key}");
            assert_eq!(b.next, full.next, "cursor {key}");
            db.hot = cached;
        }
    }

    #[test]
    fn accelerated_shortlists_match_a_full_walk() {
        let raw = load("domains.idx").unwrap();
        let db = Index::open(&raw).unwrap();
        let mut inputs = vec![
            "a",
            "am",
            "ama",
            "amazon",
            "amazonaws.",
            "go",
            "goo",
            "google.com",
            "google.com.",
            "gmail.co",
            "wha",
            "fb",
            "docs",
            "wiki",
            "www.",
            "ez",
            "net",
            "news.",
            "xn--",
            "zzz",
            "0",
            "-",
            "pre",
            "login.microsoft",
            "abc.de",
            "zzz.invalid",
        ];
        inputs.extend(
            "0123456789abcdefghijklmnopqrstuvwxyz"
                .as_bytes()
                .as_chunks::<1>()
                .0
                .iter()
                .map(|s| std::str::from_utf8(s).unwrap()),
        );
        let mut expected: Vec<_> = inputs
            .iter()
            .map(|q| Best::new(q.as_bytes(), Sort::Relevance, 0, 100))
            .collect();
        let mut seen = 0;
        db.visit(|key, s| {
            for best in &mut expected {
                if key.starts_with(best.q) {
                    best.add(key, s, seen);
                }
            }
            seen += 1;
            true
        });
        for (q, best) in inputs.iter().zip(expected) {
            let cutoff = best.threshold();
            let sorted = best.heap.into_sorted_vec();
            let all = sorted.iter().map(|e| e.1.clone()).collect::<Vec<_>>();
            let strong = sorted
                .iter()
                .filter(|e| (e.0 >> ROW_BITS) as u32 <= cutoff)
                .map(|e| e.1.clone())
                .collect::<Vec<_>>();
            for n in [1, 2, 5, 10, 100] {
                assert_eq!(
                    db.suggest(q, n),
                    strong[..n.min(strong.len())],
                    "suggest {q} limit {n}"
                );
                assert_eq!(
                    db.prefix(q.as_bytes(), n, Sort::Relevance, 0).rows,
                    all[..n.min(all.len())],
                    "prefix {q} limit {n}"
                );
            }
        }
    }
}
