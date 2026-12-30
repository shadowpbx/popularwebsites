//! Sorted, unranked domain names. Only the current page is materialized.
//! Block starts are independent so we can seek directly to a result range.
use crate::codec::*;
use std::{cmp::Ordering, io, ops::Range};

#[derive(Clone, Copy)]
struct Token {
    text: [u8; 8],
    len: u8,
}
#[derive(Clone, Copy)]
struct Anchor {
    head: u32,
    bit: u32,
}

fn head(key: &[u8]) -> u32 {
    let mut bytes = [0; 4];
    let n = key.len().min(4);
    bytes[..n].copy_from_slice(&key[..n]);
    u32::from_be_bytes(bytes)
}

pub struct Index {
    raw: Vec<u8>,
    offset: usize,
    pub count: usize,
    pub origins: usize,
    anchors: Vec<Anchor>,
    words: Vec<Token>,
    shapes: Table,
    tokens: Table,
}

struct Name {
    buf: [u8; MAX_NAME + 8],
    len: usize,
}
impl Name {
    fn empty() -> Self {
        Self {
            buf: [0; MAX_NAME + 8],
            len: 0,
        }
    }
    fn bytes(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

impl Index {
    pub fn open(raw: Vec<u8>) -> io::Result<Self> {
        if !(28..=7_800_000).contains(&raw.len()) {
            return Err(invalid("Index length out of range"));
        }
        let (data, digest) = raw.split_at(raw.len() - 4);
        if digest != checksum(data).to_le_bytes() {
            return Err(invalid("Index length or checksum mismatch"));
        }
        let mut h = Header(data);
        if h.bytes(4)? != MAGIC {
            return Err(invalid("Expected a CRX1 index"));
        }
        let origins = h.integer()? as usize;
        let count = h.integer()? as usize;
        let n = h.integer()? as usize;
        if !(1..=1_000_000).contains(&origins)
            || !(1..=origins).contains(&count)
            || !(1..=MAX_TOKENS).contains(&n)
        {
            return Err(invalid("Bad index dimensions"));
        }
        let mut words = Vec::with_capacity(n);
        for _ in 0..n {
            let len = h.byte()?;
            if !(1..=8).contains(&len) {
                return Err(invalid("Invalid word length"));
            }
            let token = h.bytes(len as usize)?;
            if !valid_chars(token) {
                return Err(invalid("Invalid word"));
            }
            let mut text = [0; 8];
            text[..token.len()].copy_from_slice(token);
            words.push(Token { text, len });
        }
        let shapes = Table::read(&mut h, 1 << 19)?;
        let tokens = Table::read(&mut h, n as u32)?;
        let offset = data.len() - h.0.len();
        let mut index = Self {
            raw,
            origins,
            count,
            words,
            shapes,
            tokens,
            offset,
            anchors: Vec::new(),
        };
        index.check()?;
        Ok(index)
    }

    fn stream(&self) -> &[u8] {
        &self.raw[self.offset..self.raw.len() - 4]
    }

    pub fn extra_bytes(&self) -> usize {
        self.anchors.capacity() * size_of::<Anchor>()
            + self.words.capacity() * size_of::<Token>()
            + self.shapes.bytes()
            + self.tokens.bytes()
    }

    /// Validate prefix lengths, byte content, block boundaries and order before
    /// allowing the fast paths to use the immutable bitstream.
    fn check(&mut self) -> io::Result<()> {
        let mut bits = Bits {
            data: self.stream(),
            pos: 0,
        };
        let mut key = Name::empty();
        let mut previous = Name::empty();
        let mut anchors = Vec::with_capacity(self.count.div_ceil(BLOCK));
        for i in 0..self.count {
            let bit = bits.pos as u32;
            if i % BLOCK == 0 {
                key.len = 0;
            }
            let address = self
                .read(&mut bits, &mut key)
                .ok_or_else(|| invalid("Bad domain data"))?;
            if key.bytes() <= previous.bytes()
                || !valid_host(key.bytes())
                || (address.www && key.len + 4 > MAX_NAME)
            {
                return Err(invalid("Invalid or unsorted domain"));
            }
            if i % BLOCK == 0 {
                anchors.push(Anchor {
                    head: head(key.bytes()),
                    bit,
                });
            }
            previous.buf[..key.len].copy_from_slice(key.bytes());
            previous.len = key.len;
        }
        if bits.pos.div_ceil(8) + 4 != bits.data.len() || !bits.data.ends_with(&[0; 4]) {
            return Err(invalid("Unexpected end of index"));
        }
        self.anchors = anchors;
        Ok(())
    }

    #[inline(always)]
    fn read(&self, bits: &mut Bits, key: &mut Name) -> Option<Address> {
        // Header contains common prefix length, token count and three URL flags.
        let shape = self.shapes.get(bits)?;
        let mut len = shape >> 11;
        let n = (shape >> 3) & 255;
        if len > key.len || n == 0 {
            return None;
        }
        let port = if shape & 4 == 0 {
            0
        } else {
            let p = bits.look()? as u16;
            if p == 0 {
                return None;
            }
            bits.pos += 16;
            p
        };
        for _ in 0..n {
            let word = self.words[self.tokens.get(bits)?];
            key.buf.get_mut(len..len + 8)?.copy_from_slice(&word.text);
            len += word.len as usize;
        }
        if len > MAX_NAME {
            return None;
        }
        key.len = len;
        Some(Address {
            www: shape & 1 != 0,
            http: shape & 2 != 0,
            port,
        })
    }

    /// Visit a consecutive interval, starting at the nearest preceding block.
    pub fn visit(&self, range: Range<usize>, mut hit: impl FnMut(&[u8], Address) -> bool) {
        if range.is_empty() || range.start >= self.count {
            return;
        }
        let block = range.start / BLOCK;
        let mut bits = Bits {
            data: self.stream(),
            pos: self.anchors[block].bit as usize,
        };
        let mut key = Name::empty();
        for i in block * BLOCK..range.end.min(self.count) {
            let addr = self.read(&mut bits, &mut key).expect("checked stream");
            if i >= range.start && !hit(key.bytes(), addr) {
                return;
            }
        }
    }

    /// The four-byte comparison usually avoids touching the encoded names.
    /// Equal heads must always be disambiguated with the entire anchor.
    fn lower(&self, target: &[u8]) -> usize {
        let tag = head(target);
        let mut key = Name::empty();
        let pos = self
            .anchors
            .partition_point(|anchor| match anchor.head.cmp(&tag) {
                Ordering::Less => true,
                Ordering::Greater => false,
                Ordering::Equal => {
                    let mut bits = Bits {
                        data: self.stream(),
                        pos: anchor.bit as usize,
                    };
                    self.read(&mut bits, &mut key).expect("checked anchor");
                    key.bytes() < target
                }
            });
        if pos == 0 {
            return 0;
        }
        let mut i = (pos - 1) * BLOCK;
        self.visit(i..i + BLOCK, |name, _| {
            if name >= target {
                return false;
            }
            i += 1;
            true
        });
        i
    }

    fn matching(&self, key: &[u8], exact: bool) -> Range<usize> {
        if key.is_empty() {
            return 0..self.count;
        }
        let start = self.lower(key);
        if exact {
            let mut found = false;
            self.visit(start..start + 1, |name, _| {
                found = name == key;
                false
            });
            return start..start + usize::from(found);
        }
        // Normalized keys are ASCII, so incrementing the last byte is safe.
        let mut end = key.to_vec();
        *end.last_mut().unwrap() += 1;
        start..self.lower(&end)
    }

    /// Offer complete names without moving any items in the alphabetical list.
    pub fn completions(&self, search: &Search) -> Vec<String> {
        let word = &search.term;
        if search.mode != PREFIX || !(2..=63).contains(&word.len()) || word.contains('.') {
            return Vec::new();
        }
        ["com", "net", "org"]
            .iter()
            .map(|tld| format!("{word}.{tld}"))
            .filter(|name| !self.matching(name.as_bytes(), true).is_empty())
            .collect()
    }

    pub fn page(&self, search: &Search, offset: usize, limit: usize, reverse: bool) -> Page {
        let key = search.term.as_bytes();
        let mut rows = Vec::with_capacity(limit);
        let mut add = |name: &[u8], addr: Address| {
            let name = std::str::from_utf8(name).expect("ASCII").to_owned();
            rows.push((name, addr));
        };
        let total = if key.is_empty() || matches!(search.mode, PREFIX | EXACT) {
            let range = self.matching(key, search.mode == EXACT);
            let page = page_range(range.len(), offset, limit, reverse);
            self.visit(
                range.start + page.start..range.start + page.end,
                |name, addr| {
                    add(name, addr);
                    true
                },
            );
            range.len()
        } else {
            let matches = |name: &[u8]| {
                if search.mode == SUFFIX {
                    name.ends_with(key)
                } else {
                    contains(name, key)
                }
            };
            // Iterate blocks in the direction requested without storing a
            // million matches. Inside a block names share their predecessors.
            let mut total = 0;
            let mut group = Vec::with_capacity(BLOCK);
            for i in 0..self.anchors.len() {
                let block = if reverse {
                    self.anchors.len() - 1 - i
                } else {
                    i
                };
                let start = block * BLOCK;
                // A deep reverse page only needs temporary storage for the
                // blocks which can actually overlap the requested page.
                let capture = total < offset + limit && total + BLOCK > offset;
                self.visit(start..start + BLOCK, |name, addr| {
                    if matches(name) {
                        if reverse && capture {
                            group.push((name.to_vec(), addr));
                        } else if (offset..offset + limit).contains(&total) {
                            add(name, addr);
                        }
                        total += 1;
                    }
                    true
                });
                let base = total - group.len();
                for (pos, (name, addr)) in group.drain(..).rev().enumerate() {
                    if (offset..offset + limit).contains(&(pos + base)) {
                        add(&name, addr);
                    }
                }
            }
            total
        };
        if reverse && (key.is_empty() || matches!(search.mode, PREFIX | EXACT)) {
            rows.reverse();
        }
        Page { total, rows }
    }
}

fn page_range(len: usize, start: usize, limit: usize, reverse: bool) -> Range<usize> {
    let first = start.min(len);
    let end = (first + limit).min(len);
    if reverse {
        len - end..len - first
    } else {
        first..end
    }
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.len() > haystack.len() {
        return false;
    }
    if needle.len() == 1 {
        return haystack.contains(&needle[0]);
    }
    haystack
        .windows(needle.len())
        .any(|s| s[0] == needle[0] && s == needle)
}

pub struct Page {
    pub total: usize,
    pub rows: Vec<(String, Address)>,
}

pub const PREFIX: u32 = 0;
pub const EXACT: u32 = 1;
pub const CONTAINS: u32 = 2;
pub const SUFFIX: u32 = 3;
pub const MAX_INPUT: usize = 8192;

pub struct Search {
    pub mode: u32,
    pub term: String,
}

impl Search {
    pub fn parse(text: &str, mode: u32) -> Result<Self, &'static str> {
        if mode > SUFFIX || text.len() > MAX_INPUT {
            return Err("Invalid search settings.");
        }
        let s = text.trim();
        if s.is_empty() || s == "*" {
            return Ok(Self {
                mode,
                term: String::new(),
            });
        }
        let lower = s.to_ascii_lowercase();
        let (mode, text) = if lower.contains("://")
            || lower.contains('/')
            || lower.contains('?')
            || lower.contains('#')
            || lower.contains(':')
        {
            let url = lower
                .strip_prefix("https://")
                .or_else(|| lower.strip_prefix("http://"))
                .or_else(|| lower.strip_prefix("//"))
                .unwrap_or(&lower);
            let authority = url.split(['/', '?', '#']).next().unwrap_or("");
            if authority.contains('@') {
                return Err("Enter a URL without login details.");
            }
            let host = if let Some((host, port)) = authority.split_once(':') {
                if port.parse::<u16>().is_err() {
                    return Err("Use a domain or an HTTP or HTTPS URL.");
                }
                host
            } else {
                authority
            };
            (EXACT, host.trim_end_matches('.'))
        } else if lower.starts_with('*') && lower.ends_with('*') {
            (CONTAINS, lower.trim_matches('*'))
        } else if let Some(t) = lower.strip_prefix('*') {
            (SUFFIX, t)
        } else if let Some(t) = lower.strip_suffix('*') {
            (PREFIX, t)
        } else if mode == EXACT {
            (mode, lower.trim_end_matches('.'))
        } else {
            (mode, lower.as_str())
        };
        let term = simple_name(text);
        if !valid_chars(term.as_bytes()) {
            return Err("Enter a domain name or part of one, without spaces.");
        }
        Ok(Self {
            mode,
            term: term.to_owned(),
        })
    }
}
