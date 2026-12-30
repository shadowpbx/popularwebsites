//! Shared native and WebAssembly query parser. A pasted URL is an exact lookup.
use crate::{
    format::{bad, valid_name},
    source::without_www,
    Hit, Index, Page, Sort,
};
use std::io;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Mode {
    Prefix,
    Exact,
    Contains,
    Rank,
}

pub struct Answer {
    pub mode: Mode,
    pub term: String,
    pub page: Page,
}
fn rank(text: &str, max: u32) -> io::Result<u32> {
    let err = || bad("Enter a valid Tranco rank.");
    if text.contains(',') {
        let mut parts = text.split(',');
        if !(1..=3).contains(&parts.next().unwrap_or("").len()) || parts.any(|p| p.len() != 3) {
            return Err(err());
        }
    }
    let value = text.replace(',', "");
    if !value.bytes().all(|b| b.is_ascii_digit()) {
        return Err(err());
    }
    value
        .parse::<u32>()
        .ok()
        .filter(|n| (1..=max).contains(n))
        .ok_or_else(err)
}
fn address(text: &str) -> io::Result<&str> {
    let rest = if let Some((scheme, tail)) = text.split_once("://") {
        if scheme != "https" && scheme != "http" {
            return Err(bad("Use an HTTP or HTTPS URL."));
        }
        tail
    } else {
        text.strip_prefix("//").unwrap_or(text)
    };
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default();
    if let Some((name, port)) = host.rsplit_once(':') {
        if !matches!(port.parse::<u16>(), Ok(1..)) {
            return Err(bad("Invalid port."));
        }
        Ok(name)
    } else {
        Ok(host)
    }
}
fn single(hit: Option<Hit>) -> Page {
    Page {
        total: usize::from(hit.is_some()),
        rows: hit.into_iter().collect(),
        next: 0,
    }
}
impl Index<'_> {
    pub fn query(
        &self,
        text: &str,
        mut mode: Mode,
        sort: Sort,
        after: u64,
        limit: usize,
    ) -> io::Result<Answer> {
        if text.len() > 8192 || !(1..=100).contains(&limit) || after >= (1 << 53) {
            return Err(bad("Invalid query length, cursor or page size."));
        }
        let value = text.trim().to_ascii_lowercase();
        let mut part = value.as_str();
        if let Some(number) = part.strip_prefix('#') {
            part = number.trim();
            mode = Mode::Rank;
            if part.is_empty() {
                return Err(bad("Enter a Tranco rank after #."));
            }
        } else if part.contains(['/', ':', '?', '#', '@']) {
            part = address(part)?;
            if part.is_empty() {
                return Err(bad("The URL needs a hostname."));
            }
            mode = Mode::Exact;
        } else if part.ends_with('*') {
            mode = if part.starts_with('*') && part.len() > 1 {
                Mode::Contains
            } else {
                Mode::Prefix
            };
            part = part.trim_matches('*');
        }
        if part.is_empty() {
            return Ok(Answer {
                mode,
                term: String::new(),
                page: self.prefix(b"", limit, sort, after),
            });
        }
        if mode == Mode::Rank {
            let number = rank(part, self.ranked())?;
            let name = self.at_rank(number).ok_or_else(|| bad("Rank not found."))?;
            let s = self.exact(&name).ok_or_else(|| bad("Name not found."))?;
            return Ok(Answer {
                mode,
                term: number.to_string(),
                page: single(Some(Hit::new(&name, s))),
            });
        }
        if mode == Mode::Exact {
            part = part.strip_suffix('.').unwrap_or(part);
        }
        if !valid_name(part.as_bytes()) {
            return Err(bad("Enter an ASCII hostname or domain fragment."));
        }
        let page = match mode {
            Mode::Exact => {
                let mut s = self.exact(part.as_bytes());
                if s.is_none() && without_www(part) != part {
                    part = without_www(part);
                    s = self.exact(part.as_bytes());
                }
                single(s.map(|signal| Hit::new(part.as_bytes(), signal)))
            }
            Mode::Prefix => self.prefix(part.as_bytes(), limit, sort, after),
            Mode::Contains => self.contains(part.as_bytes(), limit, sort, after),
            Mode::Rank => unreachable!(),
        };
        Ok(Answer {
            mode,
            term: part.to_string(),
            page,
        })
    }
}
