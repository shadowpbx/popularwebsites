# Google CrUX search in C and Rust

**Choose [C Fast](../experiments/one-mb/domains-fast.html) for exact and prefix search.** In Chromium it handled about 2.29× as many exact hits and 2.50× as many three-character prefixes per second as the [original Rust page](../google-crux/domains.html). It used 8.3% less WebAssembly memory and a 22.9% smaller database. Choose [C Compact](../experiments/one-mb/domains.html) to keep WebAssembly linear memory below 5 MB. Each HTML file runs offline on its own.

All three preserve the same **986,818 normalized names and selected URLs** from [November 2026 CrUX](../google-crux/README.md). The original normalization folded eligible `www.` aliases and discarded duplicate origins and rank groups. Keep the [million-row source](../google-crux/data/202611.csv.gz) for those details. The [ranked Tranco page](../domains.html) uses a different dataset.

## What was measured

| Metric | Original Rust | C Compact | C Fast |
| --- | ---: | ---: | ---: |
| Searchable database, bytes | 5,179,455 | 3,953,845 | 3,991,868 |
| Lookup tables, bytes | 829,162 | 894,560 | 1,634,672 |
| Database plus lookup tables, bytes | 6,008,617 | 4,848,405 | 5,626,540 |
| WebAssembly linear memory, bytes | 6,291,456 | 4,980,736 | 5,767,168 |
| Standalone HTML, bytes | 7,028,478 | 4,071,817 | 4,110,189 |
| Chromium exact hit | 1.398 µs | 0.983 µs | 0.610 µs |
| Chromium three-character prefix | 4.086 µs | 2.463 µs | 1.636 µs |
| Chromium contains `pedia` | 38.3 ms | 34.0 ms | 35.0 ms |
| Native exact hit | 1.016 µs | 0.732 µs | 0.408 µs |
| Native exact miss | 0.747 µs | 0.761 µs | 0.425 µs |
| Native three-character prefix | 3.241 µs | 1.732 µs | 1.052 µs |

**Why Fast uses less memory than the original.** Its lookup tables cost 805,510 extra bytes, but the new format saves 1,187,587 database bytes. Both readers keep the names compressed while searching. The net saving for the database and tables is 382,077 bytes.

**The 10 MB budget applies to the search engine.** WebAssembly linear memory includes the database, tables and working space. Chromium, JavaScript, page loading and rendering use additional memory. Both native C readers passed full verification under a 9,999,999-byte address-space limit. The HTML already contains its database and engine. One MB means 1,000,000 bytes.

Compact took slightly longer than Rust on native misses and beat Fast on the `pedia` scan. Arbitrary substring searches can still visit every name. The [1 MB experiment](../experiments/one-mb/RESULTS.md) reached 3,953,845 bytes with direct search. The smaller learned archive requires a full decode.

## Why C Fast won here

The implementations do different work for the same answer. Both store sorted, compressed names. A checkpoint lets the reader start partway through the list and reconstruct nearby names.

- [Rust](../google-crux/src/index.rs) stores a checkpoint every 16 names. For an exact hit, `lower` finds the position, `matching` visits it again to verify the name, and `page` visits it again to return the URL. Each visit starts from a checkpoint.
- [C](../experiments/one-mb/direct.c) narrows the search using the first two characters. Its `bound` function keeps the decoded name, address and position. An exact hit can use that result immediately. Prefix results and suggestions can continue from the same position.
- Fast and Compact use the **same C reader**. Fast places checkpoints every 8 names instead of 32. The extra checkpoints cost 38,023 database bytes and 786,432 bytes of WebAssembly memory.

### What changed when we kept Rust

In a separate native test, we changed only the Rust exact search to reuse its first match. We kept the database, compiler settings, 16-name spacing and query set fixed. All 986,818 names, selected URLs and exact lookups passed verification.

| Reader | Names per checkpoint | Records decoded per exact hit | Native time per hit |
| --- | ---: | ---: | ---: |
| Original Rust | 16 | 29.82 | 1.002 µs |
| Rust reusing the match | 16 | 12.88 | 0.753 µs |
| C Compact | 32 | 17.16 | 0.748 µs |
| C with Rust’s checkpoint spacing | 16 | 9.40 | 0.523 µs |
| C Fast | 8 | 5.69 | 0.429 µs |

**Reusing the match cut Rust’s time per hit by 24.8%.** This brought it close to C Compact. The C reader still has a different file format, search directory and output buffers. Each record can cost a different amount to decode. These tests establish a speed advantage for this implementation. They cannot assign the remaining gap to the language or to Rust’s safety checks.

The second table comes from five new trials with rotating order. Counters ran separately from timing. The [test patch, commands and raw measurements](crux-checks/README.md) let another agent repeat the experiment without changing the original Rust files. A stricter language comparison would implement the same [CDX7 layout and lookup algorithm](../experiments/one-mb/FORMAT.md) in Rust and use identical inputs and output buffers.

## Run and verify

Start at the repository root. Keep `google-crux/` and `experiments/one-mb/` in their current relative locations for builds. The [build guide](../experiments/one-mb/README.md) lists prerequisites. The native commands use Linux, Bash, GNU Make, a C11 compiler, static libc, gzip and coreutils.

```sh
cd experiments/one-mb
make hashes native fast
.tmp/search domains.cdx find 'facebook.com' 1
.tmp/search .tmp/fast.cdx find 'goo*'
```

Expect `https://www.facebook.com` for the exact hit and 1,447 results for `goo*`. The portable [WebAssembly module](../experiments/one-mb/search.wasm) accepts either the supplied [Compact database](../experiments/one-mb/domains.cdx) or the generated `.tmp/fast.cdx`. Keep generated files in the ignored `.tmp/` directory.

| Run in `experiments/one-mb/` | What to check |
| --- | --- |
| `make test test-fast compare` | Compare names, URLs, exact searches, prefixes and sample responses with the CSV and Rust reference. Requires `rustc` and `prlimit`. |
| `make PIN="taskset -c 2" benchmark` | Compare native timings in `.tmp/benchmarks.tsv`. Omit `PIN` if CPU 2 is unavailable. |
| `make chromium` | Open `.tmp/chromium.html` locally in Chromium. Keep the tab active. Run three times and take the median for each metric. |
| `make check` | Rebuild and compare artifacts. The recorded WebAssembly build used Clang and LLD 18.1.3. Compiler changes can affect byte equality. |

The first table uses the saved [Chromium trials](../experiments/one-mb/chromium.tsv) and [native rounds](../experiments/one-mb/benchmarks.tsv) on a Linux x86-64 Core i7-13700K. Chromium 162.0.8250.0 timed batches of 32,768 exact or prefix queries, including input copying and formatting up to ten rows. Worker messaging and painting are excluded. The standalone **Index details → Test exact search** button runs a different test inside WebAssembly and can report a shorter time.
