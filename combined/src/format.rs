use std::io::{self, ErrorKind};

pub const MAGIC: &[u8; 4] = b"DUO1";
pub const MAX_NAME: usize = 253;
pub const MAX_RANK: u32 = 1_000_000;
pub const MAX_ROWS: usize = 2_000_000;
pub const MAX_FILE: usize = 9_100_000;
pub const ALPHABET: &[u8] = b"\0-.0123456789_abcdefghijklmnopqrstuvwxyz";
pub const LETTERS: usize = ALPHABET.len();
pub const ORD: [u8; 256] = {
    let mut map = [0; 256];
    let mut i = 1;
    while i < LETTERS {
        map[ALPHABET[i] as usize] = i as u8;
        i += 1;
    }
    map
};
/// CrUX reports groups, so a value of 1,000 is the top thousand, never a position.
pub const BANDS: [u32; 8] = [0, 1000, 5000, 10_000, 50_000, 100_000, 500_000, 1_000_000];

/// Missing signals use zero. The band index is 1..=7 for names in CrUX.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signals {
    pub tranco: u32,
    pub band: u8,
    /// For CrUX-only names, the immediate parent's Tranco tier.
    /// 1 means top 10, 2 means top 100, 3 means top 1,000. Zero is unknown.
    pub parent: u8,
}
impl Signals {
    pub fn crux(self) -> u32 {
        BANDS[self.band as usize]
    }
}

pub fn bad(message: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, message)
}
pub fn valid_name(name: &[u8]) -> bool {
    (1..=MAX_NAME).contains(&name.len()) && name.iter().all(|&b| ORD[b as usize] != 0)
}
pub fn valid_host(name: &[u8]) -> bool {
    valid_name(name)
        && name.contains(&b'.')
        && name
            .split(|&b| b == b'.')
            .all(|label| (1..=63).contains(&label.len()))
}
pub fn word(bytes: &[u8]) -> u64 {
    let mut dst = [0; 8];
    dst[..bytes.len()].copy_from_slice(bytes);
    u64::from_le_bytes(dst)
}
pub fn width(value: u64) -> usize {
    8 - value.leading_zeros() as usize / 8
}

/// Detect truncated or changed files before decoding them.
pub fn checksum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(2166136261, |h, &b| {
        (h ^ u32::from(b)).wrapping_mul(16777619)
    })
}

// Codebooks in stream order. The rank code includes the CrUX group and
// high part of a Tranco rank. The remaining bits follow only for Tranco.
pub const LOW: u8 = 13;
pub const CONTEXTS: usize = 12;
pub const INFO: usize = 0;
pub const SHAPE: usize = INFO + 3;
pub const END: usize = SHAPE + CONTEXTS;
pub const INNER: usize = END + 1;
pub const GAP: usize = INNER + 2;
pub const LEAD: usize = GAP + LETTERS * 2;
pub const BOOKS: usize = LEAD + LETTERS * 2;
pub const LAST_RANK_GROUP: u32 = 1 + ((MAX_RANK - 1) >> LOW);
pub const META_SIZE: usize = (4 + LAST_RANK_GROUP as usize) * 8;
pub const MAX_TOKENS: usize = 8192;
pub const MAX_ENDS: usize = 8192;
pub const PREFIX: usize = 6;

pub fn size_of_book(index: usize, endings: usize, tokens: usize) -> usize {
    match index {
        INFO..SHAPE => META_SIZE,
        SHAPE..END => 65536,
        END..INNER => endings,
        INNER..GAP | LEAD..BOOKS => tokens,
        GAP..LEAD => LETTERS,
        _ => unreachable!(),
    }
}
pub fn sparse(index: usize) -> bool {
    (SHAPE..END).contains(&index) || index >= LEAD
}

pub const fn depth(index: usize) -> u8 {
    match index {
        INFO..SHAPE => 14,
        SHAPE..END => 13,
        END..INNER => 16,
        INNER..GAP => 16,
        GAP..LEAD => 7,
        _ => 12,
    }
}

// Estimate how common each pair of popularity signals is for this
// spelling. This is a coding context only, not public-suffix parsing.
#[inline]
pub fn meta_context(name: &[u8]) -> usize {
    let Some(j) = name.iter().position(|&c| c == b'.') else {
        return 0;
    };
    let suffix = &name[j + 1..];
    let Some(k) = suffix.iter().position(|&c| c == b'.') else {
        return 0;
    };
    if matches!(
        &suffix[..k],
        b"co" | b"org" | b"com" | b"net" | b"gov" | b"ac" | b"edu"
    ) {
        1
    } else {
        2
    }
}
