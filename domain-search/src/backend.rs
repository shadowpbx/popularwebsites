use domain_search::{Packed, Result};
use std::io::Write;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    Alphabetical,
    Popularity,
}

pub(crate) fn rank(p: &Packed<'_>, r: u32, out: &mut impl Write) -> Result<bool> {
    let Some(k) = p.at_rank(r) else {
        return Ok(false);
    };
    writeln!(out, "{r}\t{}", name(&k))?;

    Ok(true)
}
pub(crate) fn list(
    p: &Packed<'_>,
    q: &[u8],
    contains: bool,
    order: Order,
    limit: usize,
    out: &mut impl Write,
) -> Result<bool> {
    if q.is_empty() && order == Order::Popularity {
        for n in 1..=limit.min(p.len()) {
            rank(p, n as u32, out)?;
        }
        return Ok(!p.is_empty());
    }
    let results = if order == Order::Popularity {
        p.best(q, contains, limit)
    } else {
        let mut results = Vec::new();
        if contains {
            p.containing(q, |k, r| {
                results.push((r, k.to_vec()));
                results.len() < limit
            });
        } else {
            p.prefix(q, limit, |k, r| results.push((r, k.to_vec())));
        }
        results
    };
    for (r, k) in &results {
        writeln!(out, "{r}\t{}", name(k))?;
    }
    Ok(!results.is_empty())
}
fn name(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("validated domain")
}
