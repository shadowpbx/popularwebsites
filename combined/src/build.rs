//! Offline encoder. No training data, models or source CSVs are needed for a search.
mod codes;
mod vocabulary;
use crate::{format::*, source::Entry};
use codes::{book, Code, Writer};
use std::{collections::HashMap, io};
use vocabulary::Vocabulary;

pub const STRIDE: usize = 96;
pub const ENDS: usize = 4600;
pub const TOKENS: usize = 5300;

struct Row<'a> {
    body: &'a [u8],
    keep: usize,
    split: usize,
    prev: usize,
    suffix: usize,
    signals: Signals,
    meta: usize,
}

fn common(a: &[u8], b: &[u8], first: bool) -> usize {
    let n = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    if first {
        n.min(PREFIX)
    } else {
        n
    }
}

fn prepare<'a>(data: &[Entry<'a>], stride: usize, limit: usize) -> (Vec<Row<'a>>, Vec<&'a [u8]>) {
    let mut counts = HashMap::<&[u8], usize>::new();
    let mut last = &[][..];
    for (i, &(key, _)) in data.iter().enumerate() {
        let name = key.as_bytes();
        let keep = common(name, last, i % stride == 0);
        for j in keep..name.len() {
            if name[j] == b'.' {
                *counts.entry(&name[j..]).or_default() += 1;
            }
        }
        last = name;
    }
    let mut top: Vec<_> = counts.into_iter().filter(|(_, n)| *n >= 3).collect();
    top.sort_unstable_by_key(|&(end, n)| (std::cmp::Reverse((end.len() - 1) * (n - 2)), end));
    let mut endings = vec![&[][..]];
    endings.extend(top.iter().take(limit - 1).map(|e| e.0));
    let pos: HashMap<_, _> = endings
        .iter()
        .copied()
        .enumerate()
        .map(|(i, e)| (e, i))
        .collect();
    let mut rows = Vec::with_capacity(data.len());
    last = &[];
    let mut prev = 0;
    for (i, &(key, signals)) in data.iter().enumerate() {
        let name = key.as_bytes();
        let first = i % stride == 0;
        let keep = common(name, last, first);
        let split = if first {
            0
        } else {
            last.get(keep).map_or(0, |&b| ORD[b as usize] as usize)
        };
        let suffix = (keep..name.len())
            .filter(|&j| name[j] == b'.')
            .find_map(|j| pos.get(&name[j..]))
            .copied()
            .unwrap_or(0);
        let body = &name[keep..name.len() - endings[suffix].len()];
        rows.push(Row {
            body,
            keep,
            split,
            prev: if first { 0 } else { prev },
            suffix,
            signals,
            meta: meta_context(name),
        });
        prev = (keep + 1).min(CONTEXTS - 1);
        last = name;
    }
    (rows, endings)
}
type Books = Vec<Vec<Code>>;
fn symbols(r: &Row<'_>, parts: &[usize], mut send: impl FnMut(usize, usize)) {
    let rank = r.signals.tranco;
    let hi = if rank != 0 {
        1 + ((rank - 1) >> LOW)
    } else if r.signals.parent != 0 {
        LAST_RANK_GROUP + r.signals.parent as u32
    } else {
        0
    };

    send(SHAPE + r.prev, r.keep * 256 + parts.len());
    send(END, r.suffix);
    if let Some((&first, more)) = parts.split_first() {
        let offset = usize::from(more.is_empty()) * LETTERS;
        send(GAP + offset + r.split, ORD[r.body[0] as usize] as usize);
        send(LEAD + offset + ORD[r.body[0] as usize] as usize, first);
        for (j, &id) in more.iter().enumerate() {
            send(INNER + usize::from(j + 1 == more.len()), id);
        }
    }
    send(INFO + r.meta, ((hi << 3) | r.signals.band as u32) as usize);
}
fn parse(
    v: &Vocabulary,
    rows: &[Row<'_>],
    price: &[u32],
    model: Option<&Books>,
    mut visit: impl FnMut(&Row<'_>, &[usize]),
) {
    let mut parts = Vec::new();
    let mut path = Path::new();
    for r in rows {
        if let Some(model) = model {
            path.choose(r, v, model, &mut parts);
        } else {
            v.split(r.body, price, &mut parts);
        }
        visit(r, &parts);
    }
}

// Evaluate alternate fragment counts. A slightly cheaper fragment can
// require a more expensive row description or first-letter transition.
struct Path {
    costs: Vec<u32>,
    picks: Vec<u16>,
}
impl Path {
    fn new() -> Self {
        Self {
            costs: vec![0; 65536],
            picks: vec![0; 65536],
        }
    }
    fn choose(&mut self, r: &Row<'_>, v: &Vocabulary, model: &Books, parts: &mut Vec<usize>) {
        parts.clear();
        let end = r.body.len();
        if end == 0 {
            return;
        }
        let letter = ORD[r.body[0] as usize] as usize;
        let bits = |table: usize, symbol: usize| {
            let n = model[table][symbol].len;
            if n == 0 {
                22
            } else {
                u32::from(n)
            }
        };
        const INF: u32 = 1 << 26;
        self.costs[end * 256] = 0;
        for i in (0..end).rev() {
            let slot = i * 256;
            self.costs[slot..=slot + end - i].fill(INF);
            v.matches(&r.body[i..], |id, len| {
                let last = usize::from(i + len == end);
                let cost = if i == 0 {
                    bits(GAP + last * LETTERS + r.split, letter)
                        + bits(LEAD + last * LETTERS + letter, id)
                } else {
                    bits(INNER + last, id)
                };
                let after = (i + len) * 256;
                for n in 0..=end - i - len {
                    let price = self.costs[after + n] + cost;
                    let here = slot + n + 1;
                    if price < self.costs[here] {
                        self.costs[here] = price;
                        self.picks[here] = id as u16;
                    }
                }
            });
        }
        let n = (1..=end)
            .min_by_key(|&m| self.costs[m] + bits(SHAPE + r.prev, r.keep * 256 + m))
            .unwrap();
        let mut pos = 0;
        for left in (1..=n).rev() {
            let id = self.picks[pos * 256 + left] as usize;
            parts.push(id);
            pos += width(v.text[id]);
        }
    }
}

pub fn encode(
    data: &[Entry<'_>],
    stride: usize,
    end_limit: usize,
    token_limit: usize,
) -> io::Result<Vec<u8>> {
    if data.is_empty()
        || data.len() > MAX_ROWS
        || !(1..=255).contains(&stride)
        || !(1..=MAX_ENDS).contains(&end_limit)
        || !(LETTERS..=MAX_TOKENS).contains(&token_limit)
        || data.windows(2).any(|w| w[0].0 >= w[1].0)
        || data.iter().any(|(name, s)| {
            !valid_host(name.as_bytes())
                || s.tranco > MAX_RANK
                || s.band > 7
                || s.parent > 3
                || (s.parent != 0 && s.tranco != 0)
                || (s.tranco == 0 && s.band == 0)
        })
    {
        return Err(bad("Invalid encoder input"));
    }
    let ranked = data.iter().filter(|e| e.1.tranco != 0).count();
    let (rows, endings) = prepare(data, stride, end_limit);
    let (vocab, prices) = vocabulary::train(&rows, token_limit);
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&(rows.len() as u32).to_le_bytes());
    out.extend_from_slice(&(ranked as u32).to_le_bytes());
    out.push(stride as u8);
    out.extend_from_slice(&(endings.len() as u16).to_le_bytes());
    for text in &endings {
        out.push(text.len() as u8);
        out.extend_from_slice(text);
    }
    out.extend_from_slice(&(vocab.text.len() as u16).to_le_bytes());
    for &t in &vocab.text {
        let n = width(t);
        out.push(n as u8);
        out.extend_from_slice(&t.to_le_bytes()[..n]);
    }
    let mut model = None;
    let header = out.len();
    let mut stream = Writer::default();
    for pass in 0..=3 {
        let mut freq: Vec<_> = (0..BOOKS)
            .map(|b| vec![0u32; size_of_book(b, endings.len(), vocab.text.len())])
            .collect();
        // A pass chooses the parse from the preceding pass. Freeze that choice
        // while measuring the final codes and writing this exact stream.
        parse(&vocab, &rows, &prices, model.as_ref(), |r, parts| {
            symbols(r, parts, |b, x| freq[b][x] += 1);
        });
        out.truncate(header);
        let books = freq
            .iter()
            .enumerate()
            .map(|(i, f)| book(f, &mut out, sparse(i), depth(i)))
            .collect::<io::Result<Books>>()?;
        let mut cost = [0usize; 6];
        for (i, counts) in freq.iter().enumerate() {
            let class = match i {
                INFO..SHAPE => 0,
                SHAPE..END => 1,
                END..INNER => 2,
                INNER..GAP => 3,
                GAP..LEAD => 4,
                _ => 5,
            };
            for (count, code) in counts.iter().zip(&books[i]) {
                cost[class] += *count as usize * code.len as usize;
            }
        }
        cost[0] += ranked * LOW as usize;
        eprintln!(
            "Pass {pass}, estimated {} bytes ({} header, {:?} component bytes)",
            out.len() + cost.iter().sum::<usize>().div_ceil(8) + 12,
            out.len(),
            cost.map(|n| n / 8)
        );
        if pass == 3 {
            parse(&vocab, &rows, &prices, model.as_ref(), |r, parts| {
                symbols(r, parts, |b, x| stream.send(books[b][x]));
                if r.signals.tranco != 0 {
                    stream.put((r.signals.tranco - 1) & ((1 << LOW) - 1), LOW);
                }
            });
            break;
        }
        model = Some(books);
    }
    out.extend(stream.finish());
    out.extend_from_slice(&checksum(&out).to_le_bytes());
    Ok(out)
}
