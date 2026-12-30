//! Construct the two-level decoding tables in one exact-size allocation.
//! The first pass validates the canonical codes and sizes every subtable.
use crate::format::*;
use std::io;

#[derive(Clone, Copy)]
pub struct Header<'a> {
    pub data: &'a [u8],
    pub pos: usize,
}
impl<'a> Header<'a> {
    pub fn take(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let part = self
            .data
            .get(self.pos..self.pos + n)
            .ok_or_else(|| bad("Truncated dictionary"))?;
        self.pos += n;
        Ok(part)
    }
    pub fn number(&mut self) -> io::Result<usize> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()) as usize)
    }
    fn var(&mut self) -> io::Result<usize> {
        let mut value = 0;
        for n in 0..3 {
            let b = self.take(1)?[0] as usize;
            value |= (b & 127) << (n * 7);
            if b < 128 {
                return Ok(value);
            }
        }
        Err(bad("Invalid dictionary integer"))
    }
    fn symbols(
        &mut self,
        book: usize,
        size: usize,
        mut add: impl FnMut(usize, u8),
    ) -> io::Result<()> {
        if sparse(book) {
            let count = self.var()?;
            if count > size {
                return Err(bad("Too many symbols"));
            }
            let mut next = 0;
            for _ in 0..count {
                let id = next + self.var()?;
                let len = self.take(1)?[0];
                if id >= size || len == 0 || len > depth(book) {
                    return Err(bad("Invalid sparse symbol"));
                }
                add(id, len);
                next = id + 1;
            }
        } else {
            for (id, &len) in self.take(size)?.iter().enumerate() {
                if len > depth(book) {
                    return Err(bad("Invalid code length"));
                }
                if len > 0 {
                    add(id, len);
                }
            }
        }
        Ok(())
    }
}

#[inline(always)]
const fn root(id: usize) -> usize {
    match id {
        INFO..SHAPE => 9,
        SHAPE..END => 8,
        END..INNER => 10,
        INNER..GAP => 11,
        GAP..LEAD => 5,
        _ => 6,
    }
}

pub struct Tables {
    base: [u32; BOOKS],
    entries: Vec<u32>,
    pub words: Vec<u64>,
}
impl Tables {
    pub fn read(h: &mut Header<'_>) -> io::Result<Self> {
        let count = h.number()?;
        if !(1..=MAX_ENDS).contains(&count) {
            return Err(bad("Invalid ending count"));
        }
        let mut ends = Vec::with_capacity(count);
        for i in 0..count {
            ends.push(h.pos as u32);
            let n = h.take(1)?[0] as usize;
            let text = h.take(n)?;
            if (i == 0 && n != 0) || (i > 0 && (!valid_name(text) || text[0] != b'.')) {
                return Err(bad("Invalid suffix"));
            }
        }
        let n = h.number()?;
        if n > MAX_TOKENS {
            return Err(bad("Too many fragments"));
        }
        let mut words = Vec::with_capacity(n);
        for _ in 0..n {
            let len = h.take(1)?[0] as usize;
            let text = h.take(len)?;
            if len > 8 || !valid_name(text) {
                return Err(bad("Invalid fragment"));
            }
            words.push(word(text));
        }
        let mut tables = Self {
            base: [0; BOOKS],
            entries: Vec::new(),
            words,
        };
        let start = *h;
        let mut total = 0;
        // The same parser sizes the tables and fills them. Reuse the space
        // allocated for the sparse lists without expanding the symbol range.
        for write in [false, true] {
            if write {
                tables.entries = vec![0; total];
                total = 0;
                *h = start;
            }
            for b in 0..BOOKS {
                let size = size_of_book(b, count, n);
                let k = root(b);
                let base = total;
                let before = *h;
                let mut counts = [0u32; 17];
                h.symbols(b, size, |_, len| counts[len as usize] += 1)?;
                let mut code = 0u32;
                let mut first = [0u32; 17];
                let mut widths = [0u8; 2048];
                for len in 1..=depth(b) as usize {
                    code <<= 1;
                    first[len] = code;
                    let stop = code + counts[len];
                    if stop > 1 << len {
                        return Err(bad("Oversubscribed prefix code"));
                    }
                    if len > k {
                        for c in code..stop {
                            let slot = (c >> (len - k)).reverse_bits() >> (32 - k);
                            widths[slot as usize] = (len - k) as u8;
                        }
                    }
                    code = stop;
                }
                total += 1 << k;
                tables.base[b] = base as u32;
                for (i, &w) in widths[..1 << k].iter().enumerate() {
                    if w == 0 {
                        continue;
                    }
                    if write {
                        tables.entries[base + i] = (total as u32) << 5 | (w as u32) << 27;
                    }
                    total += 1 << w;
                }
                if total > 100_000 {
                    return Err(bad("Decoding tables exceed memory budget"));
                }
                if !write {
                    continue;
                }
                let entries = &mut tables.entries;
                *h = before;
                h.symbols(b, size, |id, len| {
                    let next = &mut first[len as usize];
                    let bits = (next.reverse_bits() >> (32 - len)) as usize;
                    *next += 1;
                    let symbol = match b {
                        END..INNER => ends[id],
                        INNER..GAP | LEAD..BOOKS => {
                            (id as u32) << 4 | width(tables.words[id]) as u32
                        }
                        _ => id as u32,
                    };
                    let value = (symbol << 5) | len as u32;
                    if (len as usize) <= k {
                        for j in (bits..1 << k).step_by(1 << len) {
                            entries[base + j] = value;
                        }
                    } else {
                        let info = entries[base + (bits & ((1 << k) - 1))];
                        let second = ((info >> 5) & 0x3f_ffff) as usize;
                        let w = info >> 27;
                        for j in (bits >> k..1 << w).step_by(1 << (len as usize - k)) {
                            entries[second + j] = value;
                        }
                    }
                })?;
            }
        }
        Ok(tables)
    }
    pub fn bytes(&self) -> usize {
        self.entries.capacity() * 4 + self.words.capacity() * 8
    }
    #[inline(always)]
    pub fn get(&self, b: usize, bits: u32) -> u32 {
        let k = root(b);
        let slot = self.base[b] as usize + (bits as usize & ((1 << k) - 1));
        let value = self.entries[slot];
        if value & 31 == 0 && value != 0 {
            let second = ((value >> 5) & 0x3f_ffff) as usize;
            let offset = (bits as usize >> k) & ((1 << (value >> 27)) - 1);
            self.entries[second + offset]
        } else {
            value
        }
    }
}
