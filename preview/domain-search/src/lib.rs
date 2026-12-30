//! Offline search over a single compressed, ranked domain list.
mod compact;
mod file;
mod input;
pub use compact::Packed;
pub use file::{build, load, Snapshot};
pub use input::normalize;
use std::io;

pub type Result<T> = io::Result<T>;
const MAX_COUNT: usize = (1 << 20) - 1;
const MAX_KEY: usize = 253;
fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}
fn ascii_name(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && bytes.len() <= MAX_KEY
        && bytes
            .iter()
            .all(|&b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}

/// Incremental CRC for detecting incomplete writes and accidental damage.
pub(crate) struct Checksum(u32);
impl Checksum {
    fn new() -> Self {
        Self(u32::MAX)
    }
    fn update(&mut self, bytes: &[u8]) {
        const fn table() -> [u32; 256] {
            let mut t = [0; 256];
            let mut i = 0;
            while i < 256 {
                let mut v = i as u32;
                let mut j = 0;
                while j < 8 {
                    v = (v >> 1) ^ if v & 1 == 0 { 0 } else { 0xedb88320 };
                    j += 1;
                }
                t[i] = v;
                i += 1;
            }
            t
        }
        // Compute eight bytes at a time, retaining the index's CRC format.
        const fn slices() -> [[u32; 256]; 8] {
            let mut all = [[0; 256]; 8];
            all[0] = table();
            let mut i = 1;
            while i < 8 {
                let mut j = 0;
                while j < 256 {
                    let prev = all[i - 1][j];
                    all[i][j] = (prev >> 8) ^ all[0][(prev & 255) as usize];
                    j += 1;
                }
                i += 1;
            }
            all
        }
        const T: [[u32; 256]; 8] = slices();
        let (groups, remainder) = bytes.as_chunks::<8>();
        for chunk in groups {
            let x = u32::from_le_bytes(chunk[..4].try_into().unwrap()) ^ self.0;
            self.0 = T[7][(x & 255) as usize]
                ^ T[6][((x >> 8) & 255) as usize]
                ^ T[5][((x >> 16) & 255) as usize]
                ^ T[4][(x >> 24) as usize]
                ^ T[3][chunk[4] as usize]
                ^ T[2][chunk[5] as usize]
                ^ T[1][chunk[6] as usize]
                ^ T[0][chunk[7] as usize];
        }
        for &b in remainder {
            self.0 = (self.0 >> 8) ^ T[0][(self.0 as u8 ^ b) as usize];
        }
    }
    fn finish(&self) -> [u8; 4] {
        (!self.0).to_le_bytes()
    }
}

/// Match a normalized fragment. Check eight possible starting positions at a
/// time. A candidate must match both ends before comparing all its bytes.
#[inline]
pub fn contains_fragment(key: &[u8], needle: &[u8]) -> bool {
    let n = needle.len();
    if n == 0 {
        return true;
    }
    if n > key.len() {
        return false;
    }
    if n == 1 {
        return key.contains(&needle[0]);
    }
    let positions = key.len() - n + 1;
    if positions < 8 {
        return key[..positions]
            .iter()
            .enumerate()
            .any(|(i, &c)| c == needle[0] && &key[i..i + n] == needle);
    }
    let first = u64::from_le_bytes([needle[0]; 8]);
    let last = u64::from_le_bytes([needle[n - 1]; 8]);
    let mut start = 0;
    let read = |pos: usize| u64::from_le_bytes(key[pos..pos + 8].try_into().unwrap());
    loop {
        let mismatch = (read(start) ^ first) | (read(start + n - 1) ^ last);
        let mut candidates =
            mismatch.wrapping_sub(0x0101_0101_0101_0101) & !mismatch & 0x8080_8080_8080_8080;
        while candidates != 0 {
            let i = start + candidates.trailing_zeros() as usize / 8;
            if &key[i..i + n] == needle {
                return true;
            }
            candidates &= candidates - 1;
        }
        if start + 8 >= positions {
            return false;
        }
        start = (start + 8).min(positions - 8);
    }
}
