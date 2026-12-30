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
const POPULAR_RANKS: usize = 4096;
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
        let mut t = vec![0u32; size];
        let mut width = vec![0usize; size];
        for c in &codes {
            let p = c.val as usize & (size - 1);
            if c.len as usize > K {
                width[p] = width[p].max(c.len as usize - K);
            }
        }
        for (i, &w) in width.iter().enumerate().filter(|&(_, w)| *w > 0) {
            let offset = t.len();
            if offset + (1usize << w) > 1 << 20 {
                return Err(invalid("Huffman table too large"));
            }
            t[i] = ((offset as u32) << 5) | ((w as u32) << 27);
            t.resize(offset + (1 << w), 0);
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
const BITOFF: u64 = (1u64 << 26) - 1;
#[inline(always)]
fn brief(s: &[u8]) -> u64 {
    let short = if s.len() < 5 {
        word(s).swap_bytes()
    } else {
        (u32::from_be_bytes(s[..4].try_into().unwrap()) as u64) << 32 | ((s[4] as u64) << 24)
    };
    ((short >> 32) << 33) | (((short >> 24) & 127) << 26)
}
#[inline(always)]
fn restore(v: u64, tmp: &mut [u8]) {
    let x = ((v >> 33) << 32) | (((v >> 26) & 127) << 24);
    tmp[..8].copy_from_slice(&x.to_be_bytes());
}

pub struct Packed<'a> {
    data: &'a [u8],
    count: usize,
    stride: usize,
    suffixes: Vec<u32>,
    tokens: Vec<u64>,
    shapes: Decode<10>,
    ends: Decode<10>,
    chars: Decode<11>,
    jumps: Vec<u32>,
    heads: Vec<u64>,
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
        let ends = Decode::read(&mut c, Some(suffixes.len()))?;
        let chars = Decode::read(&mut c, Some(tokens.len()))?;
        let mut jumps = Vec::with_capacity(GROUPS + 1);
        let (mut sum, mut blocks) = (0, 0);
        while jumps.len() < GROUPS {
            let mark = c.var(2 * MAX_COUNT)?;
            if mark & 1 == 1 {
                let end = jumps.len() + (mark >> 1) + 1;
                if end > GROUPS {
                    return Err(invalid("Invalid empty bucket run"));
                }
                jumps.resize(end, (blocks << 8) as u32);
                continue;
            }
            let amt = (mark >> 1) + 1;
            sum += amt;
            if sum > count {
                return Err(invalid("Too many bucket entries"));
            }
            jumps.push(((blocks << 8) | ((amt - 1) % stride + 1)) as u32);
            blocks += amt.div_ceil(stride);
        }
        if sum != count {
            return Err(invalid("Mismatched record count"));
        }
        jumps.push((blocks << 8) as u32);
        let mut idx = Self {
            data,
            count,
            stride,
            suffixes,
            tokens,
            shapes,
            ends,
            chars,
            jumps,
            heads: vec![],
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
        if data.len() + idx.extra_bytes() + blocks * 8 > 7_740_000 {
            return Err(invalid("Index exceeds the search memory budget"));
        }
        let mut heads = vec![0; blocks];
        let mut seen = vec![0u64; count.div_ceil(64)];
        for part in pieces.windows(2) {
            let lo = (idx.jumps[part[0].0] >> 8) as usize;
            let hi = (idx.jumps[part[1].0] >> 8) as usize;
            idx.prepare(part[0], part[1], &mut heads[lo..hi], &mut seen)?;
        }
        idx.heads = heads;
        Ok(idx)
    }
    fn prepare(
        &mut self,
        (g0, mut bit): (usize, usize),
        (g1, end): (usize, usize),
        out: &mut [u64],
        seen: &mut [u64],
    ) -> Result<()> {
        let first = (self.jumps[g0] >> 8) as usize;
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
                        out[j - first] = brief(&tmp[..len]) | start as u64;
                    }
                    if (j > a || i > 0) && tmp[..len] <= previous[..prev] {
                        return Err(invalid("Domains are out of order"));
                    }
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
        self.jumps.capacity() * 4
            + self.heads.capacity() * 8
            + self.popular.capacity() * 4
            + self.suffixes.capacity() * 4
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
        if CHECK
            && (shape & 31 == 0
                || ext & 31 == 0
                || (ext >> 5) as usize >= self.suffixes.len()
                || (shape >> 13) as usize > max)
        {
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
            if CHECK
                && (symbol & 31 == 0 || (symbol >> 5) as usize >= self.tokens.len() || p > MAX_KEY)
            {
                return None;
            }
            let chunk = self.tokens[(symbol >> 5) as usize];
            buf[p..p + 8].copy_from_slice(&chunk.to_le_bytes());
            p += width(chunk);
        }
        let j = self.suffixes[(ext >> 5) as usize] as usize;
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
        let a = self.jumps[group];
        let z = self.jumps[group + 1] >> 8;
        ((a >> 8) as usize, z as usize, (a & 255) as usize)
    }
    #[inline]
    fn locate(&self, mut left: usize, mut right: usize, s: &[u8]) -> usize {
        if right <= left + 1 || s.is_empty() {
            return left;
        }
        let key = brief(s);
        let start = left;
        while left < right {
            let mid = (left + right) / 2;
            let h = self.heads[mid] & !BITOFF;
            let after = if h != key {
                h < key
            } else if s.len() < 5 {
                true
            } else {
                let mut b = (self.heads[mid] & BITOFF) as usize;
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
        let target = brief(s) | BITOFF;
        let mut i = a + self.heads[a..z]
            .partition_point(|&v| v <= target)
            .checked_sub(1)?;
        let mut tmp = [0u8; 272];
        loop {
            let start = self.heads[i];
            let mut pos = (start & BITOFF) as usize;
            restore(start, &mut tmp);
            let (l, r) = self.decode(&mut pos, &mut tmp);
            if s == &tmp[..l] {
                return Some(r);
            }
            if start | BITOFF == target && s.len() >= 5 && s < &tmp[..l] {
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
                let start = self.heads[i];
                let mut p = (start & BITOFF) as usize;
                restore(start, &mut buf[n..]);
                let amt = if i + 1 == z { last } else { self.stride };
                for _ in 0..amt {
                    let (len, r) = self.decode(&mut p, &mut buf[n..]);
                    if !emit(&buf[..n + len], r) {
                        return;
                    }
                }
            }
        }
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

    fn unpack<'b>(&self, pointer: u32, tmp: &'b mut [u8; 272]) -> (&'b [u8], u32) {
        let block = (pointer >> 8) as usize;
        let g = self.jumps.partition_point(|&v| (v >> 8) as usize <= block) - 1;
        let digits = spell(g);
        let base = digits.iter().position(|&v| v == 0).unwrap_or(3);
        tmp[..base].copy_from_slice(&digits[..base]);
        let head = self.heads[block];
        let mut pos = (head & BITOFF) as usize;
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
                    let head = self.heads[j];
                    let mut pos = (head & BITOFF) as usize;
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
