//! Lower costs appear first. The derived ordering is separate from the
//! original web popularity signals. Exact hostnames always have cost zero.
use crate::Signals;

// CrUX reports groups. Monotone weights give more influence to the most
// frequently visited groups, without assigning a rank within any group.
const FACTORS: [u32; 8] = [0, 1, 2, 3, 5, 8, 16, 80];
const CRUX_ONLY: [u32; 8] = [0, 1400, 5600, 14_000, 44_000, 100_000, 550_000, 1_300_000];

#[inline]
fn weight(s: Signals) -> u32 {
    match (s.tranco, s.band as usize) {
        (0, b) => CRUX_ONLY[b] * [64, 1, 2, 6][s.parent as usize],
        (rank, 0) => 150_000 + rank * 96,
        (rank, b) => rank * FACTORS[b],
    }
}

// Require a specific service-like label or ending. An arbitrary substring
// such as "api" in a word provides little evidence about a website.
fn service(label: &[u8]) -> bool {
    matches!(
        label,
        b"cdn" | b"static" | b"assets" | b"telemetry" | b"metrics" | b"adserver"
    ) || label.ends_with(b"cdn")
        || label.starts_with(b"cdn-")
        || label.ends_with(b"apis")
        || label.ends_with(b"adservices")
        || label.ends_with(b"analytics")
        || label.ends_with(b"tagmanager")
        || label.ends_with(b"syndication")
        || label.ends_with(b"static")
        || label.ends_with(b"-nocookie")
}

#[derive(Clone, Copy)]
pub(crate) struct Priority {
    normal: u32,
    label: u32,
    length: usize,
}
impl Priority {
    #[inline]
    pub fn new(key: &[u8], s: Signals) -> Self {
        let length = key.iter().position(|&c| c == b'.').unwrap_or(key.len());
        let mut normal = weight(s);
        // Break ties within large CrUX-only bands in favor of concise names.
        if s.tranco == 0 {
            normal = normal.saturating_add((key.len() as u32) * (normal / 128));
        } else if s.band == 0
            && s.tranco <= 1024
            && length <= 8
            && key[..length].iter().all(u8::is_ascii_alphabetic)
            && key
                .get(length + 1..)
                .is_some_and(|tld| !tld.contains(&b'.'))
        {
            // Short alphabetic redirects are easy to type even when the
            // destination, rather than the typed spelling, appears in CrUX.
            normal = (16 << length) + 8 * s.tranco;
        }
        if service(&key[..length]) && !matches!(s.band, 1..=3) {
            normal = normal.saturating_mul(256);
        }
        // A popular redirect can be absent from CrUX. Recognize an explicit
        // first label without letting a rare, short domain win accidentally.
        let label = if length >= 2 && (1..=2048).contains(&s.tranco) {
            normal.min(s.tranco * 16)
        } else {
            normal
        };
        Self {
            normal,
            label,
            length,
        }
    }
    pub fn bound(self) -> u32 {
        self.label
    }
    pub fn cost(self, typed: usize) -> u32 {
        if self.length == typed {
            self.label
        } else {
            self.normal
        }
    }
}
