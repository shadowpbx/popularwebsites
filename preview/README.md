# Offline domain search preview

This directory is separate from [the published release](https://github.com/shadowpbx/popularwebsites/tree/fa5ee88691b9d56b10570d72a7fce5bbee921f6c). Both options retain all one million domains and popularity ranks in [Tranco list 797ZX](https://tranco-list.eu/list/797ZX), dated 29 December 2026. No websites are contacted during search.

## Try the preview

Open [Fast preview](domains.html) for seven-name blocks or [Compact](domains-compact.html) for the original nine-name index. Both pages work independently. Use [Autocomplete](../domains.html) for Tranco suggestions.

Choose [**Combined**](../combined/domains.html) in either preview's header to search 1,613,937 names from Tranco and Google CrUX. Try `ama` or `docs`. The [Rust benchmarks](../docs/combined/README.md#speed) measure how quickly suggestions appear. To switch offline, keep `preview/` and `combined/` beside the main `domains.html`.

For alphabetical domain search, choose **Google CrUX search** below the heading on the Fast preview page. The [CrUX page](../google-crux/domains.html) uses a separate database of 986,818 names from Google’s November 2026 Chrome UX Report. Keep `google-crux/` beside `preview/` for this link. The [CrUX folder](../google-crux/README.md) also works independently.

For native Linux x86-64 search, the only required files are `domains` and one index. Keep `domains` running to avoid loading the list on every query. From this folder, run one of these commands.

```sh
./domains
./domains --index compact.idx
```

Try `google.com`, `goo*`, `*pedia*`, `#25`, and `:stats`. Enter `:quit` to leave. See the [Rust project guide](domain-search/README.md) for options, rebuilding and tests.

The default `top-1m.idx` uses seven names per block. `compact.idx` links to the original nine-record index. The `top-1m.csv` link points to the original data for verification. If moving this preview, copy the targets of the links or supply the corresponding files yourself. Both standalone HTML files work without these links.

## Historical measurements

The published column refers to the earlier release linked above. The updated root page now includes autocomplete and uses 7.41 MB of WebAssembly memory. See the [current comparison](../docs/tranco/README.md).

| Metric | Published | Preview with original index | Preview default |
| --- | ---: | ---: | ---: |
| Block size | 9 | 9 | 7 |
| Index bytes | 5,782,309 | 5,782,309 | 5,787,321 |
| Executable plus index, bytes | 6,426,109 | 6,397,333 | 6,402,345 |
| Search data in RAM | 7.27 MB | 6.90 MB | 7.10 MB |
| Peak native RAM during `--bench` | 7.98 MB | 7.73 MB | 7.93 MB |
| Open and validate | 56.12 ms | 49.90 ms | 50.40 ms |
| Exact hit, all 1M in rank order | 203.77 ns | 193.92 ns | 187.23 ns |
| Exact hit, shuffled sample | 231 ns | 235 ns | 220 ns |
| Exact miss, synthetic | 217 ns | 148 ns | 133 ns |
| Short alphabetical prefix, up to 10 | 173 ns | 162 ns | 164 ns |
| CLI `google.com`, including pipes | 2.51 µs | 2.58 µs | 2.58 µs |
| CLI `goo*`, top 10 | 20.07 µs | 13.15 µs | 12.58 µs |
| CLI `a*`, top 10 | 1.20 ms | 0.058 ms | 0.055 ms |
| CLI `*pedia*`, top 10 | 34.18 ms | 1.23 ms | 1.13 ms |
| CLI `*qzxq*`, no matches | 33.72 ms | 24.87 ms | 24.99 ms |
| CLI `*no-such-domain-here-12345*`, no matches | 17.78 ms | 4.93 ms | 4.54 ms |
| CLI `#999999` | 5.34 ms | 5.10 ms | 5.14 ms |
| Browser engine memory | 7.73 MB | 7.41 MB | 7.54 MB |
| Browser engine `*pedia*`, all 662 counted | 39.6 ms | 25.5 ms | 25.0 ms |

The default trades 5,012 more index bytes for fewer records to decode per lookup. The executable shrank by 28,776 bytes, leaving the combined native installation 23,764 bytes smaller. The original index gives the lowest memory use. It was slightly slower in the shuffled hit sample and faster in the full rank-ordered test. The largest gains came from queries that can skip entire blocks or finish in the cached ranks.

All MB values use 1,000,000 bytes. The complete program measurement includes its search data. The HTML figure is WebAssembly linear memory, with extra memory used by the browser, page and renderer. Browser measurements cover engine time before drawing results. A fresh program launch also opens and validates the index.

The native CLI needs only the requested results. It can return the ten highest-ranked matches for `*pedia*` after scanning fewer than 8,192 ranked entries. The HTML interface always counts all 662 matches for pagination. A rare substring can still require a full scan. A single repeated exact query through pipes takes a few microseconds in all versions because communicating with the program costs more than the lookup itself.

## Changes in the Rust code

- Store five characters in 30 bits. Use the two remaining bits for a lower bound on each block's ranks. The rank bound lets the native CLI ignore blocks that cannot improve the displayed results.
- Store a 14-bit offset relative to a nearby block, and two bits giving an upper bound on name length. Shrink the distance between anchors if a long group would overflow a relative offset. Compare full keys before returning an exact match.
- Read the bucket directory directly into compact pages. Save suffix positions and token widths in the decoding tables. Verify the same checksum eight bytes at a time.
- Cache pointers for the first 8,192 ranks. Test up to eight substring positions together and compare candidate bytes before returning a match.
- Build native release binaries with full link-time optimization. The supplied executable is 615,024 bytes, compared with 643,800 bytes in the published build.

## Verification

```sh
sha256sum -c SHA256SUMS
prlimit --as=9999999 -- ./domains --bench
prlimit --as=9999999 -- ./domains --check top-1m.csv
prlimit --as=9999999 -- ./domains --export | cmp - top-1m.csv
prlimit --as=9999999 -- ./domains --index compact.idx --check top-1m.csv
prlimit --as=9999999 -- ./domains --index compact.idx --export | cmp - top-1m.csv
```

The strict address-space limit applies to the actual Linux executable, including its stack and allocator. The Rust compiler, test harness, benchmark drivers and web browser run separately. Native tests also cover rebuilding, replacement, broken input, long common prefixes, pointer rebasing, ordering and comparisons to a direct CSV scan for different result limits.

## Reading the measurements

Tests ran on an Intel Core i7-13700K using Linux x86-64, Rust 1.98.1 and the musl target. The native tests used CPU 2, alternating the order of the builds between rounds. For the warm queries and whole-list tests, we retained the initial 11 rounds and 12 additional rounds because input lookup times varied with system load. The CSV logs use `released` for the published executable, `whole` for the optimized executable, `s7.idx` for the preview's default index and `top-1m.idx` for the original index. The Rust benchmark source is in [benchmarks](benchmarks/). [Reproduction notes](benchmarks/README.md) describe how to run the comparisons.

- [Whole list](benchmarks/whole-list.csv) measures index open and validation separately, then times one lookup for every rank in CSV order. It validates every result outside the timed loop. `releasePairs` and `packedPairs` use the original and preview Rust libraries. The table gives medians of 23 averages.
- [Warm queries](benchmarks/warm.csv) contains 23 rounds of `--bench`. Each times 200,000 shuffled hits, 100,000 misses generated by appending `.invalid`, and 20,000 alphabetical prefixes of at most three characters returning up to ten rows. These synthetic misses tend to be longer than typical input. Timings exclude input, output and startup. Peak RAM is the median reported Linux high-water mark during this benchmark.
- [Interactive queries](benchmarks/interactive.csv) reports five rounds with the native program kept open and requests sent through pipes. The median of each round includes writing the query and reading the result lines. Responses were compared byte for byte. The table gives the median of those five medians.
- [Browser output](benchmarks/browser.txt) shows the memory values and 15 timed searches per term after warm-up in headless Chrome. `baseline.html` denotes the published HTML file.

To print medians and ranges from the raw native logs, run the following from this folder.

```sh
cd benchmarks
rustc --edition=2021 -O summary.rs -o summary
./summary
```

Timings vary with processor load, cache state and query mix. The reported medians describe this machine and snapshot.
