# Can a million searchable domains fit in 1 MB?

**We did not reach 1 MB.** Compact stores all 986,818 normalized CrUX names and their chosen links in **3,953,845 bytes** with direct search. Fast stores the same information in **3,991,868 bytes** and gave the fastest exact and prefix results. The smallest sequential archive we tested was **3,423,904 bytes**.

[Open Fast](domains-fast.html) · [Open Compact](domains.html) · [Build and usage](README.md) · [Format and API](FORMAT.md)

## What counts as lossless

The project contains two separate collections. The root [Tranco page](../../domains.html) takes 7,889,556 bytes and includes ranks. The original [Google CrUX page](../../google-crux/domains.html) takes 7,028,478 bytes. These sizes include the page, encoded database and search engine. The original raw databases take 5,782,309 and 5,179,455 bytes respectively.

The two new search pages use the Google CrUX collection because the goal was domain search without ranks. The existing [CrUX normalization](../../google-crux/README.md) converts 1,000,000 origins to 998,978 unique hostnames, then folds eligible `www.` aliases to produce 986,818 names. Other subdomains remain distinct. The existing index already omits rank groups and duplicate origins.

For each name, the reference chooses an observed URL, preferring HTTPS, the default port and then the bare hostname. The dataset includes 271,810 selected addresses with `www.`, 4,987 using HTTP and 1,493 with explicit ports. These categories can overlap. The new reader reconstructs the selected scheme and prefix from compact flags. It retains the port when present.

**Every normalized name and selected URL was verified.** Recovering alternative origins, ranks or the original CSV requires the [source archive](../../google-crux/data/202611.csv.gz). The Tranco archive experiment separately retains all 1,000,000 domain and rank pairs.

## What takes space

All MB figures use 1,000,000 bytes. KiB figures use 1,024 bytes. The standalone page already includes the database and the module.

| Item in bytes | Original CrUX | Compact | Fast |
| --- | ---: | ---: | ---: |
| Searchable database | 5,179,455 | 3,953,845 | 3,991,868 |
| Extra lookup tables | 829,162 | 894,560 | 1,634,672 |
| Database and lookup tables | 6,008,617 | 4,848,405 | 5,626,540 |
| Allocated WebAssembly memory | 6,291,456 | 4,980,736 | 5,767,168 |
| Standalone HTML | 7,028,478 | 4,071,817 | 4,110,189 |
| Optional UTF-8 export | — | 5,358,575 | 5,409,270 |

Compact saves 23.7% of the database, 42.1% of the HTML and 19.3% of the data and lookup-table memory. The C module adds 30,402 bytes when embedded separately. Compact plus WebAssembly is **3,984,247 bytes**. Fast plus WebAssembly is **4,022,270 bytes**. The HTML files use an alternative to Base64 for the database to reduce overhead.

The reader validates the data and builds a sparse directory once. It retains the compressed records and decodes names as needed. Fast adds 38,023 bytes to the database and about 740 KB to the directory by placing checkpoints four times as often. The directory is rebuilt in memory, so it does not appear as a second file.

Both C readers completed full name and link verification, all exact searches and sample queries as static Linux executables under `prlimit --as=9999999`. Maximum observed native peak RSS across those tests was 5,520 KiB for Compact and 6,096 KiB for Fast. The timing harness additionally loads a query sample, bringing RSS to 6,480 and 7,248 KiB in the recorded run.

WebAssembly numbers measure `memory.buffer.byteLength` after opening. Memory stayed constant through verification and search. The module caps linear memory at 9,961,472 bytes. Chromium, the worker, rendering, temporary HTML parsing, comparison fixtures, encoders, training and instrumentation are outside this figure. A complete browser process will use more than 10 MB.

## Chromium results

The tests used a [Chromium Linux x64 snapshot, revision 1784481](https://storage.googleapis.com/chromium-browser-snapshots/Linux_x64/1784481/chrome-linux.zip) on an Intel Core i7-13700K. The browser reported version 162.0.8250.0 and V8 16.2.97. Headless Chromium ran with networking disabled. The final comparison used Linux CPUs 2, 4, 6 and 10. All three indexes were loaded in each of three independent browser runs.

| Operation | Original | Compact | Fast |
| --- | ---: | ---: | ---: |
| Exact hit | 1.398 µs | 0.983 µs | 0.610 µs |
| Three-character prefix | 4.086 µs | 2.463 µs | 1.636 µs |
| Contains `pedia` | 38.3 ms | 34.0 ms | 35.0 ms |
| Ends in `.co.uk`, first page | 24.6 ms | 0.3 ms | 0.3 ms |
| Open and validate, once per instance | 120.2 ms | 128.5 ms | 99.3 ms |

The table shows the median of the three run medians. See [individual Chromium trials](chromium.tsv). Exact hits ranged from 0.931 to 0.986 µs for Compact and 0.543 to 0.623 µs for Fast. Speed varies by CPU, power state, browser version and load. Fast took about 56% less time per exact hit and 60% less time per measured prefix than the original.

Run `make chromium` and open `.tmp/chromium.html` to reproduce the [comparison](chromium.html.in). The page consumes extra memory because it holds three databases and the normalized reference. Each trial verifies every page of 100 rows and every exact lookup against the CSV-derived name and URL pairs before timing.

- The exact and prefix tests take every 30th sorted name until there are 32,768 samples. A deterministic shuffle starts with seed 3617. The start index rotates by 991 each round.
- Each operation has three warm-up rounds and eleven recorded rounds. The order of the engines rotates. The test reports the median time per call across the eleven batch averages. Each substring or suffix round times one scan.
- Query timings include copying the encoded input into the module, calling WebAssembly and formatting up to ten results. Decoding the returned text, worker messaging, typing and painting are excluded. Single-query browser timers had approximately 0.1 ms resolution, so short operations were batched.
- The opening measurement starts after WebAssembly compilation, allocation and copying. The fixed order is original, Compact, Fast. Fast reuses the same C module code as Compact, so the opening figures can reflect warm-up. They are not full page-load measurements.

The built-in **Index details → Test exact search** button provides a separate test inside the WebAssembly worker. One batch warms up the code. Each of 32 timed batches runs 1,024 sampled hits, including input copying and result formatting inside C. Preparation, crossing the browser boundary for each individual query and DOM work are excluded. At a 1,366-pixel viewport the button measured 0.81 µs for Compact and 0.46 µs for Fast. The 390-pixel viewport measured 0.82 and 0.45 µs on the same desktop CPU.

## Native results

`make PIN="taskset -c 2" benchmark` uses the same [C harness](runner.c) to call the [original Rust engine](../../google-crux/src/web.rs) and the C reader. GCC 13.3 used `-O3 -march=native`. Rust 1.98.1 used optimization level 3, the native CPU target, one code generation unit and full link-time optimization. The executables were statically linked on Linux x86-64.

| Test | Original | Compact | Fast |
| --- | ---: | ---: | ---: |
| Exact hit | 1.016 µs | 0.732 µs | 0.408 µs |
| Exact miss | 0.747 µs | 0.761 µs | 0.425 µs |
| Three-character prefix | 3.241 µs | 1.732 µs | 1.052 µs |
| Browse a page of ten names | 1.358 µs | 0.835 µs | 0.516 µs |
| Contains `pedia` | 30.454 ms | 26.399 ms | 27.733 ms |
| Ends in `.co.uk` | 20.513 ms | 0.104 ms | 0.111 ms |
| Ends in `com` without the dot | 23.680 ms | 19.786 ms | 20.995 ms |
| Absent substring | 24.068 ms | 22.463 ms | 23.439 ms |
| Contains `e` | 28.226 ms | 0.004 ms | 0.003 ms |
| Reverse `.co.uk` page, offset 9,800 | 20.537 ms | 0.117 ms | 0.123 ms |

The [native measurements](benchmarks.tsv) contain all eleven rounds after one warm-up. The first four operations each use 32,768 calls per round with evenly spaced, shuffled input names. Misses append `.invalid`. Browsing varies offsets and direction. The last six rows time one query per round. Opening the files, checking them and building the tables took 75.7, 77.1 and 79.5 ms respectively in this run.

**Trade-offs matter.** Compact was 0.014 µs slower on native exact misses in this sample. Fast was quicker on every native test than the original. Compact had faster broad scans than Fast. The special gains on `.co.uk` and `e` come from counting common endings and individual characters at startup, then reading from the nearer end of the results. Rare or arbitrary substrings can still require a complete scan. Results stay exact in either case.

## The 1 MB experiment

Plain text with one name and newline per row takes 17,140,101 bytes before link metadata. A 1,000,000-byte file provides **8.11 bits per name** for names, metadata and any dictionaries combined. Compact uses 32.05 bits per name. The learned archive uses 27.76. These measurements are evidence of the remaining gap. They do not establish an absolute mathematical lower bound for this particular snapshot.

| Representation | CrUX bytes | Ranked Tranco bytes | Random search |
| --- | ---: | ---: | --- |
| Existing index | 5,179,455 | 5,782,309 | Yes |
| XZ `-9e` over the existing index | 5,091,708 | 5,728,556 | Requires unpacking |
| Zstandard `--ultra -22` over the existing index | 5,058,797 | 5,731,042 | Requires unpacking |
| New Compact search index | 3,953,845 | — | Yes |
| Adaptive model and range coder | 3,423,904 | 4,935,067 | Requires unpacking |

The learned experiment uses a small online character model written in C. Reversing each hostname and sorting groups repeated endings together. This reduced the number of characters following shared prefixes from 10,231,611 to 6,786,637. The model predicts how much of the prior spelling to remove, the next character's difference from the previous one, subsequent characters and the link flags. It mixes twelve predictors with adaptive logistic weights and uses a binary range coder. It starts from zero and reconstructs its state during decoding. No pretrained weights or remote service are required.

The CrUX archive spends 3,333,523 bytes on the header and names, then 90,381 bytes on link metadata. A full round trip via `make archives` reproduced the normalized TSV byte for byte. In the final run, encoding took 20.54 seconds. Decoding took 18.97 seconds and peaked at 312,168 KiB, about 320 MB. To recover a later entry the decoder first needs the learned state from earlier entries. A separately trained language model would also have to account for the stored weights, exact reconstruction data and a way to restart at a requested name.

For Tranco, the header and names used 2,623,455 bytes and ranks used 2,311,612 bytes. The encoder records the position of each rank among unused ranks using a Fenwick tree. If all million-rank permutations were equally likely, representing one would cost about `log2(1,000,000!) / 8`, or 2,311,111 whole bytes rounded up, before any names. That calculation assumes arbitrary rankings and no side information. It does not apply to unranked CrUX.

A small update file could refer to a previously installed database. Its complete storage cost still includes the base data. Probabilistic membership filters alone cannot reconstruct arbitrary names, exact URLs and ordered prefix pages.

## Verification

- `make check compare utf8` rebuilt the delivered artifacts and checked both editions against the original. The native test also ran one prefix query for the first label of every row, with alternating sort directions and varied offsets. All three output streams had the same SHA-256 digest.
- Both supplied pages and both UTF-8 exports opened from disk with no network resources in Chromium. The checks covered widths from 320 to 1,366 pixels, typing, URL normalization, aliases, ports, suggestions, paging, reversed order, empty results, the benchmark button and the links between editions. The copy handler used a test clipboard. This was desktop browser testing.
- Each reader rejected all 13 damaged inputs, including structural errors tested after recomputing the checksum. Native reader checks passed with address, leak and undefined-behavior checks. The encoder and page builder also reproduced the artifacts with address and undefined-behavior checks enabled.
- `make standard` verified both XZ and Zstandard round trips. `make archives` byte-compared each restored TSV with its source. The learned archives are reproducible experiments and are omitted from the distributed pages.

See [SHA256SUMS](SHA256SUMS) for the deployable files. The following SHA-256 digests identify the regenerated test data.

```text
b0b50c16cc0b66d62cc5e3f7407d6ec8f2909cc33a9ed537a8c7cd1f95000182  crux.tsv
867d4e46b30c6d6a6a390349e98e5b0181c7ea47b93b0fef261bb4bbf0c7f0c6  tranco.tsv
a73f047f144c138199289657a14549ac748d636efa90226a54680db8119987e4  fast.cdx
01fa883b125549eb0d9daf2852ce5ce0064a609e3d0a7e0378cfc115c63cf1f5  crux.lm
a3855eb22a706dc99cd2d62cca46a8f033ac105d8f55991596da6f17760720c0  tranco.lm
```
