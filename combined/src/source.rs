//! Offline merge. Both files are borrowed until the encoder has finished.
//! An exact hostname is the join key. Never combine unrelated subdomains.
use crate::format::{bad, valid_host, Signals, BANDS, MAX_RANK, MAX_ROWS};
use std::{collections::HashMap, io};

pub type Entry<'a> = (&'a str, Signals);

/// The standalone CrUX build uses the same rule. Keep www.com as is.
pub fn without_www(host: &str) -> &str {
    host.strip_prefix("www.")
        .filter(|tail| tail.contains('.'))
        .unwrap_or(host)
}
fn origin_host(origin: &str) -> io::Result<&str> {
    let authority = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))
        .ok_or_else(|| bad("Invalid CrUX scheme"))?;
    let mut host = authority;
    if let Some((key, port)) = authority.split_once(':') {
        if !matches!(port.parse::<u16>(), Ok(1..)) {
            return Err(bad("Invalid CrUX port"));
        }
        host = key;
    }
    if !valid_host(host.as_bytes()) {
        return Err(bad("Invalid CrUX host"));
    }
    Ok(without_www(host))
}

pub fn merge<'a>(tranco: &'a str, crux: &'a str) -> io::Result<Vec<Entry<'a>>> {
    let mut names = HashMap::<&str, Signals>::new();
    let mut parents = HashMap::new();
    for (i, row) in tranco.lines().enumerate() {
        let (r, name) = row
            .split_once(',')
            .ok_or_else(|| bad("Expected rank,domain"))?;
        if i >= MAX_RANK as usize || r.parse::<usize>() != Ok(i + 1) || !valid_host(name.as_bytes())
        {
            return Err(bad("Bad Tranco rank or hostname"));
        }
        if i < 1000 {
            parents.insert(
                name,
                if i < 10 {
                    1
                } else if i < 100 {
                    2
                } else {
                    3
                },
            );
        }
        if names
            .insert(
                name,
                Signals {
                    tranco: (i + 1) as u32,
                    band: 0,
                    parent: 0,
                },
            )
            .is_some()
        {
            return Err(bad("Duplicate Tranco name"));
        }
    }
    if names.is_empty() {
        return Err(bad("Empty Tranco snapshot"));
    }
    let mut rows = crux.lines();
    if rows.next() != Some("origin,rank") {
        return Err(bad("Expected origin,rank header"));
    }
    let mut count = 0;
    for row in rows {
        count += 1;
        if count > MAX_RANK {
            return Err(bad("Expected a top-million CrUX snapshot"));
        }
        let (url, text) = row
            .split_once(',')
            .ok_or_else(|| bad("Missing CrUX band"))?;
        let group: u32 = text.parse().map_err(|_| bad("Invalid CrUX band"))?;
        let band = BANDS
            .iter()
            .position(|&b| b == group && group != 0)
            .ok_or_else(|| bad("Unknown CrUX band"))? as u8;
        let key = origin_host(url)?;
        let entry = names.entry(key).or_insert_with(|| {
            let parent = key
                .split_once('.')
                .and_then(|(_, p)| parents.get(p))
                .copied()
                .unwrap_or(0);
            Signals {
                parent,
                ..Signals::default()
            }
        });
        if entry.band == 0 || band < entry.band {
            entry.band = band;
        }
    }
    if count == 0 || names.len() > MAX_ROWS {
        return Err(bad("Invalid source size"));
    }
    let mut result: Vec<_> = names.into_iter().collect();
    result.sort_unstable_by_key(|r| r.0);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn origin_aliases_and_ties() {
        let rows = merge("1,google.com\r\n2,other.net\r\n", "origin,rank\nhttp://www.google.com:80,500000\nhttps://google.com,1000\nhttps://news.google.com,5000\nhttps://www.com,10000\n").unwrap();
        assert_eq!(
            rows,
            [
                (
                    "google.com",
                    Signals {
                        tranco: 1,
                        band: 1,
                        parent: 0
                    }
                ),
                (
                    "news.google.com",
                    Signals {
                        tranco: 0,
                        band: 2,
                        parent: 1
                    }
                ),
                (
                    "other.net",
                    Signals {
                        tranco: 2,
                        band: 0,
                        parent: 0
                    }
                ),
                (
                    "www.com",
                    Signals {
                        tranco: 0,
                        band: 3,
                        parent: 0
                    }
                )
            ]
        );
    }
    #[test]
    fn reject_bad_sources() {
        for row in [
            "https://x.com,0",
            "https://x.com,1001",
            "https://x.com:65536,1000",
            "http://a..b,1000",
            "https://foo.test/path,5000",
            "foo,5000",
        ] {
            assert!(merge("1,a.co", &format!("origin,rank\n{row}")).is_err());
        }
        for input in ["", "3,x.com", "1,x.com\n2,x.com", "1,inv alid"] {
            assert!(merge(input, "origin,rank\nhttps://www.com,1000").is_err());
        }
    }
}
