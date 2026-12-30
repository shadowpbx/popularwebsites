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
        const T: [u32; 256] = table();
        for &b in bytes {
            self.0 = (self.0 >> 8) ^ T[(self.0 as u8 ^ b) as usize];
        }
    }
    fn finish(&self) -> [u8; 4] {
        (!self.0).to_le_bytes()
    }
}
