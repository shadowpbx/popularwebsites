use domain_search::{Packed, Result};
use std::collections::BinaryHeap;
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
    let mut best = BinaryHeap::<(u32, Vec<u8>)>::new();
    let mut results = Vec::new();
    let mut record = |k: &[u8], r: u32| {
        if order == Order::Alphabetical {
            results.push((r, k.to_vec()));
            return results.len() < limit;
        }
        if best.len() < limit {
            best.push((r, k.to_vec()));
        } else if let Some(mut worst) = best.peek_mut() {
            if worst.0 > r {
                *worst = (r, k.to_vec());
            }
        }
        true
    };
    if contains {
        p.walk(|k, r| !q.is_empty() && !k.windows(q.len()).any(|s| s == q) || record(k, r));
    } else {
        p.prefix(
            q,
            if order == Order::Alphabetical {
                limit
            } else {
                usize::MAX
            },
            |k, r| {
                record(k, r);
            },
        );
    }
    if order == Order::Popularity {
        results = best.into_sorted_vec();
    }
    for (r, k) in &results {
        writeln!(out, "{r}\t{}", name(k))?;
    }
    Ok(!results.is_empty())
}
fn name(bytes: &[u8]) -> &str {
    std::str::from_utf8(bytes).expect("validated domain")
}
