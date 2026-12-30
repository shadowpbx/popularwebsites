# Measuring combined autocomplete

[Open the combined page](../../combined/domains.html) · [Use the CLI or embed the library](../../combined/README.md) · [Original Tranco page](../../domains.html) · [Google CrUX page](../../google-crux/domains.html)

**Use Best match for a search bar.** For example, `ama` suggests `amazon.com`, `wha` suggests `whatsapp.com` and `docs` suggests `docs.google.com`. Select **Tranco rank** in the table to see `amazonaws.com` and `whatsapp.net` first for the first two prefixes. The autocomplete list keeps its own order. Typing `amazonaws.com` or `ezviz7.com` in full always puts that hostname first.

## Two inputs, one record per name

| Snapshot | Original input | How the merge uses it |
| --- | --- | --- |
| [Tranco 797ZX](https://tranco-list.eu/list/797ZX), 29 December 2026 | [top-1m.csv](../../top-1m.csv) from the [pinned download](https://tranco-list.eu/download/797ZX/1000000) | Keeps all 1,000,000 hostnames at their original positions, including service domains. |
| Google [Chrome UX Report](https://developer.chrome.com/docs/crux/methodology), November 2026 | [202611.csv.gz](../../google-crux/data/202611.csv.gz) from [Zakir Durumeric's mirror](https://raw.githubusercontent.com/zakird/crux-top-lists/main/data/global/202611.csv.gz) | Reads all 1,000,000 origins and preserves their [popularity groups](https://developer.chrome.com/docs/crux/methodology/metrics). |

The [merge](../../combined/src/source.rs) strips CrUX schemes and ports. It folds one leading `www.` when at least two labels remain. The result is 986,818 distinct names. Multiple origins with the same normalized name contribute their most popular group. Other subdomains stay distinct. The previous standalone CrUX index omitted groups, so this builder goes back to the CSV.

| Membership | Names |
| --- | ---: |
| Both sources | 372,881 |
| Tranco only | 627,119 |
| CrUX only | 613,937 |
| **Union** | **1,613,937** |

CrUX data from Google is licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). We normalized, merged and compressed it, adding our own suggestion order. The combined file is a hostname database. It cannot reconstruct every original URL spelling or port. Links use HTTPS. The original files remain available for rebuilding. [Tranco credits and methodology](../README.md#data-and-attribution) and the [CrUX source notes](../../google-crux/README.md#where-the-names-come-from) include further details. Tranco already uses CrUX among its inputs, so the two popularity signals overlap.

## How the order works

The [ranking rules](../../combined/src/order.rs) use smaller costs for stronger matches. They are a heuristic for navigation. A CrUX group represents browsing popularity, with no information about which suggestions people would click or what an individual visitor wants. These rules use no personal history, page speed scores or language model.

- A complete hostname takes priority. Suggestions must start with the typed text, ignoring ASCII case. A name outside the database can never be suggested.
- For a name in both sources, multiply the Tranco rank by 1, 2, 3, 5, 8, 16 or 80 for CrUX groups 1,000 through 1,000,000 in order. A top-1,000 group supplies no exact rank within the group.
- CrUX-only names use the group, name length and a small signal for a direct parent in Tranco's top 10, 100 or 1,000. This helps destinations such as `docs.google.com`.
- Tranco-only names normally start lower. Short alphabetic redirect names and an explicitly typed first label can improve their position. A few service patterns such as `cdn`, `analytics` and `apis` reduce priority outside the top three CrUX groups. This is approximate and can misclassify a domain.
- The [shortlist](../../combined/src/search.rs) drops weak matches relative to the best score, with more latitude for longer prefixes. It can return fewer than five rows. Full prefix search has no threshold. Equal scores sort alphabetically.

## Did suggestions improve?

We replayed every nonempty prefix **before the final character** of each target. A hit requires the full intended hostname in position one or somewhere in the first five. Each prefix counts once per target. Long names contribute more prefixes. These are deterministic trials on the supplied lists. We used examples when tuning the rules, so these figures cannot predict an individual user's acceptance rate.

| Target set | Prefixes | Tranco first | Combined first | Tranco top five | Combined top five |
| --- | ---: | ---: | ---: | ---: | ---: |
| [96 example destinations](targets.txt) | 968 | 60.7% | 78.5% | 74.2% | 91.6% |
| Only the 85 examples in both engines | 808 | 72.8% | 78.6% | 88.9% | 93.2% |
| First 1–3 characters of all 96 | 288 | 40.6% | 52.1% | 63.2% | 76.0% |
| 999 normalized names in CrUX's top group | 12,193 | 38.9% | 74.7% | 47.6% | 84.8% |
| Only the 668 top-group names both engines contain | 6,944 | 68.2% | 73.8% | 83.5% | 87.0% |
| Tranco ranks 1–1,000 | 10,491 | 70.9% | 68.4% | 87.6% | 76.3% |
| Every 1,000th Tranco domain starting at rank 500 | 12,805 | 54.2% | 53.7% | 64.9% | 58.8% |

On the 96 examples, the average prefix length for a first top-five hit fell from **3.60 to 1.84 characters**. We charge the entire hostname length if it never appears early. On the 85 shared examples this went from 2.06 to 1.65. See [scores.csv](scores.csv) and the [per-prefix results](prefixes.csv), where position zero means absent from the shortlist. The 1–3 character row filters the latter to prefixes of length at most three.

**There is a tradeoff.** The browser-oriented examples improved while the raw Tranco cohorts lost early suggestions. For example, `ca` no longer places `canva.com` in the first five, though `can` puts it first. Keep the [Tranco engine](../tranco/README.md) available for infrastructure-heavy use. No source can verify that a site is safe to visit.

## Storage and peak RAM

All limits use **10,000,000 bytes**, including both engine and database for each deployed pair. The index is included in the memory totals. Do not add it twice.

| Measurement | Bytes |
| --- | ---: |
| [Searchable index](../../combined/domains.idx) | 8,723,006 |
| [Static Linux executable](../../combined/domains) plus index | 9,211,062 |
| [WebAssembly module](../../combined/domains.wasm) plus index | 8,820,307 |
| [Self-contained HTML](../../combined/domains.html), including both | 8,976,258 |
| Index and allocated native lookup structures | 9,132,894 |
| Largest Linux process resident high-water mark in [11 trials](memory.csv) | 9,703,424 |
| Linux process peak virtual address space | 9,924,608 |
| WebAssembly linear memory, 144 pages | 9,437,184 |
| WebAssembly maximum, 152 pages | 9,961,472 |

The supplied static x86-64 Linux build ran under `prlimit --as=9999999`. The operating system caps the virtual address space, including the program, stack and heap. The executable reports `VmHWM`, `VmRSS` and `VmPeak` from `/proc/self/status` converted to bytes. Test conditions matter. A different build, allocator, large command line or host application can change the footprint. Use the supplied binary and send repeated requests on standard input.

In Chromium the [module's memory ceiling](../../combined/.cargo/config.toml) is enforced even if a caller tries to grow it. The browser, worker, HTML parser, JavaScript heap and rendering add RAM outside this ceiling. **Use Linux for a hard whole-process cap.** The 10 MB target applies to the deployed search. Building the dictionary, comparing two indexes in one process, compiling, and constructing a reference map use extra memory. Deploy only the files for one option.

### Why it fits

The [offline encoder](../../combined/src/build.rs) sorts names and shares the previous spelling's prefix. It learns up to 4,600 endings and 5,300 short fragments. Dynamic programming chooses fragment boundaries and Huffman codes compress the stream. Each name carries its group and, when present, an exact Tranco rank. The high bits of the rank are coded with source information. The low 13 bits are stored directly.

The [reader](../../combined/src/index.rs) checks the checksum, sorted names, ranks, groups and record boundaries. Every 96 records it stores a six-character key, bit offset and optimistic score bound in eight bytes. The 2,048 strongest candidates by potential score form a small cache. The first character has five preselected offsets. Neighboring names and score bounds tell the reader when more records could change the answer. Otherwise it can finish from the cache. The reader never builds a list of all decoded strings.

The [HTML bundler](../../combined/src/bin/bundle.rs) uses short Windows-1252 text blocks in a 248-symbol alphabet. The worker [decodes each block](../../combined/web/src/lib.rs) directly into its destination. Copy the HTML as binary. A server must respect its declared encoding.

## Speed

Measurements used an Intel Core i7-13700K on Linux x86-64, Rust 1.98.1, headless Chromium 162.0.8250.0 and V8 16.2.97. Each suggestion call requests up to five names. The engines can return different numbers of suggestions. Startup validates the entire snapshot once. Keep an instance open across edits.

| Workload | Tranco | Combined |
| --- | ---: | ---: |
| Native open and validate | 49.49 ms | 231.76 ms |
| Native autocomplete, first 14 examples | 2.59 µs | 1.32 µs |
| Native autocomplete, all 96 examples | 2.14 µs | 1.60 µs |
| Chromium WebAssembly, first 14 examples | 2.50 µs | 1.43 µs |
| Chromium WebAssembly, all 96 examples | 2.11 µs | 1.79 µs |

**Exact hostname lookup** took **1.69 µs** per successful request in the combined Rust engine. The [benchmark](exact.rs) looked up all 1,613,937 names in alphabetical order five times under the 9,999,999-byte process limit. It staged 128 names at a time and checked each response against the stored signals outside the timed section. The median of the [five pass averages](exact.csv) was 1.6945 µs. Alphabetical access favors nearby records in memory. Random lookups can take longer.

[Native calls](native.csv) include hit allocation. [WebAssembly calls](wasm.csv) include copying the encoded input and formatting the output. These are medians of 11 batch means after three warm-up batches. The timing workloads include the last character to exercise exact matches. The 14-site workload repeats 144 prefixes 64 times. The 96-site workload repeats 1,064 prefixes eight times. Native trials used CPU 2, alternating engine order, and a fresh capped process per trial. Each native launch opens once for both workloads.

For the [page test](chromium.csv), a DOM observer measured from dispatching an input event until the worker's matching options appeared in the page. The median of five batch medians was **0.4 ms** and the median batch p95 was **0.6 ms**, before painting. Each batch had 1,064 edits after an initial 24 warm-ups. Browser scheduling and hardware affect these times.

Full results are separate. The demo waits 65 ms after typing before requesting the table. **Contains** scans all records, and a rank outside the cache can also require a scan. For example, `*pedia*` found 1,021 matches in about 150 ms in one Chromium run. Use `suggest` in the typing path.

## Reproduce and verify

Run from the repository root. The [build guide](../../combined/README.md#verify-or-rebuild-offline) lists the tools. Choose an available CPU instead of 2 or omit `CPU=2`.

```sh
make -C combined verify
make -C combined lint check
make -f docs/combined/Makefile CPU=2
make -f docs/combined/Makefile exact CPU=2
cmp docs/combined/scores.csv .tmp/combined-tests/scores.csv
cmp docs/combined/prefixes.csv .tmp/combined-tests/prefixes.csv
prlimit --as=9999999 -- ./combined/domains --export | sha256sum
```

[The comparison](evaluate.rs) loads both engines for offline scoring. The [timing program](bench.rs) is compiled separately per engine. The [benchmark Makefile](Makefile) places all rebuilt CSVs under `.tmp/combined-tests/`. Timing and memory samples vary. The reference scores and ordered export must match. The [source check](../../combined/tests/source.rs) independently derives every hostname, position, group and parent tier, then verifies exact and one-result suggestions for every name.

In network-isolated Chromium, the normal worker path passed mouse, keyboard, touch, prefix, URL, rank, source sorting and paging tests. A second run disabled the worker to access the same module directly. We read 100 alphabetical records per page with `query(0, 0, 1, after, 100)`, then called exact `query` and `suggest(length, 1)` for each record. All 1,613,937 rows matched the native export byte for byte. Memory stayed at 144 pages, and growing to 153 pages failed. A separate continuous run of 96,800 native prefix requests completed under the process limit.

| Input or verification stream | SHA-256 |
| --- | --- |
| Tranco CSV | `392258e215a6e7f4f604611ad036927468771e1144b4e4fc4eb22decccaf632a` |
| Compressed CrUX CSV | `68ea8076febd92a87c13e7d9f66c00d66e35c8c8359b5ab7dfe3d56cd5f82d66` |
| Alphabetical TSV export, 43,177,203 bytes | `5ce176d1f819da7d440421506aff699a8c7a8288991932cd870b3fd7f2550b85` |

[SHA256SUMS](../../combined/SHA256SUMS) covers the four delivered runtime files. The other databases and source lists are unchanged.
