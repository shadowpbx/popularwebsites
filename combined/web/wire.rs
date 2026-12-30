//! Small HTML transport shared with the offline bundler. The C experiment
//! demonstrated this base-248 representation in experiments/one-mb.
pub const RADIX: u32 = 248;
pub const BASE: u32 = 32768;
pub const CHUNK: usize = 24576;
pub const UNITS: usize = 25000;
pub const SPECIAL: [u16; 32] = [
    0x20ac, 0, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160, 0x2039, 0x152,
    0, 0x17d, 0, 0, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc, 0x2122, 0x161,
    0x203a, 0x153, 0, 0x17e, 0x178,
];
pub const fn allowed(c: u8) -> bool {
    !matches!(c, 0 | 13 | 60 | 129 | 141 | 143 | 144 | 157)
}
pub fn byte(c: u16) -> Option<u8> {
    if c < 128 || (160..=255).contains(&c) {
        Some(c as u8)
    } else {
        SPECIAL.iter().position(|&s| s == c).map(|i| 128 + i as u8)
    }
}
