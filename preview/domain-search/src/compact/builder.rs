//! Bound peak memory by sorting small runs, then streaming their merge.
//! The temporary row file lets each training pass reuse the same buffers.
use super::{bucket, encode, put_len, width, Writer, GROUPS};
use crate::{input::read_source, invalid, Checksum, Result, MAX_KEY};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

// A lookup decodes at most seven rows in the selected block.
const STRIDE: usize = 7;
const TOKEN_LIMIT: usize = 6144;
const RUN_BYTES: usize = 1_000_000;
const RUN_ROWS: usize = 64_000;

fn key(buf: &[u8], start: u32) -> &[u8] {
    let i = start as usize;
    &buf[i + 1..i + 1 + buf[i] as usize]
}

fn spill(
    dir: &Path,
    runs: &mut Vec<PathBuf>,
    names: &mut Vec<u8>,
    items: &mut Vec<(u32, u32)>,
) -> Result<()> {
    items.sort_unstable_by(|a, b| key(names, a.0).cmp(key(names, b.0)));
    let path = dir.join(format!("run-{}", runs.len()));
    let mut out = BufWriter::new(File::create_new(&path)?);
    for &(start, rank) in items.iter() {
        let k = key(names, start);
        out.write_all(&[k.len() as u8])?;
        out.write_all(k)?;
        out.write_all(&rank.to_le_bytes())?;
    }
    out.flush()?;
    runs.push(path);
    names.clear();
    items.clear();
    Ok(())
}

fn sorted_runs(source: &Path, dir: &Path) -> Result<(usize, Vec<PathBuf>)> {
    let mut runs = Vec::new();
    let mut names = Vec::with_capacity(RUN_BYTES);
    let mut items = Vec::with_capacity(RUN_ROWS);
    let n = read_source(source, |name, rank| {
        if names.len() + 1 + name.len() > RUN_BYTES || items.len() == RUN_ROWS {
            spill(dir, &mut runs, &mut names, &mut items)?;
        }
        items.push((names.len() as u32, rank));
        names.push(name.len() as u8);
        names.extend_from_slice(name);
        Ok(())
    })?;
    spill(dir, &mut runs, &mut names, &mut items)?;
    Ok((n, runs))
}

fn next(file: &mut BufReader<File>, name: &mut Vec<u8>) -> Result<Option<u32>> {
    let mut len = [0u8];
    if file.read(&mut len)? == 0 {
        return Ok(None);
    }
    name.resize(len[0] as usize, 0);
    file.read_exact(name)?;
    let mut bytes = [0; 4];
    file.read_exact(&mut bytes)?;
    Ok(Some(u32::from_le_bytes(bytes)))
}

struct Rows {
    file: PathBuf,
    count: usize,
    suffixes: Vec<Vec<u8>>,
    groups: Vec<u32>,
}
impl Rows {
    fn merge(dir: &Path, count: usize, runs: Vec<PathBuf>) -> Result<Self> {
        let mut inputs = Vec::new();
        let mut queue = BinaryHeap::new();
        for (id, path) in runs.iter().enumerate() {
            let mut reader = BufReader::with_capacity(4096, File::open(path)?);
            let mut name = Vec::with_capacity(MAX_KEY);
            if let Some(rank) = next(&mut reader, &mut name)? {
                queue.push(Reverse((name, rank, id)));
            }
            inputs.push(reader);
        }
        let file = dir.join("rows");
        let mut out = BufWriter::new(File::create_new(&file)?);
        let mut suffixes = Vec::new();
        let mut ids = HashMap::<Vec<u8>, u16>::new();
        let mut groups = vec![0u32; GROUPS];
        let mut prev = Vec::<u8>::with_capacity(MAX_KEY);
        let mut prev_base_len = 0;
        let mut written = 0;
        while let Some(Reverse((mut name, rank, id))) = queue.pop() {
            if name == prev {
                return Err(invalid(format!("Duplicate domain at rank {rank}")));
            }
            let group = bucket(&name).ok_or_else(|| invalid("Invalid domain"))?;
            let tail = name.get(3..).unwrap_or_default();
            let (base, end) =
                tail.split_at(tail.iter().position(|&ch| ch == b'.').unwrap_or(tail.len()));
            let suffix = if let Some(&sid) = ids.get(end) {
                sid
            } else {
                if suffixes.len() >= 8192 {
                    return Err(invalid("More than 8192 distinct domain suffixes"));
                }
                let sid = suffixes.len() as u16;
                suffixes.push(end.to_vec());
                ids.insert(end.to_vec(), sid);
                sid
            };
            // The first key of a block may share only the bytes saved in the
            // directory, so loading a block never depends on a previous one.
            let same = if groups[group] == 0 {
                0
            } else {
                let old = &prev[3..3 + prev_base_len];
                let common = base.iter().zip(old).take_while(|(x, y)| x == y).count();
                if (groups[group] as usize).is_multiple_of(STRIDE) {
                    common.min(5)
                } else {
                    common
                }
            };
            groups[group] += 1;
            prev_base_len = base.len();
            let body = &base[same..];
            out.write_all(&[same as u8, body.len() as u8])?;
            out.write_all(&suffix.to_le_bytes())?;
            out.write_all(&rank.to_le_bytes())?;
            out.write_all(body)?;
            written += 1;
            std::mem::swap(&mut name, &mut prev);
            if let Some(r) = next(&mut inputs[id], &mut name)? {
                queue.push(Reverse((name, r, id)));
            }
        }
        out.flush()?;
        drop(inputs);
        for path in runs {
            fs::remove_file(path)?;
        }
        if written != count {
            return Err(invalid("Incomplete sort"));
        }
        Ok(Self {
            file,
            count,
            suffixes,
            groups,
        })
    }

    fn each(&self, mut visit: impl FnMut(usize, &[u8], usize, u32) -> Result<()>) -> Result<()> {
        let mut reader = BufReader::with_capacity(32 * 1024, File::open(&self.file)?);
        let mut header = [0; 8];
        let mut bytes = [0; 255];
        for _ in 0..self.count {
            reader.read_exact(&mut header)?;
            let body = &mut bytes[..header[1] as usize];
            reader.read_exact(body)?;
            let suffix = u16::from_le_bytes(header[2..4].try_into().unwrap()) as usize;
            let rank = u32::from_le_bytes(header[4..8].try_into().unwrap());
            visit(header[0] as usize, body, suffix, rank)?;
        }
        Ok(())
    }
}
fn segment(bytes: &[u8], vocab: &HashMap<u64, usize>, prices: &[u32], out: &mut Vec<usize>) {
    let mut cost = [0; 256];
    let mut choice = [(0usize, 0usize); 256];
    for i in (0..bytes.len()).rev() {
        let mut best = u32::MAX;
        let mut x = 0u64;
        for (j, &b) in bytes[i..].iter().take(8).enumerate() {
            x |= (b as u64) << (8 * j);
            if let Some(&id) = vocab.get(&x) {
                let price = prices[id] + cost[i + j + 1];
                if price < best {
                    best = price;
                    choice[i] = (id, j + 1);
                }
            }
        }
        assert!(best < u32::MAX);
        cost[i] = best;
    }
    out.clear();
    let mut i = 0;
    while i < bytes.len() {
        let (sym, len) = choice[i];
        out.push(sym);
        i += len;
    }
}
// Learn repeated fragments up to eight bytes, then use dynamic programming
// to split each changed portion into a low-cost sequence of tokens.
struct Dictionary {
    tokens: Vec<u64>,
    vocab: HashMap<u64, usize>,
    prices: Vec<u32>,
}

fn train(rows: &Rows, limit: usize) -> Result<Dictionary> {
    // Keep single characters unconditionally. Prune infrequent longer
    // fragments as the candidate table fills. Exact counts for the final
    // codebook are collected in a separate pass.
    let mut counts = HashMap::<u64, u32>::with_capacity(105_000);
    rows.each(|_, body, _, _| {
        if counts.len() >= 100_000 {
            let mut cutoff = 2;
            while counts.len() > 80_000 {
                counts.retain(|&x, n| width(x) == 1 || *n >= cutoff);
                cutoff *= 2;
            }
        }
        for pos in 0..body.len() {
            let mut x = 0;
            for (j, &b) in body[pos..].iter().take(8).enumerate() {
                x |= (b as u64) << (j * 8);
                *counts.entry(x).or_default() += 1;
            }
        }
        Ok(())
    })?;
    let mut words: Vec<(u64, u32)> = counts
        .into_iter()
        .filter(|&(x, n)| n >= 18 || width(x) == 1)
        .collect();
    let score = |(x, n): (u64, u32)| {
        if width(x) == 1 {
            u64::MAX
        } else {
            (n as u64) * (width(x) as u64 - 1)
        }
    };
    words.sort_unstable_by_key(|&r| (Reverse(score(r)), r.0));
    words.truncate(limit * 5);
    let mut seg = Vec::new();
    for (pass, target) in [limit * 3, limit * 2, limit, limit].into_iter().enumerate() {
        let vocab = words
            .iter()
            .enumerate()
            .map(|(id, &(x, _))| (x, id))
            .collect();
        let base = if pass == 0 {
            4_000_000.0
        } else {
            words.iter().map(|r| r.1 as f64).sum()
        };
        let prices: Vec<_> = words
            .iter()
            .map(|&(x, n)| {
                let val = (base / (n as f64 + 0.05)).log2();
                let val = if pass == 0 && width(x) > 1 {
                    val.min(3.8 * width(x) as f64)
                } else {
                    val
                };
                (val * 256.0).round() as u32
            })
            .collect();
        let mut used = vec![0; words.len()];
        rows.each(|_, body, _, _| {
            segment(body, &vocab, &prices, &mut seg);
            for &id in &seg {
                used[id] += 1;
            }
            Ok(())
        })?;
        for (pair, n) in words.iter_mut().zip(used) {
            pair.1 = n;
        }
        words.sort_unstable_by_key(|&r| (Reverse(score(r)), r.0));
        words.retain(|r| r.1 != 0 || width(r.0) == 1);
        words.truncate(target);
    }
    let vocab = words
        .iter()
        .enumerate()
        .map(|(id, &(x, _))| (x, id))
        .collect();
    let total = words.iter().map(|r| r.1 as f64).sum::<f64>();
    let prices: Vec<_> = words
        .iter()
        .map(|&(_, n)| ((total / (n as f64 + 0.05)).log2() * 256.0).round() as u32)
        .collect();
    Ok(Dictionary {
        tokens: words.into_iter().map(|r| r.0).collect(),
        vocab,
        prices,
    })
}

pub(crate) fn encode_index(source: &Path, dir: &Path, dest: &Path) -> Result<usize> {
    let (count, runs) = sorted_runs(source, dir)?;
    let rows = Rows::merge(dir, count, runs)?;
    let Dictionary {
        tokens,
        vocab,
        prices,
    } = train(&rows, TOKEN_LIMIT)?;
    let mut shapes = vec![0u32; 65536];
    let mut freq = vec![0; tokens.len()];
    let mut ext = vec![0; rows.suffixes.len()];
    let mut parts = Vec::new();
    rows.each(|same, body, suffix, _| {
        segment(body, &vocab, &prices, &mut parts);
        shapes[same * 256 + parts.len()] += 1;
        ext[suffix] += 1;
        for &id in &parts {
            freq[id] += 1;
        }
        Ok(())
    })?;
    let mut buf = b"DIX3".to_vec();
    buf.extend((rows.count as u32).to_le_bytes());
    buf.push(STRIDE as u8);
    put_len(&mut buf, rows.suffixes.len());
    for e in &rows.suffixes {
        buf.push(e.len() as u8);
        buf.extend(e);
    }
    put_len(&mut buf, tokens.len());
    for &tok in &tokens {
        let n = width(tok);
        buf.push(n as u8);
        buf.extend(&tok.to_le_bytes()[..n]);
    }
    let shape_codes = encode(&shapes, &mut buf, true)?;
    let suffix_codes = encode(&ext, &mut buf, false)?;
    let token_codes = encode(&freq, &mut buf, false)?;
    // Compress runs of empty buckets.
    let mut zero = 0;
    for &c in &rows.groups {
        if c == 0 {
            zero += 1;
            continue;
        }
        if zero > 0 {
            put_len(&mut buf, (zero << 1) - 1);
            zero = 0;
        }
        put_len(&mut buf, ((c as usize) - 1) << 1);
    }
    if zero > 0 {
        put_len(&mut buf, (zero << 1) - 1);
    }

    // One contiguous sequence of blocks starting at group zero, bit zero.
    buf.extend_from_slice(&[1, 0, 0, 0, 0, 0, 0]);
    let mut out = BufWriter::new(File::create_new(dest)?);
    let mut crc = Checksum::new();
    out.write_all(&buf)?;
    crc.update(&buf);
    let mut writer = Writer::default();
    rows.each(|same, body, suffix, rank| {
        segment(body, &vocab, &prices, &mut parts);
        let sc = shape_codes[same * 256 + parts.len()];
        let ec = suffix_codes[suffix];
        writer.put(sc.val, sc.len);
        writer.put(ec.val, ec.len);
        for &id in &parts {
            let c = token_codes[id];
            writer.put(c.val, c.len);
        }
        writer.put(rank, 20);
        if writer.bytes.len() >= 32768 {
            out.write_all(&writer.bytes)?;
            crc.update(&writer.bytes);
            writer.bytes.clear();
        }
        Ok(())
    })?;
    if writer.bits > 0 {
        writer.bytes.push(writer.acc as u8);
    }
    writer.bytes.extend([0; 8]);
    out.write_all(&writer.bytes)?;
    crc.update(&writer.bytes);
    out.write_all(&crc.finish())?;
    out.flush()?;
    out.get_ref().sync_all()?;
    Ok(count)
}
