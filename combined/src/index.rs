//! Sparse block directory over one sorted, front-coded stream.
//! Each checkpoint stores six letters, a bit offset and a score bound.
use crate::{
    codebook::{Header, Tables},
    format::*,
    order::Priority,
    search::{Hot, Top},
};
use std::{fs, io, path::Path};

const MASK: u32 = (1 << 27) - 1;
const BUFFER: usize = MAX_NAME + 8;
#[derive(Clone, Copy, Default)]
pub(crate) struct Block {
    pub tag: u32,
    start: u32,
}
impl Block {
    pub fn floor(self) -> u32 {
        1 << (self.start >> 27)
    }
    fn bit(self) -> usize {
        (self.start & MASK) as usize
    }
}
#[inline]
pub(crate) fn tag(key: &[u8]) -> u32 {
    let mut code = 0;
    for i in 0..PREFIX {
        code = code * LETTERS as u32 + key.get(i).map_or(0, |&b| ORD[b as usize] as u32);
    }
    code
}

pub(crate) struct Cursor {
    pub bit: usize,
    name: [u8; BUFFER],
    len: usize,
    context: usize,
}
impl Cursor {
    fn empty(bit: usize) -> Self {
        Self {
            bit,
            name: [0; BUFFER],
            len: 0,
            context: 0,
        }
    }
    pub fn name(&self) -> &[u8] {
        &self.name[..self.len]
    }
    fn restart(&mut self, block: Block) {
        self.bit = block.bit();
        self.context = 0;
        self.len = PREFIX;
        let mut code = block.tag;
        for letter in self.name[..PREFIX].iter_mut().rev() {
            *letter = ALPHABET[code as usize % LETTERS];
            code /= LETTERS as u32;
        }
    }
    pub fn advance(&mut self, db: &Index<'_>) -> Signals {
        self.decode::<false>(db).expect("validated row")
    }
    // Each code uses at most 16 bits. Eight bytes of zero padding permit
    // the last unaligned read. The checked and query paths share the decoder.
    #[inline(always)]
    fn decode<const CHECK: bool>(&mut self, db: &Index<'_>) -> Option<Signals> {
        let t = &db.tables;
        let mut at = self.bit;
        let mut read = |id: usize| -> Option<u32> {
            if CHECK && at / 8 + 4 > db.data.len() {
                return None;
            }
            let bytes = u32::from_le_bytes(db.data[at / 8..at / 8 + 4].try_into().unwrap());
            let value = t.get(id, bytes >> (at & 7));
            if CHECK && value & 31 == 0 {
                return None;
            }
            at += (value & 31) as usize;
            Some(value >> 5)
        };
        let shape = read(SHAPE + self.context)?;
        let mut p = (shape >> 8) as usize;
        if CHECK && (p > self.len || (self.context == 0 && p > PREFIX)) {
            return None;
        }
        let split = if self.context == 0 || p == self.len {
            0
        } else {
            ORD[self.name[p] as usize] as usize
        };
        self.context = (p + 1).min(CONTEXTS - 1);
        let suffix = read(END)? as usize;
        let count = (shape & 255) as usize;
        if count != 0 {
            let single = usize::from(count == 1) * LETTERS;
            let lead = read(GAP + single + split)? as usize;
            let mut id = LEAD + single + lead;
            for part in 0..count {
                let tok = read(id)? as usize;
                if CHECK && p > MAX_NAME {
                    return None;
                }
                let word = t.words[tok >> 4].to_le_bytes();
                if CHECK && part == 0 && ORD[word[0] as usize] as usize != lead {
                    return None;
                }
                self.name[p..p + 8].copy_from_slice(&word);
                p += tok & 15;
                id = INNER + usize::from(part + 2 == count);
            }
        }
        let n = db.data[suffix] as usize;
        if CHECK && p + n > MAX_NAME {
            return None;
        }
        if n <= 8 {
            self.name[p..p + 8].copy_from_slice(&db.data[suffix + 1..suffix + 9]);
        } else {
            self.name[p..p + n].copy_from_slice(&db.data[suffix + 1..suffix + 1 + n]);
        }
        self.len = p + n;
        let info = read(INFO + meta_context(self.name()))?;
        let mut hi = info >> 3;
        let parent = hi.saturating_sub(LAST_RANK_GROUP) as u8;
        if parent != 0 {
            hi = 0;
        }
        let band = (info & 7) as u8;
        let tranco = if hi == 0 {
            0
        } else {
            if CHECK && at / 8 + 4 > db.data.len() {
                return None;
            }
            let raw = u32::from_le_bytes(db.data[at / 8..at / 8 + 4].try_into().unwrap());
            let value = (((hi - 1) << LOW) | ((raw >> (at & 7)) & ((1 << LOW) - 1))) + 1;
            at += LOW as usize;
            value
        };
        self.bit = at;
        Some(Signals {
            tranco,
            band,
            parent,
        })
    }
}

pub struct Index<'a> {
    data: &'a [u8],
    tables: Tables,
    pub(crate) blocks: Vec<Block>,
    pub(crate) stride: usize,
    count: usize,
    ranked: u32,
    origins: usize,
    pub(crate) hot: Hot,
}
pub fn load(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    use io::Read;
    let mut file = fs::File::open(path)?;
    let attr = file.metadata()?;
    if !attr.is_file() || !(29..=MAX_FILE as u64).contains(&attr.len()) {
        return Err(bad("Invalid index file size"));
    }
    let mut bytes = vec![0; attr.len() as usize];
    file.read_exact(&mut bytes)?;
    if file.read(&mut [0])? != 0 {
        return Err(bad("Index file changed"));
    }
    Ok(bytes)
}

impl<'a> Index<'a> {
    pub fn open(bytes: &'a [u8]) -> io::Result<Self> {
        if !(29..=MAX_FILE).contains(&bytes.len()) || !bytes.starts_with(MAGIC) {
            return Err(bad("Expected a DUO1 index"));
        }
        let (data, crc) = bytes.split_at(bytes.len() - 4);
        if checksum(data).to_le_bytes() != crc || !data.ends_with(&[0; 8]) {
            return Err(bad("Invalid index checksum or padding"));
        }
        let count = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
        let ranked = u32::from_le_bytes(data[8..12].try_into().unwrap());
        let stride = data[12] as usize;
        if !(1..=MAX_ROWS).contains(&count)
            || ranked == 0
            || ranked > MAX_RANK
            || ranked as usize > count
            || stride == 0
        {
            return Err(bad("Invalid index dimensions"));
        }
        let mut h = Header { data, pos: 13 };
        let tables = Tables::read(&mut h)?;
        let n = count.div_ceil(stride);
        if data.len() + tables.bytes() + n * 8 > 9_200_000 {
            return Err(bad("Index exceeds the memory budget"));
        }
        let mut db = Self {
            data,
            tables,
            blocks: Vec::with_capacity(n),
            stride,
            count,
            ranked,
            origins: 0,
            hot: Hot::default(),
        };
        db.check(h.pos * 8)?;
        Ok(db)
    }
    fn check(&mut self, bit: usize) -> io::Result<()> {
        let mut seen = vec![0u64; (self.ranked as usize).div_ceil(64)];
        let mut top = Top::new(self.count);
        let mut ordered = 0;
        let mut c = Cursor::empty(bit);
        let mut last = [0u8; BUFFER];
        let mut prev = 0;
        for begin in (0..self.count).step_by(self.stride) {
            c.context = 0;
            let start = c.bit;
            let mut first = 0;
            let mut best = u32::MAX;
            for i in begin..(begin + self.stride).min(self.count) {
                let s = c
                    .decode::<true>(self)
                    .ok_or_else(|| bad("Invalid domain record"))?;
                if s.tranco > self.ranked
                    || (s.tranco == 0 && s.band == 0)
                    || c.name() <= &last[..prev]
                    || !valid_host(c.name())
                {
                    return Err(bad("Invalid rank, group or name order"));
                }
                if s.tranco > 0 {
                    let k = (s.tranco - 1) as usize;
                    let mask = 1u64 << (k % 64);
                    if seen[k / 64] & mask != 0 {
                        return Err(bad("Duplicate rank"));
                    }
                    seen[k / 64] |= mask;
                    ordered += 1;
                }
                self.origins += usize::from(s.band != 0);
                if i == begin {
                    first = tag(c.name());
                }
                let bound = Priority::new(c.name(), s).bound();
                top.add(i, bound);
                best = best.min(bound);
                prev = c.len;
                last[..prev].copy_from_slice(c.name());
            }
            self.blocks.push(Block {
                tag: first,
                start: start as u32 | (best.ilog2() << 27),
            });
        }
        if ordered != self.ranked || c.bit.div_ceil(8) + 8 != self.data.len() {
            return Err(bad("Incomplete index"));
        }
        drop(seen);
        self.hot = top.finish(self);
        Ok(())
    }
    pub fn len(&self) -> usize {
        self.count
    }
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
    pub fn ranked(&self) -> u32 {
        self.ranked
    }
    pub fn crux_names(&self) -> usize {
        self.origins
    }
    pub fn file_bytes(&self) -> usize {
        self.data.len() + 4
    }
    pub fn extra_bytes(&self) -> usize {
        self.tables.bytes()
            + self.blocks.capacity() * 8
            + std::mem::size_of::<Self>()
            + self.hot.bytes()
    }
    pub(crate) fn cursor(&self, i: usize) -> Cursor {
        let mut c = Cursor::empty(0);
        c.restart(self.blocks[i]);
        c
    }
    pub(crate) fn block_len(&self, i: usize) -> usize {
        self.stride.min(self.count - i * self.stride)
    }
    /// Last block whose first key is <= the needle. A tag collision
    /// only needs further decoding for long prefixes.
    pub(crate) fn locate(&self, key: &[u8]) -> usize {
        let aim = tag(key);
        let hi = self.blocks.partition_point(|b| b.tag <= aim);
        if key.len() < PREFIX || hi == 0 || self.blocks[hi - 1].tag != aim {
            return hi.saturating_sub(1);
        }
        let mut lo = self.blocks[..hi].partition_point(|b| b.tag < aim);
        let mut end = hi;
        while lo < end {
            let i = (lo + end) / 2;
            let mut c = self.cursor(i);
            c.advance(self);
            if c.name() <= key {
                lo = i + 1;
            } else {
                end = i;
            }
        }
        lo.saturating_sub(1)
    }
    pub fn exact(&self, key: &[u8]) -> Option<Signals> {
        if !valid_name(key) {
            return None;
        }
        let i = self.locate(key);
        let mut c = self.cursor(i);
        for _ in 0..self.block_len(i) {
            let s = c.advance(self);
            match c.name().cmp(key) {
                std::cmp::Ordering::Less => {}
                std::cmp::Ordering::Equal => return Some(s),
                std::cmp::Ordering::Greater => return None,
            }
        }
        None
    }
    pub fn visit(&self, mut emit: impl FnMut(&[u8], Signals) -> bool) {
        for i in 0..self.blocks.len() {
            let mut c = self.cursor(i);
            for _ in 0..self.block_len(i) {
                let s = c.advance(self);
                if !emit(c.name(), s) {
                    return;
                }
            }
        }
    }
    pub fn at_rank(&self, rank: u32) -> Option<Vec<u8>> {
        if rank == 0 || rank > self.ranked {
            return None;
        }
        if let Some(name) = self.hot.rank(rank) {
            return Some(name);
        }
        let mut found = None;
        self.visit(|key, s| {
            if s.tranco == rank {
                found = Some(key.to_vec());
                false
            } else {
                true
            }
        });
        found
    }
}
