# Tranco autocomplete for a search bar

**Use [domains.html](../../domains.html) to try it.** For integration, use the [Rust library](../../domain-search/src/compact.rs) or copy [domains.wasm](../../domains.wasm) and [top-1m.idx](../../top-1m.idx) together. The portable pair totals 5,912,304 bytes. The page already embeds both.

The search uses only the original [Tranco 797ZX snapshot](../README.md#data-and-attribution). All 1,000,000 names, subdomains and ranks are intact. The source CSV and live network access are unnecessary for queries. No CrUX index or external autocomplete service is involved.

## How suggestions work

In **Starts with**, type a bare hostname. Up to five suggestions appear immediately. Click, tap, or use ↑ and ↓ followed by Enter to fill the field and check that exact domain. Escape closes the list and keeps your text. Press it again to clear the field. Editing a completion resumes prefix search. Selecting a suggestion never navigates. Opening a result link is a separate action.

| Typed text | First suggestion | Reason |
| --- | --- | --- |
| `goo` | `google.com`, rank 1 | The most popular match. The rarer `goo.gl` falls outside the three leading candidates. |
| `amazon` | `amazon.com`, rank 30 | The complete label matches. The results table still lists `amazonaws.com`, rank 3, first in popularity order. |
| `fb` | `fb.com`, rank 711 | A complete label wins over `fbcdn.net`, rank 7. |
| `google.com.hk` | `google.com.hk`, rank 612 | A complete hostname wins over longer matches. |

Tranco includes API, CDN and other service domains. Rank alone cannot tell us what a person intends to visit. The shortlist uses a small, deterministic adjustment.

1. Keep only names that start with the typed text, ignoring ASCII case. Each result must exist in the snapshot.
2. Put the exact hostname first, even if its rank would otherwise put it outside the shortlist.
3. If there is no exact match and the input has at least two characters and no dot, check the three highest-ranked candidates. Move the first one whose next character is a dot to the front. This checks a complete first label and treats all extensions equally.
4. Keep the remaining candidates in ascending Tranco rank. The same three candidates are considered even for a one-result request.

The full table keeps its selected sort order and exact match count. Explicit wildcards, URLs, rank lookups and other search modes bypass autocomplete. No edit distance, history or synthesized domains are used. The three-candidate rule is a design choice. The examples check its behavior, with no claim that it predicts everyone's preferences.

## Native Rust

Keep the snapshot alive and open the index once per application. The type returned by `compact()` borrows the snapshot. Each pair contains the original rank and the ASCII hostname bytes.

```rust
use std::path::Path;

fn main() -> std::io::Result<()> {
    let snapshot = domain_search::load(Path::new("top-1m.idx"))?;
    let index = snapshot.compact()?;
    for (rank, name) in index.suggest("amazon", 5) {
        println!("{rank}\t{}", String::from_utf8(name).unwrap());
    }
    Ok(())
}
```

For a command-line check run `./domains --limit 5 --suggest amazon`. At the interactive prompt try `:suggest amazon`. For one keystroke per call, the library avoids process startup and text parsing. See the [CLI entry point](../../domain-search/src/main.rs) and [working Rust benchmark](suggest.rs).

## WebAssembly host interface

The [module](../../domains.wasm) has no host imports. Use one instance per loaded database and serialize calls on it. The [browser adapter](../../domain-search/web/src/lib.rs) implements the exports. The [page template](../../domain-search/web/page.html) shows the worker and keyboard handling.

1. Instantiate the module. Call `allocate(indexByteLength)`, reject zero, then copy the raw `top-1m.idx` bytes into exported `memory` at the returned byte offset.
2. Call `open_index()` once. Zero means failure. This snapshot returns `1000000`. Use a fresh memory view after allocations, since WebAssembly can grow its buffer.
3. For each edit, encode the bare hostname prefix as UTF-8. Copy at most 8,192 bytes to `query_buffer()`. Call `suggest(byteLength, 5)`. The result is a byte count. The supported limit is 1–100. Invalid input, an empty prefix or no hits returns zero.
4. Read that many bytes at `response_buffer()` before the next call. Decode as UTF-8, split rows at newlines and split each row at its tab. There is no header, rank renumbering or NUL terminator.
5. Render the names as text. Discard responses from older inputs. Keep the full search separate if the user wants to browse more results. The demo sends suggestions immediately and waits 65 ms before refreshing the full table when typing.

For `suggest` with `amazon` and a limit of 2, the response is 30 followed by `amazon.com`, then 3 followed by `amazonaws.com`, separated as shown below.

```text
30	amazon.com
3	amazonaws.com
```

The original `query(length, mode, alphabetical, offset, afterRank, limit)` export still supports prefix, exact, contains and rank modes numbered 0–3 respectively. Its response includes the total, effective mode and normalized query in a header row. Use `suggest` when only the shortlist is needed.

## Performance and verification

The original Tranco exact search already returns the rank as soon as it finds a match. The [CrUX Rust experiment](../c-vs-rust.md) addressed a different lookup path. For Tranco we kept the nine-name DIX3 blocks, packed the lookup tables more tightly and cached pointers for the first 8,192 ranks. Up to three typed characters identify whole buckets. Membership can be checked by block number before decoding a name. The reader falls back to a broader search if the cache cannot fill the requested page.

| Measurement | Before | Autocomplete |
| --- | ---: | ---: |
| Searchable database | 5,782,309 B | 5,782,309 B |
| Database and lookup tables | 7,271,353 B | 6,903,263 B |
| WebAssembly linear memory | 7.73 MB | 7.41 MB |
| Native peak RAM, median during `--bench` | 7.98 MB | 7.73 MB |
| Open and validate | 55.91 ms | 49.60 ms |
| One exact lookup per CSV rank | 189.80 ns | 186.43 ns |
| Shuffled native hit | 277 ns | 249 ns |
| Generated native miss | 217 ns | 149 ns |
| Native `a*`, most popular 10 | 1,201.970 µs | 5.498 µs |
| Native `go*`, most popular 10 | 113.977 µs | 5.830 µs |
| Native `goo*`, most popular 10 | 20.209 µs | 5.865 µs |
| Native `google.com` with pipe I/O | 2.583 µs | 2.604 µs |

**Autocomplete latency** depends on where the timer stops. The following timings use successive prefixes of 14 hostnames listed in [suggest.rs](suggest.rs). They describe a small, repeatable workload on one desktop.

| Path | Median | Timed work |
| --- | ---: | --- |
| [Native Rust](suggestions.csv) | 4.14 µs | `Packed::suggest` returns up to five ranked names |
| [Chromium WebAssembly](wasm.csv) | 2.48 µs | Input copy, `suggest` call and formatting up to five output rows |
| [Chromium page](chromium.csv) | 0.5 ms | Simulated input event through worker response and list update, before screen painting |

Tests used Linux x86-64, an Intel Core i7-13700K, Rust 1.98.1 and headless Chromium 162.0.8250.0 with networking isolated. The two API tests used three warm-up batches followed by eleven timed batches of 9,216 calls. The browser page test timed 144 successive prefixes per batch, five batches after 24 warm-ups. A DOM observer stopped the timer when the new options were available. Median batch p95 was 0.7 ms. Browser scheduling and painting can affect perceived latency.

The native comparisons used CPU 2 and alternated build order. [Warm samples](warm.csv) and [the million-name pass](million.csv) use medians of eleven averages. [Interactive queries](pipes.csv) use medians of five run medians through pipes with the process already open. The drivers live in [preview/benchmarks](../../preview/benchmarks/README.md). The baseline is the root executable and source at commit `03f9ddb385930d2e51e39c024a89ef3651d9407b`. All runs used the same root index. Small differences, especially on repeated exact lookups, can fall within normal timing variation.

One MB is 1,000,000 bytes. Native verification and export passed under a 9,999,999-byte process address-space limit. Chromium verified both `query` in exact mode and `suggest` with a limit of one against all million CSV rows. WebAssembly memory stayed at 7,405,568 bytes. The browser, DOM, worker and test input buffers take additional memory.

### Reproduce the native suggestion benchmark

From the repository root with the musl target installed, run the following on Linux. Choose an available CPU for `taskset`.

```sh
mkdir -p .tmp
export TMPDIR="$PWD/.tmp"
target=x86_64-unknown-linux-musl
cargo build --manifest-path domain-search/Cargo.toml --lib --offline --locked \
  --release --target "$target" --target-dir .tmp/tranco-target
rustc -O --edition=2021 -C codegen-units=1 -C panic=abort -C lto=fat -C strip=symbols \
  --target "$target" --extern domain_search=".tmp/tranco-target/$target/release/libdomain_search.rlib" \
  docs/tranco/suggest.rs -o .tmp/suggest
taskset -c 2 prlimit --as=9999999 -- .tmp/suggest
```

See [build and verify](../README.md#build-and-verify) for native, WebAssembly, CSV, index rebuild and source release checks.
