//! The on-disk stream uses two small canonical Huffman alphabets.
//! Each table stores its symbols in increasing code length, then numeric order.
//! The decoder never needs a tree, even when checking a new index.
use std::io::{self, ErrorKind};

pub const MAGIC: &[u8; 4] = b"CRX1";
pub const BLOCK: usize = 16;
pub const MAX_BITS: usize = 15;
pub const MAX_TOKENS: usize = 8192;
pub const MAX_NAME: usize = 253;

pub fn invalid(reason: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, reason)
}

/// A small accidental-corruption check. The distribution also has SHA-256 sums.
pub fn checksum(data: &[u8]) -> u32 {
    data.iter().fold(2166136261, |a, &b| {
        (a ^ u32::from(b)).wrapping_mul(16777619)
    })
}

pub fn valid_chars(name: &[u8]) -> bool {
    (1..=MAX_NAME).contains(&name.len())
        && name
            .iter()
            .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-._".contains(&b))
}

pub fn valid_host(name: &[u8]) -> bool {
    valid_chars(name)
        && name.contains(&b'.')
        && name
            .split(|&b| b == b'.')
            .all(|part| (1..=63).contains(&part.len()))
}

/// Fold a leading www alias, except for two-label names such as www.com.
pub fn simple_name(host: &str) -> &str {
    host.strip_prefix("www.")
        .filter(|s| s.contains('.'))
        .unwrap_or(host)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Address {
    pub www: bool,
    pub http: bool,
    /// Zero stands for the default port of the selected scheme.
    pub port: u16,
}
impl Address {
    pub fn url(self, name: &str) -> String {
        let scheme = if self.http { "http" } else { "https" };
        let alias = if self.www { "www." } else { "" };
        if self.port == 0 {
            format!("{scheme}://{alias}{name}")
        } else {
            format!("{scheme}://{alias}{name}:{}", self.port)
        }
    }
}

pub struct Header<'a>(pub &'a [u8]);
impl<'a> Header<'a> {
    pub fn bytes(&mut self, n: usize) -> io::Result<&'a [u8]> {
        let (part, rest) = self
            .0
            .split_at_checked(n)
            .ok_or_else(|| invalid("Incomplete header"))?;
        self.0 = rest;
        Ok(part)
    }
    pub fn byte(&mut self) -> io::Result<u8> {
        Ok(self.bytes(1)?[0])
    }
    pub fn integer(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
}

/// Expand a lookup table once, then decode a symbol with a single load.
pub struct Table(Vec<u32>);
impl Table {
    pub fn read(h: &mut Header, limit: u32) -> io::Result<Self> {
        let n = h.integer()?;
        if n == 0 || n > (1 << MAX_BITS) {
            return Err(invalid("Invalid codebook size"));
        }
        let mut table = vec![0; 1 << MAX_BITS];
        let (mut code, mut prev) = (0u32, 0usize);
        for _ in 0..n {
            let width = h.byte()? as usize;
            let value = h.integer()?;
            if !(1..=MAX_BITS).contains(&width) || width < prev || value >= limit {
                return Err(invalid("Invalid codebook entry"));
            }
            code <<= width - prev;
            if code >= (1 << width) {
                return Err(invalid("Overlapping codes"));
            }
            let start = (code.reverse_bits() >> (32 - width)) as usize;
            for slot in table[start..].iter_mut().step_by(1 << width) {
                *slot = (value << 4) | width as u32;
            }
            prev = width;
            code += 1;
        }
        Ok(Self(table))
    }

    pub fn bytes(&self) -> usize {
        self.0.capacity() * 4
    }

    #[inline(always)]
    pub fn get(&self, bits: &mut Bits) -> Option<usize> {
        let record = self.0[bits.look()? & ((1 << MAX_BITS) - 1)];
        if record == 0 {
            return None;
        }
        bits.pos += (record & 15) as usize;
        Some((record >> 4) as usize)
    }
}

pub struct Bits<'a> {
    pub data: &'a [u8],
    pub pos: usize,
}
impl Bits<'_> {
    /// Four zero bytes trail the payload so the last code can use this read.
    #[inline(always)]
    pub fn look(&self) -> Option<usize> {
        let start = self.pos / 8;
        let word = u32::from_le_bytes(self.data.get(start..start + 4)?.try_into().ok()?);
        Some((word >> (self.pos % 8)) as usize)
    }
}
