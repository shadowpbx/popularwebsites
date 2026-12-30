//! Searchable front-coded blocks. The first three characters select a bucket.
//! Each block can be searched without expanding neighboring blocks.
use crate::{ascii_name, invalid, Result, MAX_COUNT, MAX_KEY};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
mod builder;
pub(crate) use builder::encode_index;
const ALPH: &[u8] = b"\0-.0123456789_abcdefghijklmnopqrstuvwxyz";
const GROUPS: usize = 64000;
// Each cached rank needs one 32-bit block and row pointer.
const POPULAR_RANKS: usize = 8192;
const fn ordinals() -> [u8; 256] {
    let mut t = [255u8; 256];
    let mut i = 1;
    while i < ALPH.len() {
        t[ALPH[i] as usize] = i as u8;
        i += 1;
    }
    t
}
const ORD: [u8; 256] = ordinals();
#[inline]
pub(crate) fn bucket(k: &[u8]) -> Option<usize> {
    let mut r = 0;
    for i in 0..3 {
        let d = if i < k.len() { ORD[k[i] as usize] } else { 0 };
        if d == 255 {
            return None;
        }
        r = r * 40 + d as usize;
    }
    Some(r)
}
fn spell(b: usize) -> [u8; 3] {
    [ALPH[b / 1600], ALPH[(b / 40) % 40], ALPH[b % 40]]
}
fn u32_at(d: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(d[i..i + 4].try_into().unwrap())
}
#[inline(always)]
fn window(data: &[u8], bit: usize) -> u64 {
    let i = bit >> 3;
    u64::from_le_bytes(data[i..i + 8].try_into().unwrap()) >> (bit & 7)
}
fn put_len(bytes: &mut Vec<u8>, mut n: usize) {
    while n >= 128 {
        bytes.push(n as u8 | 128);
        n >>= 7;
    }
    bytes.push(n as u8);
}
#[derive(Default)]
struct Writer {
    bytes: Vec<u8>,
    acc: u64,
    bits: u8,
}
impl Writer {
    fn put(&mut self, x: u32, n: u8) {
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
struct Code {
    val: u32,
    len: u8,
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
                return Err(invalid("Invalid prefix code"));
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
        return Err(invalid("Code length exceeds 24 bits"));
    }
    Ok(codes)
}

// Suffix and token symbols are dense. Shapes are sparse pairs of
// (prefix length, token count), so store gaps between their symbol IDs.
fn encode(counts: &[u32], out: &mut Vec<u8>, sparse: bool) -> Result<Vec<Code>> {
    let lens = huffman(counts);
    let codes = canonical(&lens)?;
    if sparse {
        put_len(out, lens.iter().filter(|&&l| l != 0).count());
        let mut pos = 0;
        for (i, &len) in lens.iter().enumerate() {
            if len != 0 {
                put_len(out, i - pos);
                out.push(len);
                pos = i + 1;
            }
        }
    } else {
        out.extend(lens);
    }
    Ok(codes)
}
// The header is bounded and read exactly once. After validation the hot
// lookup path uses only checked slice indexing into immutable data.
struct Cursor<'a> {
    data: &'a [u8],
    pos: usize,
}
impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let part = self
            .data
            .get(self.pos..self.pos + n)
            .ok_or_else(|| invalid("Truncated index header"))?;
        self.pos += n;
        Ok(part)
    }
    fn byte(&mut self) -> Result<usize> {
        Ok(self.take(1)?[0] as usize)
    }
    fn var(&mut self, limit: usize) -> Result<usize> {
        let mut n = 0;
        for shift in (0..28).step_by(7) {
            let b = self.byte()?;
            n |= (b & 127) << shift;
            if b < 128 {
                if n > limit {
                    return Err(invalid("Out-of-range index length"));
                }
                return Ok(n);
            }
        }
        Err(invalid("Bad variable-length integer"))
    }
}
// A short code resolves with one load, longer codes use a second table.
struct Decode<const K: usize> {
    tab: Vec<u32>,
}
impl<const K: usize> Decode<K> {
    fn read(c: &mut Cursor<'_>, count: Option<usize>) -> Result<Self> {
        let lens = match count {
            Some(n) => c.take(n)?.to_vec(),
            None => {
                let n = c.var(65536)?;
                let mut v = Vec::new();
                for _ in 0..n {
                    let pos = v.len() + c.var(65535)?;
                    if pos >= 65536 {
                        return Err(invalid("Invalid shape ID"));
                    }
                    v.resize(pos, 0);
                    v.push(c.byte()? as u8);
                }
                v
            }
        };
        let codes = canonical(&lens)?;
        let size = 1usize << K;
        let mut width = vec![0u8; size];
        for c in &codes {
            let p = c.val as usize & (size - 1);
            if c.len as usize > K {
                width[p] = width[p].max(c.len - K as u8);
            }
        }
        let mut total = size;
        for &w in &width {
            if w > 0 {
                total += 1 << w;
                if total > 1 << 20 {
                    return Err(invalid("Huffman table too large"));
                }
            }
        }
        let mut t = vec![0u32; total];
        let mut offset = size;
        for (i, &w) in width.iter().enumerate().filter(|&(_, w)| *w > 0) {
            t[i] = ((offset as u32) << 5) | ((w as u32) << 27);
            offset += 1 << w;
        }
        for (s, c) in codes.iter().enumerate().filter(|(_, c)| c.len != 0) {
            let p = c.val as usize & (size - 1);
            let entry = (s as u32) << 5 | c.len as u32;
            if c.len as usize <= K {
                for j in (p..size).step_by(1 << c.len) {
                    t[j] = entry;
                }
            } else {
                let base = ((t[p] >> 5) & 0x3fffff) as usize;
                for j in ((c.val as usize >> K)..(1 << width[p])).step_by(1 << (c.len as usize - K))
                {
                    t[base + j] = entry;
                }
            }
        }
        Ok(Self { tab: t })
    }
    #[inline(always)]
    fn get(&self, bits: u64) -> u32 {
        let slot = self.tab[bits as usize & ((1 << K) - 1)];
        if slot != 0 && slot & 31 == 0 {
            let base = ((slot >> 5) & 0x3fffff) as usize;
            self.tab[base + ((bits as usize >> K) & ((1 << (slot >> 27)) - 1))]
        } else {
            slot
        }
    }
}

fn word(bytes: &[u8]) -> u64 {
    let mut a = [0u8; 8];
    a[..bytes.len()].copy_from_slice(bytes);
    u64::from_le_bytes(a)
}
fn width(x: u64) -> usize {
    8 - (x.leading_zeros() / 8) as usize
}
// Five ordinal characters fit in 30 bits. Record positions are measured
// relative to an anchor every 16 blocks, using a 14-bit delta. For very
// long records, reduce the spacing of the anchors while streaming.
#[inline(always)]
fn brief(s: &[u8]) -> u32 {
    if s.len() >= 5 {
        (ORD[s[0] as usize] as u32) << 24
            | (ORD[s[1] as usize] as u32) << 18
            | (ORD[s[2] as usize] as u32) << 12
            | (ORD[s[3] as usize] as u32) << 6
            | ORD[s[4] as usize] as u32
    } else {
        let mut key = 0;
        for (i, &b) in s.iter().enumerate() {
            key |= (ORD[b as usize] as u32) << (24 - i * 6);
        }
        key
    }
}
// A lower bound on all ranks in the block fits in the two spare bits.
const FLOOR: [u32; 4] = [1, 1025, 8193, 32769];
fn rank_class(rank: u32) -> u32 {
    u32::from(rank > 1024) + u32::from(rank > 8192) + u32::from(rank > 32768)
}
#[inline(always)]
fn restore(mut key: u32, tmp: &mut [u8]) {
    const SYMBOLS: [u8; 64] = {
        let mut letters = [0; 64];
        let mut i = 0;
        while i < 40 {
            letters[i] = ALPH[i];
            i += 1;
        }
        letters
    };
    key >>= 2;
    for i in (0..5).rev() {
        tmp[i] = SYMBOLS[(key & 63) as usize];
        key >>= 6;
    }
}
// The high two bits of each delta round the longest key in a block up
// to a length bound. It is safe to skip a block only above that bound.
const DELTA_MASK: u16 = (1 << 14) - 1;
const LENGTHS: [usize; 4] = [16, 20, 24, MAX_KEY];
fn length_class(length: usize) -> u16 {
    u16::from(length > LENGTHS[0]) + u16::from(length > LENGTHS[1]) + u16::from(length > LENGTHS[2])
}

#[derive(Default)]
struct Heads {
    keys: Vec<u32>,
    base: Vec<u32>,
    delta: Vec<u16>,
    shift: u32,
}
impl Heads {
    fn new(n: usize) -> Self {
        Self {
            keys: vec![0; n],
            base: vec![0; n.div_ceil(16)],
            delta: vec![0; n],
            shift: 4,
        }
    }
    fn bytes(&self) -> usize {
        (self.keys.capacity() + self.base.capacity()) * 4 + self.delta.capacity() * 2
    }
    #[inline(always)]
    fn position(&self, i: usize) -> usize {
        self.base[i >> self.shift] as usize + (self.delta[i] & DELTA_MASK) as usize
    }
    #[inline(always)]
    fn max_len(&self, i: usize) -> usize {
        LENGTHS[(self.delta[i] >> 14) as usize]
    }
    fn add(&mut self, i: usize, key: u32, pos: usize, budget: usize) -> Result<()> {
        self.keys[i] = key;
        loop {
            let page = i >> self.shift;
            if (page << self.shift) == i {
                self.base[page] = pos as u32;
            }
            let delta = pos - self.base[page] as usize;
            if delta <= DELTA_MASK as usize {
                self.delta[i] = delta as u16;
                return Ok(());
            }
            // Rebase backwards so the source anchors remain valid until used.
            let new = self.shift - 1;
            let n = self.keys.len().div_ceil(1 << new);
            if self.bytes() - self.base.capacity() * 4 + n * 4 > budget {
                return Err(invalid("Index exceeds the search memory budget"));
            }
            self.base.reserve_exact(n - self.base.len());
            self.base.resize(n, 0);
            for j in (0..i.div_ceil(1 << new)).rev() {
                let first = j << new;
                let start = self.position(first);
                let end = i.min(first + (1 << new));
                let sub = self.delta[first] & DELTA_MASK;
                for value in &mut self.delta[first..end] {
                    *value -= sub;
                }
                self.base[j] = start as u32;
            }
            self.shift = new;
        }
    }
}
// Each entry stores the block number relative to the start of its page,
// and how many records are present in the final block. Reduce page size
// on skewed input. A one-entry page can represent any valid bucket.
struct Buckets {
    base: Vec<u32>,
    items: Vec<u16>,
    page: u32,
    shift: u32,
}
impl Buckets {
    fn read(c: &mut Cursor<'_>, stride: usize, count: usize) -> Result<(Self, usize)> {
        let shift = usize::BITS - stride.leading_zeros();
        let start = c.pos;
        // Work directly from the compressed run lengths. Retry with smaller
        // pages if a skewed input overflows a relative block number.
        'retry: for page in (0..=7).rev() {
            c.pos = start;
            let mut base = Vec::<u32>::with_capacity((GROUPS + 1).div_ceil(1 << page));
            let mut items = Vec::<u16>::with_capacity(GROUPS + 1);
            let (mut sum, mut blocks) = (0, 0usize);
            while items.len() < GROUPS {
                let mark = c.var(2 * MAX_COUNT)?;
                let amount = (mark >> 1) + 1;
                let (run, rows) = if mark & 1 == 1 {
                    (amount, 0)
                } else {
                    (1, amount)
                };
                if items.len() + run > GROUPS {
                    return Err(invalid("Invalid empty bucket run"));
                }
                sum += rows;
                if sum > count {
                    return Err(invalid("Too many bucket entries"));
                }
                let last = if rows == 0 {
                    0
                } else {
                    (rows - 1) % stride + 1
                };
                for _ in 0..run {
                    if items.len().is_multiple_of(1 << page) {
                        base.push(blocks as u32);
                    }
                    let relative = blocks - base[items.len() >> page] as usize;
                    if relative >= (1 << (16 - shift)) {
                        continue 'retry;
                    }
                    items.push(((relative << shift) | last) as u16);
                }
                blocks += rows.div_ceil(stride);
            }
            if sum != count {
                return Err(invalid("Mismatched record count"));
            }
            // The sentinel starts a fresh page for every supported size.
            debug_assert!(GROUPS.is_multiple_of(1 << page));
            items.push(0);
            base.push(blocks as u32);
            return Ok((
                Self {
                    base,
                    items,
                    page,
                    shift,
                },
                blocks,
            ));
        }
        Err(invalid("Invalid bucket directory"))
    }
    #[inline(always)]
    fn block(&self, g: usize) -> usize {
        (self.base[g >> self.page] + (self.items[g] as u32 >> self.shift)) as usize
    }
    fn group(&self, block: usize) -> usize {
        let page = self.base.partition_point(|&v| v as usize <= block) - 1;
        let start = page << self.page;
        let end = (start + (1 << self.page)).min(self.items.len());
        let relative = block - self.base[page] as usize;
        start + self.items[start..end].partition_point(|&v| (v as usize >> self.shift) <= relative)
            - 1
    }
    fn bytes(&self) -> usize {
        self.base.capacity() * 4 + self.items.capacity() * 2
    }
}

pub struct Packed<'a> {
    data: &'a [u8],
    count: usize,
    stride: usize,
    tokens: Vec<u64>,
    shapes: Decode<11>,
    ends: Decode<11>,
    chars: Decode<13>,
    jumps: Buckets,
    heads: Heads,
    popular: Vec<u32>,
}
impl<'a> Packed<'a> {
    pub(crate) fn open(data: &'a [u8]) -> Result<Self> {
        if data.len() < 20 || data.len() > (1 << 23) || !data.starts_with(b"DIX3") {
            return Err(invalid("Expected a version 3 domain index"));
        }
        let count = u32_at(data, 4) as usize;
        let stride = data[8] as usize;
        if count == 0 || count > MAX_COUNT || stride == 0 {
            return Err(invalid("Invalid rank count or stride"));
        }
        let mut c = Cursor { data, pos: 9 };
        let n = c.var(8192)?;
        let mut suffixes = Vec::with_capacity(n);
        for _ in 0..n {
            suffixes.push(c.pos as u32);
            let len = c.byte()?;
            let s = c.take(len)?;
            if !s.is_empty() && (!ascii_name(s) || s[0] != b'.') {
                return Err(invalid("Invalid suffix"));
            }
        }
        let n = c.var(8192)?;
        let mut tokens = Vec::with_capacity(n);
        for _ in 0..n {
            let len = c.byte()?;
            let s = c.take(len)?;
            if len > 8 || !ascii_name(s) {
                return Err(invalid("Invalid token"));
            }
            tokens.push(word(s));
        }
        let shapes = Decode::read(&mut c, None)?;
        let mut ends = Decode::read(&mut c, Some(suffixes.len()))?;
        // Resolve the suffix offsets once. The bottom five bits still hold
        // the code length. Zero denotes a reference to a secondary table.
        for x in &mut ends.tab {
            if *x & 31 != 0 {
                *x = (suffixes[(*x >> 5) as usize] << 5) | (*x & 31);
            }
        }
        drop(suffixes);
        let mut chars = Decode::read(&mut c, Some(tokens.len()))?;
        // A token entry packs its ID, byte count and code length so the
        // decoder can advance without counting leading zeros on every hit.
        for x in &mut chars.tab {
            if *x & 31 != 0 {
                let id = (*x >> 5) as usize;
                *x = ((id as u32) << 9) | ((width(tokens[id]) as u32) << 5) | (*x & 31);
            }
        }
        let (buckets, blocks) = Buckets::read(&mut c, stride, count)?;
        let mut idx = Self {
            data,
            count,
            stride,
            tokens,
            shapes,
            ends,
            chars,
            jumps: buckets,
            heads: Heads::default(),
            popular: vec![0; count.min(POPULAR_RANKS)],
        };
        // Check all ranks and names once, retaining only the block directory
        // and pointers to the most popular entries.
        let n = c.byte()?;
        if !(1..=8).contains(&n) {
            return Err(invalid("Bad section count"));
        }
        let base = (c.pos + n * 6) * 8;
        let mut pieces = Vec::with_capacity(n + 1);
        for _ in 0..n {
            let group = u16::from_le_bytes(c.take(2)?.try_into().unwrap()) as usize;
            let bit = u32::from_le_bytes(c.take(4)?.try_into().unwrap()) as usize;
            if group >= GROUPS || bit > data.len() * 8 {
                return Err(invalid("Bad section offset"));
            }
            pieces.push((group, base + bit));
        }
        pieces.push((GROUPS, (data.len() - 8) * 8));
        if pieces[0] != (0, base)
            || pieces
                .windows(2)
                .any(|p| p[0].0 >= p[1].0 || p[0].1 >= p[1].1)
        {
            return Err(invalid("Sections out of order"));
        }
        if data.len() + idx.extra_bytes() + blocks * 6 + blocks.div_ceil(16) * 4 > 7_740_000 {
            return Err(invalid("Index exceeds the search memory budget"));
        }
        let mut heads = Heads::new(blocks);
        let mut seen = vec![0u64; count.div_ceil(64)];
        for part in pieces.windows(2) {
            idx.prepare(part[0], part[1], &mut heads, &mut seen)?;
        }
        idx.heads = heads;
        Ok(idx)
    }
    fn prepare(
        &mut self,
        (g0, mut bit): (usize, usize),
        (g1, end): (usize, usize),
        out: &mut Heads,
        seen: &mut [u64],
    ) -> Result<()> {
        let budget = 7_740_000 - self.extra_bytes() - self.data.len();
        let mut tmp = [0u8; 272];
        let mut previous = [0u8; 272];
        for g in g0..g1 {
            let (a, z, last) = self.bounds(g);
            if a == z {
                continue;
            }
            let spell = spell(g);
            let base = spell.iter().position(|&b| b == 0).unwrap_or(3);
            if base == 0 || spell[base..].iter().any(|&b| b != 0) {
                return Err(invalid("Invalid prefix"));
            }
            let mut prev = 0;
            for j in a..z {
                let amt = if j + 1 == z { last } else { self.stride };
                let mut best = u32::MAX;
                let mut longest = 0;
                for i in 0..amt {
                    let start = bit;
                    let max = if i == 0 { prev.min(5) } else { prev };
                    let (len, rank) = self
                        .read_record::<true>(&mut bit, &mut tmp, max)
                        .ok_or_else(|| invalid("Invalid compressed domain"))?;
                    if len + base > MAX_KEY || (base < 3 && len != 0) || bit > end {
                        return Err(invalid("Record length out of range"));
                    }
                    if i == 0 {
                        out.add(j, brief(&tmp[..len]) << 2, start, budget)?;
                    }
                    if (j > a || i > 0) && tmp[..len] <= previous[..prev] {
                        return Err(invalid("Domains are out of order"));
                    }
                    best = best.min(rank);
                    longest = longest.max(base + len);
                    prev = len;
                    let number = rank as usize - 1;
                    let mark = 1u64 << (number & 63);
                    if seen[number / 64] & mark != 0 {
                        return Err(invalid("Duplicate rank in index"));
                    }
                    seen[number / 64] |= mark;
                    if let Some(slot) = self.popular.get_mut(number) {
                        *slot = ((j << 8) | i) as u32;
                    }
                    previous[..len].copy_from_slice(&tmp[..len]);
                }
                out.keys[j] |= rank_class(best);
                out.delta[j] |= length_class(longest) << 14;
            }
        }
        if (if g1 == GROUPS {
            bit.div_ceil(8) * 8
        } else {
            bit
        }) != end
        {
            return Err(invalid("Bad section length"));
        }
        Ok(())
    }
    pub fn len(&self) -> usize {
        self.count
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn extra_bytes(&self) -> usize {
        self.jumps.bytes()
            + self.heads.bytes()
            + self.popular.capacity() * 4
            + self.tokens.capacity() * 8
            + (self.shapes.tab.capacity() + self.ends.tab.capacity() + self.chars.tab.capacity())
                * 4
    }
    #[inline(always)]
    fn decode(&self, bit: &mut usize, buf: &mut [u8]) -> (usize, u32) {
        self.read_record::<false>(bit, buf, 0)
            .expect("validated index entry")
    }
    #[inline(always)]
    fn read_record<const CHECK: bool>(
        &self,
        bit: &mut usize,
        buf: &mut [u8],
        max: usize,
    ) -> Option<(usize, u32)> {
        if CHECK && *bit / 8 + 8 > self.data.len() {
            return None;
        }
        let d = self.data;
        let v = window(d, *bit);
        let shape = self.shapes.get(v);
        let ext = self.ends.get(v >> (shape & 31));
        if CHECK && (shape & 31 == 0 || ext & 31 == 0 || (shape >> 13) as usize > max) {
            return None;
        }
        let head = ((shape & 31) + (ext & 31)) as usize;
        let mut pos = *bit;
        let mut taken = head;
        let mut bits = v;
        let mut p = (shape >> 13) as usize;
        for _ in 0..((shape >> 5) & 255) {
            if taken > 33 {
                pos += taken;
                if CHECK && pos / 8 + 8 > d.len() {
                    return None;
                }
                bits = window(d, pos);
                taken = 0;
            }
            let symbol = self.chars.get(bits >> taken);
            taken += (symbol & 31) as usize;
            if CHECK && (symbol & 31 == 0 || p > MAX_KEY) {
                return None;
            }
            let chunk = self.tokens[(symbol >> 9) as usize];
            buf[p..p + 8].copy_from_slice(&chunk.to_le_bytes());
            p += ((symbol >> 5) & 15) as usize;
        }
        let j = (ext >> 5) as usize;
        let n = d[j] as usize;
        if CHECK && (p + n > MAX_KEY || p > MAX_KEY || (pos + taken) / 8 + 8 > d.len()) {
            return None;
        }
        if n <= 8 {
            buf[p..p + 8].copy_from_slice(&d[j + 1..j + 9]);
        } else {
            buf[p..p + n].copy_from_slice(&d[j + 1..j + 1 + n]);
        }
        let rank = window(d, pos + taken) as u32 & 0xfffff;
        *bit = pos + taken + 20;
        if CHECK && (rank == 0 || rank as usize > self.count) {
            return None;
        }
        Some((p + n, rank))
    }
    #[inline(always)]
    fn bounds(&self, group: usize) -> (usize, usize, usize) {
        (
            self.jumps.block(group),
            self.jumps.block(group + 1),
            self.jumps.items[group] as usize & ((1 << self.jumps.shift) - 1),
        )
    }
    #[inline]
    fn locate(&self, mut left: usize, mut right: usize, s: &[u8]) -> usize {
        if right <= left + 1 || s.is_empty() {
            return left;
        }
        let key = brief(s) << 2;
        let start = left;
        while left < right {
            let mid = (left + right) / 2;
            let h = self.heads.keys[mid] & !3;
            let after = if h != key {
                h < key
            } else if s.len() < 5 {
                true
            } else {
                let mut b = self.heads.position(mid);
                let mut tmp = [0u8; 272];
                restore(h, &mut tmp);
                let (len, _) = self.decode(&mut b, &mut tmp);
                &tmp[..len] <= s
            };
            if after {
                left = mid + 1;
            } else {
                right = mid;
            }
        }
        left.saturating_sub(1).max(start)
    }
    pub fn exact(&self, key: &[u8]) -> Option<u32> {
        let g = bucket(key)?;
        let s = key.get(3..).unwrap_or_default();
        let (a, z, last) = self.bounds(g);
        if a == z {
            return None;
        }
        let target = (brief(s) << 2) | 3;
        let mut i = a + self.heads.keys[a..z]
            .partition_point(|&v| v <= target)
            .checked_sub(1)?;
        let mut tmp = [0u8; 272];
        loop {
            let start = self.heads.keys[i];
            // Tied abbreviated keys may require checking an earlier block.
            if start | 3 != target && key.len() > self.heads.max_len(i) {
                return None;
            }
            let mut pos = self.heads.position(i);
            restore(start, &mut tmp);
            let (l, r) = self.decode(&mut pos, &mut tmp);
            if s == &tmp[..l] {
                return Some(r);
            }
            if start | 3 == target && s.len() >= 5 && s < &tmp[..l] {
                if i == a {
                    return None;
                }
                i = self.locate(a, i, s);
                continue;
            }
            let n = if i + 1 == z { last } else { self.stride };
            for _ in 1..n {
                let (len, r) = self.decode(&mut pos, &mut tmp);
                if s == &tmp[..len] {
                    return Some(r);
                }
            }
            return None;
        }
    }
    fn visit(&self, lo: usize, hi: usize, needle: &[u8], mut emit: impl FnMut(&[u8], u32) -> bool) {
        self.visit_ranked(
            lo,
            hi,
            needle,
            0,
            |k, r| if emit(k, r) { u32::MAX } else { 0 },
        )
    }
    // The callback returns an exclusive upper bound on ranks of interest.
    // Zero finishes the scan. A constant u32::MAX enables unfiltered walks.
    fn visit_ranked(
        &self,
        lo: usize,
        hi: usize,
        needle: &[u8],
        min_len: usize,
        mut emit: impl FnMut(&[u8], u32) -> u32,
    ) {
        let mut ceiling = u32::MAX;
        let mut buf = [0u8; 272];
        for g in lo..hi {
            let (a, z, last) = self.bounds(g);
            if a == z {
                continue;
            }
            let digits = spell(g);
            let n = digits.iter().position(|&v| v == 0).unwrap_or(3);
            buf[..n].copy_from_slice(&digits[..n]);
            let start = if g == lo && needle.len() > 3 {
                self.locate(a, z, &needle[3..])
            } else {
                a
            };
            for i in start..z {
                let start = self.heads.keys[i];
                if FLOOR[(start & 3) as usize] >= ceiling
                    || (min_len > LENGTHS[0] && min_len > self.heads.max_len(i))
                {
                    continue;
                }
                let mut p = self.heads.position(i);
                restore(start, &mut buf[n..]);
                let amt = if i + 1 == z { last } else { self.stride };
                for _ in 0..amt {
                    let (len, r) = self.decode(&mut p, &mut buf[n..]);
                    ceiling = emit(&buf[..n + len], r);
                    if ceiling == 0 {
                        return;
                    }
                }
            }
        }
    }
    /// Visit every matching domain in alphabetical order, skipping blocks
    /// whose keys are all shorter than the requested fragment.
    pub fn containing(&self, q: &[u8], mut emit: impl FnMut(&[u8], u32) -> bool) {
        self.visit_ranked(0, GROUPS, &[], q.len(), |key, r| {
            if crate::contains_fragment(key, q) && !emit(key, r) {
                0
            } else {
                u32::MAX
            }
        })
    }
    pub fn walk(&self, emit: impl FnMut(&[u8], u32) -> bool) {
        self.scan(0, emit)
    }
    fn scan(&self, start: usize, emit: impl FnMut(&[u8], u32) -> bool) {
        self.visit(start, GROUPS, b"", emit)
    }
    pub fn prefix(&self, p: &[u8], mut limit: usize, mut emit: impl FnMut(&[u8], u32)) {
        if limit == 0 {
            return;
        }
        let Some(lo) = bucket(p) else {
            return;
        };
        let count = match p.len() {
            0 => 64000,
            1 => 1600,
            2 => 40,
            _ => 1,
        };
        self.visit(lo, lo + count, p, |key, rank| {
            if p.len() > 3 {
                if key < p {
                    return true;
                }
                if !key.starts_with(p) {
                    return false;
                }
            }
            emit(key, rank);
            limit -= 1;
            limit > 0
        })
    }

    /// Up to three typed characters select entire buckets. Their lengths
    /// are already in the index, so counting needs no name decompression.
    pub fn short_prefix_count(&self, prefix: &[u8]) -> Option<usize> {
        let span = match prefix.len() {
            0 => return Some(self.count),
            1 => 1600,
            2 => 40,
            3 => 1,
            _ => return None,
        };
        let first = bucket(prefix)?;
        let mut count = 0;
        for g in first..first + span {
            let (start, end, last) = self.bounds(g);
            if start < end {
                count += (end - start - 1) * self.stride + last;
            }
        }
        Some(count)
    }

    /// Shortlist for a human typing a bare hostname. Keep the rank attached
    /// to each entry. The ordinary results table remains in Tranco order.
    pub fn suggest(&self, input: &str, limit: usize) -> Vec<(u32, Vec<u8>)> {
        let input = input.trim();
        if limit == 0 || input.len() > MAX_KEY || !input.is_ascii() {
            return Vec::new();
        }
        let lower;
        let key = if input.as_bytes().iter().any(u8::is_ascii_uppercase) {
            lower = input.to_ascii_lowercase();
            lower.as_bytes()
        } else {
            input.as_bytes()
        };
        if !ascii_name(key) {
            return Vec::new();
        }
        // Consider the same top three even when the caller wants one item.
        let candidates = limit.max(3);
        let mut hits = self.best(key, false, candidates);
        let exact = hits.iter().position(|(_, name)| name == key);
        // An exact match can rank below every visible suggestion. Only look
        // it up separately when the prefix search could have truncated it.
        let outside = if exact.is_none() && hits.len() == candidates {
            self.exact(key)
        } else {
            None
        };
        if let Some(i) = exact {
            hits[..=i].rotate_right(1);
        } else if let Some(rank) = outside {
            hits.insert(0, (rank, key.to_vec()));
        } else if key.len() >= 2 && !key.contains(&b'.') {
            // Prefer a complete label only among close candidates. A rare
            // "goo.*" should never displace google.com on a short prefix.
            if let Some(i) = hits
                .iter()
                .take(3)
                .position(|(_, name)| name.get(key.len()) == Some(&b'.'))
            {
                hits[..=i].rotate_right(1);
            }
        }
        hits.truncate(limit);
        hits
    }

    // When only the best matches are requested, a whole block can be
    // ignored if even its smallest rank cannot improve the current heap.
    pub fn best(&self, q: &[u8], contains: bool, limit: usize) -> Vec<(u32, Vec<u8>)> {
        if limit == 0 {
            return Vec::new();
        }
        let mut best = BinaryHeap::<(u32, Vec<u8>)>::new();
        let matches = |key: &[u8]| {
            if contains {
                crate::contains_fragment(key, q)
            } else {
                key.starts_with(q)
            }
        };
        let prefix = if contains { &[][..] } else { q };
        let Some(lo) = bucket(prefix) else {
            return Vec::new();
        };
        let span = match prefix.len() {
            0 => GROUPS,
            1 => 1600,
            2 => 40,
            _ => 1,
        };
        let mut cached = 0;
        if !contains && !q.is_empty() && q.len() <= 3 {
            // The block number alone proves membership for a short prefix.
            // Follow only the matching pointers, in increasing rank order.
            // For small buckets it's cheaper to visit the names directly.
            let blocks = self.jumps.block(lo)..self.jumps.block(lo + span);
            if blocks.len() >= limit.saturating_mul(8) {
                let mut tmp = [0; 272];
                for &ptr in &self.popular {
                    if blocks.contains(&((ptr >> 8) as usize)) {
                        let (k, r) = self.unpack(ptr, &mut tmp);
                        best.push((r, k.to_vec()));
                        if best.len() == limit {
                            return best.into_sorted_vec();
                        }
                    }
                }
                cached = self.popular.len() as u32;
            }
        }
        if contains {
            let mut tmp = [0; 272];
            for &ptr in &self.popular {
                let (k, r) = self.unpack(ptr, &mut tmp);
                if matches(k) {
                    best.push((r, k.to_vec()));
                    if best.len() == limit {
                        return best.into_sorted_vec();
                    }
                }
            }
            cached = self.popular.len() as u32;
        }
        let mut ceiling = u32::MAX;
        self.visit_ranked(lo, lo + span, prefix, q.len(), |key, r| {
            if !contains && prefix.len() > 3 && key >= prefix && !key.starts_with(prefix) {
                return 0;
            }
            if r > cached && r < ceiling && matches(key) {
                if best.len() < limit {
                    best.push((r, key.to_vec()));
                } else {
                    *best.peek_mut().unwrap() = (r, key.to_vec());
                }
                if best.len() == limit {
                    ceiling = best.peek().unwrap().0;
                }
            }
            ceiling
        });
        best.into_sorted_vec()
    }

    fn unpack<'b>(&self, pointer: u32, tmp: &'b mut [u8; 272]) -> (&'b [u8], u32) {
        let block = (pointer >> 8) as usize;
        let g = self.jumps.group(block);
        let digits = spell(g);
        let base = digits.iter().position(|&v| v == 0).unwrap_or(3);
        tmp[..base].copy_from_slice(&digits[..base]);
        let head = self.heads.keys[block];
        let mut pos = self.heads.position(block);
        restore(head, &mut tmp[base..]);
        for _ in 0..(pointer & 255) {
            self.decode(&mut pos, &mut tmp[base..]);
        }
        let (len, rank) = self.decode(&mut pos, &mut tmp[base..]);

        (&tmp[..base + len], rank)
    }

    /// The most popular entries have direct pointers. Other ranks use a
    /// bounded-memory scan, keeping the full reverse index off the heap.
    pub fn at_rank(&self, rank: u32) -> Option<Vec<u8>> {
        let n = rank.checked_sub(1)? as usize;
        if n >= self.count {
            return None;
        }
        if let Some(&pointer) = self.popular.get(n) {
            let mut tmp = [0u8; 272];
            return Some(self.unpack(pointer, &mut tmp).0.to_vec());
        }
        let mut found = None;
        self.walk(|key, r| {
            if rank == r {
                found = Some(key.to_vec());
                false
            } else {
                true
            }
        });
        found
    }

    /// Visit rank order with a bounded directory of 32768 pointers (128 KiB).
    /// No second copy of the names or full reverse index is held in memory.
    pub fn ranked(&self, mut emit: impl FnMut(&[u8], u32) -> Result<()>) -> Result<()> {
        const BATCH: usize = 32768;
        let mut slots = vec![0u32; BATCH.min(self.count)];
        let mut tmp = [0u8; 272];
        for start in (0..self.count).step_by(BATCH) {
            let n = BATCH.min(self.count - start);
            for g in 0..GROUPS {
                let (a, z, last) = self.bounds(g);
                for j in a..z {
                    let head = self.heads.keys[j];
                    let mut pos = self.heads.position(j);
                    restore(head, &mut tmp);
                    let amount = if j + 1 == z { last } else { self.stride };
                    for i in 0..amount {
                        let (_, rank) = self.decode(&mut pos, &mut tmp);
                        let relative = (rank as usize - 1).wrapping_sub(start);
                        if relative < n {
                            slots[relative] = ((j << 8) | i) as u32;
                        }
                    }
                }
            }
            for (i, &pointer) in slots[..n].iter().enumerate() {
                let (key, rank) = self.unpack(pointer, &mut tmp);
                if rank as usize != start + i + 1 {
                    return Err(invalid("Rank ordering failed"));
                }
                emit(key, rank)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_anchors_preserve_previous_offsets() {
        let mut heads = Heads::new(210);
        let positions: Vec<_> = (0..210)
            .map(|i| {
                if i < 135 {
                    100 + i * 500
                } else if i < 181 {
                    67600 + (i - 135) * 5500
                } else {
                    320600 + (i - 181) * 69000
                }
            })
            .collect();
        for (i, &pos) in positions.iter().enumerate() {
            heads.add(i, i as u32, pos, 100_000).unwrap();
            heads.delta[i] |= ((i & 3) as u16) << 14;
            for (j, &expected) in positions[..=i].iter().enumerate() {
                assert_eq!(heads.position(j), expected);
                assert_eq!(heads.keys[j], j as u32);
                assert_eq!(heads.max_len(j), LENGTHS[j & 3]);
            }
        }
        assert_eq!(heads.shift, 0);
        let mut small = Heads::new(100);
        small.add(0, 1, 0, small.bytes()).unwrap();
        assert!(small.add(1, 2, 65536, small.bytes()).is_err());
    }

    #[test]
    fn directory_retries_for_skewed_groups() {
        for stride in [1, 7, 9, 255] {
            for g in [100, 101] {
                let mut data = Vec::new();
                // One huge bucket directly between two small ones, surrounded by
                // long empty runs. Exercise both directions at the edges.
                for encoded in [2 * g - 1, 0, 2 * (900_000 - 1), 4, 2 * (GROUPS - g - 3) - 1] {
                    put_len(&mut data, encoded);
                }
                let mut c = Cursor {
                    data: &data,
                    pos: 0,
                };
                let (j, blocks) = Buckets::read(&mut c, stride, 900_004).unwrap();
                let n = 900_000usize.div_ceil(stride);
                assert_eq!(j.page, if g == 100 { 1 } else { 0 });
                assert_eq!(j.group(0), g);
                assert_eq!(j.group(1), g + 1);
                assert_eq!(j.group(n), g + 1);
                assert_eq!(j.group(n + 1), g + 2);
                assert_eq!(j.group(blocks - 1), g + 2);
                assert_eq!(j.block(g + 1), 1);
                assert_eq!(j.block(g + 2), 1 + n);
                assert_eq!(j.block(GROUPS), blocks);
                assert_eq!(c.pos, data.len());
            }
        }
    }

    #[test]
    fn packed_keys_sort_even_with_rank_flags() {
        let mut previous = None;
        for g in 0..GROUPS {
            let mut name = [b'a'; 5];
            name[..3].copy_from_slice(&spell(g));
            let len = name.iter().position(|&v| v == 0).unwrap_or(5);
            if len < 3 && name[len..3].iter().any(|&x| x != 0) {
                continue;
            }
            let value = brief(&name[..len]) << 2;
            if let Some(prev) = previous {
                assert!(prev < value);
            }
            previous = Some(value | 3);
            let mut tmp = [0; 5];
            restore(value | 3, &mut tmp);
            assert_eq!(tmp[..len], name[..len]);
            assert!(tmp[len..].iter().all(|&x| x == 0));
        }
        for n in 0..=MAX_KEY {
            assert!(LENGTHS[length_class(n) as usize] >= n);
        }
        for rank in 1..=MAX_COUNT as u32 {
            let c = rank_class(rank) as usize;
            assert!(FLOOR[c] <= rank);
            assert!(c == 3 || FLOOR[c + 1] > rank);
        }
    }
}
