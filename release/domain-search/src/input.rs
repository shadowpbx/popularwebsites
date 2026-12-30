use crate::{ascii_name, invalid, Result, MAX_COUNT};
use std::{
    borrow::Cow,
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};

/// Each input row is consumed before reading the next, even on bad input.
pub(crate) fn read_source(
    path: &Path,
    mut add: impl FnMut(&[u8], u32) -> Result<()>,
) -> Result<usize> {
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("Input must be a regular file"));
    }
    let mut f = BufReader::new(file);
    let mut row = Vec::with_capacity(272);
    let mut count = 0;
    let mut ranked = false;
    loop {
        row.clear();
        let len = f.by_ref().take(280).read_until(b'\n', &mut row)?;
        if len == 0 {
            break;
        }
        count += 1;
        if len >= 280 {
            return Err(invalid(format!("Row {count} is too long")));
        }
        if count > MAX_COUNT {
            return Err(invalid("The snapshot exceeds the 20-bit rank limit"));
        }
        let line = std::str::from_utf8(&row)
            .map_err(|_| invalid(format!("Invalid UTF-8 at line {count}")))?;
        let line = line.strip_suffix('\n').unwrap_or(line);
        let line = line.strip_suffix('\r').unwrap_or(line);
        let line = if count == 1 {
            ranked = line.contains(',');
            line.strip_prefix('\u{feff}').unwrap_or(line)
        } else {
            line
        };
        let name = if ranked {
            let Some((r, k)) = line.split_once(',') else {
                return Err(invalid(format!("Missing domain at line {count}")));
            };
            if r.parse::<usize>() != Ok(count) {
                return Err(invalid(format!("Expected rank {count} on line {count}")));
            }
            k
        } else {
            line
        };
        if !ascii_name(name.as_bytes()) {
            return Err(invalid(format!(
                "Expected a lowercase ASCII domain at line {count}"
            )));
        }
        add(name.as_bytes(), count as u32)?;
    }
    if count == 0 {
        return Err(invalid("The domain list is empty"));
    }
    Ok(count)
}
/// Parse a hostname or an HTTP(S) URL. Scheme, user info, path and port
/// are query input only. An exact query never removes a real subdomain.
pub fn normalize(input: &str, exact: bool) -> Result<Cow<'_, str>> {
    let s = input.trim();
    if s.len() > 8192 {
        return Err(invalid("Query exceeds 8192 bytes"));
    }
    let s = if s
        .get(..8)
        .is_some_and(|t| t.eq_ignore_ascii_case("https://"))
    {
        &s[8..]
    } else if s
        .get(..7)
        .is_some_and(|t| t.eq_ignore_ascii_case("http://"))
    {
        &s[7..]
    } else if s.contains("://") {
        return Err(invalid("Only HTTP and HTTPS URLs are supported"));
    } else {
        s.strip_prefix("//").unwrap_or(s)
    };
    let authority = s.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = if let Some((h, port)) = host.rsplit_once(':') {
        port.parse::<u16>()
            .map_err(|_| invalid("Invalid URL port"))?;
        h
    } else {
        host
    };
    let name = if exact {
        host.strip_suffix('.').unwrap_or(host)
    } else {
        host
    };
    let name = if name.as_bytes().iter().any(u8::is_ascii_uppercase) {
        Cow::Owned(name.to_ascii_lowercase())
    } else {
        Cow::Borrowed(name)
    };
    if !ascii_name(name.as_bytes()) {
        return Err(invalid("Use an ASCII domain or a domain fragment"));
    }
    Ok(name)
}
