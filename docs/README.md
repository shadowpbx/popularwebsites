# Domain Atlas user guide

**For agents and maintainers**, start with the [agent guide](AGENT_GUIDE.md) for a quick check, a map of the source files and verified build commands.

**For autocomplete, try [Combined](../combined/domains.html).** It adds Google CrUX popularity groups and 613,937 additional names to the original million. See [integration instructions](../combined/README.md) and [the 10 MB checks and ranking comparison](combined/README.md).

The original Tranco version searches a fixed list of one million ranked domains on your device. Rank **1** is the most popular. Use the Linux application for the smallest memory footprint. Open the HTML file to explore the same list in a browser. Searching works offline. Opening a result visits the selected website.

[Start here](#getting-started) · [Autocomplete](tranco/README.md) · [Files](#directory-map) · [Search options](#search-options) · [Numbers](#measurements) · [Data source](#data-and-attribution) · [Other lists](#other-ranking-options) · [Build and verify](#build-and-verify) · [Update](#updating-the-list)

For the separate Google CrUX collection, see [C Fast, C Compact and Rust compared](c-vs-rust.md). It covers search speed, memory, why the implementations differ and how to reproduce the tests. The figures below describe the ranked Tranco collection.

## Getting started

Use your existing checkout if you have one. To get the published files, clone the [GitHub repository](https://github.com/shadowpbx/popularwebsites). The commands below start in its top-level directory and cover the original Tranco version.

```sh
git clone https://github.com/shadowpbx/popularwebsites.git
cd popularwebsites
```

### Browser

1. Double-click [domains.html](../domains.html) in your file manager. The single HTML file contains the data and search engine. GitHub’s code preview does not run the application.
2. Wait for **Offline ready**. Type `amazon` under **Starts with**. Use ↑ or ↓ and Enter, click, or tap a suggestion to fill the bar. The table below still shows Tranco ranks. Wildcards such as `*pedia*` and rank queries such as `#25` select a temporary search mode.
3. Use **Popularity** or **A to Z** to sort, select 10, 25, 50 or 100 rows, and use **Previous** or **Next** to change pages. The count includes matching domains beyond the visible page.
4. Use the copy icon for a bare domain. Select the name or external-link icon to open its HTTPS address in a new tab. A ranking is not an endorsement of a site.
5. Open **Index details** for the dataset size, WebAssembly memory and latest query time. Press `/` to focus the search field or Escape to dismiss suggestions. Press Escape again to clear the field.

Choose [Autocomplete](../domains.html) for suggestions, [Fast preview](../preview/domains.html) for the seven-name blocks or [Compact](../preview/domains-compact.html) to try the original nine-name index without suggestions. All three use the same ranking. The header reports WebAssembly memory. The rest of the browser uses additional RAM.

Each page works on its own. For the offline links, keep both preview pages in `preview/` and the combined page in `combined/` beside the original `domains.html`. The combined page also links to `google-crux/domains.html`.

The page embeds its own index and Rust WebAssembly engine. JavaScript sends queries to the engine and displays the results. There is no server to start and no CSV to select. A change to the index on disk requires a new HTML build.

### Linux terminal

Keep [domains](../domains) and [top-1m.idx](../top-1m.idx) in the same directory. The supplied executable is a statically linked x86-64 Linux build. If a file download lost the execute permission, run `chmod +x domains` once.

```sh
./domains
```

Enter one query per line. Use `:stats` to see memory use, `:help` to list commands and `:quit` to exit. The program loads and verifies the index once per process. Reuse a session or pipe many queries through one invocation to avoid repeating startup.

```sh
./domains --limit 5 --suggest amazon
./domains google.com github.com
./domains --limit 3 'goo*'
./domains --alpha --prefix goo
./domains --contains pedia
./domains --rank 25
printf 'google.com\ngoo*\n#25\n:stats\n' | ./domains
```

An exact hit prints a rank, a tab and a domain. A valid query with no results prints `No match`. Quote wildcards and ranks in a shell to protect them from shell expansion and comment parsing.

## Directory map

| Location | Purpose |
| --- | --- |
| [domains](../domains) and [top-1m.idx](../top-1m.idx) | Ready-to-run native search pair |
| [domains.wasm](../domains.wasm) | Reusable Rust WebAssembly module for [ranked autocomplete](tranco/README.md) with `top-1m.idx` |
| [domains.html](../domains.html) | Portable browser application with a copy of the index embedded |
| [top-1m.csv.zip](../top-1m.csv.zip) | Original Tranco download |
| [top-1m.csv](../top-1m.csv) | Headerless CSV with one `rank,domain` pair per line |
| [download-tranco.c](../download-tranco.c) and [download-tranco](../download-tranco) | C17 helper and Linux binary for retrieving and validating a list |
| [combined/](../combined/README.md) | Separate browser and Linux apps, combined database, Rust library, WebAssembly, tests and builder |
| [docs/combined/](combined/README.md) | Ranking tradeoffs, source checks, memory measurements and repeatable comparisons |
| [google-crux/](../google-crux/README.md) | Standalone Chrome UX Report search and the source snapshot used for the merge |
| [domain-search/](../domain-search/) | Rust project, tests, browser source, HTML template and packaging tool |
| [release/](../release/) | Independent source package with its own copy of the input data, index, build instructions and checksums |
| [docs/SHA256SUMS](SHA256SUMS) | Digests of the top-level programs, browser file, C source and data |
| [docs/tranco/](tranco/README.md) | Current timings, raw measurements, benchmark and integration guide |
| [docs/benchmarks.csv](benchmarks.csv) | Historical measurements of the previous builds |

The working directory deliberately includes source data, generated applications and a separate source release. The storage figures below describe the files needed to run each version. A complete checkout also includes the other copies. Git stores identical file contents as the same object.

## Search options

| Goal | Browser or interactive query | CLI equivalent | Example result in this snapshot |
| --- | --- | --- | --- |
| Suggest domains while typing | `amazon` or `:suggest amazon` at the prompt | `./domains --limit 5 --suggest amazon` | `amazon.com` at rank 30 before `amazonaws.com` at rank 3 |
| Match a whole domain | **Exact match** or `google.com` at the prompt | `./domains google.com` | Rank 1 |
| Look up a URL | **Exact match** and `https://GitHub.com:443/features` | `./domains 'https://GitHub.com:443/features'` | Rank 31, `github.com` |
| Find a prefix | **Starts with** or `goo*` | `./domains --prefix goo` | 1,134 total matches, led by `google.com` |
| Find text anywhere | **Contains** or `*pedia*` | `./domains --contains pedia` | 662 total matches, led by `wikipedia.org` at rank 34 |
| Look up a position | **Rank** or `#25` | `./domains --rank 25` | `googletagmanager.com` |
| Browse the top of the list | Empty browser field or `*` | `./domains --limit 10 '*'` | The first ten ranks |

The browser starts in **Starts with** mode. The CLI interprets ordinary input as an exact match. The CLI returns up to 10 matches by default. Use `--limit 1` through `--limit 1000`, `--top` for popularity or `--alpha` for alphabetical ordering.

HTTP and HTTPS queries are reduced to lowercase hostnames. Schemes, credentials, ports, paths, query strings and fragments occupy no space in the index. An exact lookup also ignores a final dot. Subdomains such as `www.example.com` stay distinct from `example.com`. Use ASCII Punycode for internationalized names. No URL is fetched during lookup.

The CLI looks beside the executable for `top-1m.idx`. Set `TRANCO_INDEX` to change the default or use `--index PATH` to choose an index for one command.

```sh
./domains --index top-1m.idx --stats
./domains --export > ranked-copy.csv
./domains --list > names.txt
```

The export restores ranked CSV with CRLF line endings. The list command writes only names, one per line, in rank order. Choose a new output filename so the shell leaves the original input intact.

## Measurements

All MB values use 1,000,000 bytes. See the [autocomplete guide and before/after tests](tranco/README.md) for the workload, source, raw results and integration instructions. The tests used an Intel Core i7-13700K on Linux x86-64 with Rust 1.98.1 and Chromium 162.0.8250.0.

### Disk space

| File or pair | Bytes | MB | When needed |
| --- | ---: | ---: | --- |
| Original CSV | 22,699,188 | 22.70 | Inspection, rebuilding and checking ranks |
| Original ZIP | 9,685,977 | 9.69 | Archival copy of the download |
| Searchable index | 5,782,309 | 5.78 | Native search and WebAssembly |
| Native executable | 623,216 | 0.62 | Linux application |
| Native executable and index | 6,405,525 | 6.41 | Everything needed to search on Linux |
| WebAssembly module | 129,995 | 0.13 | Embed the search engine in another app |
| WebAssembly module and index | 5,912,304 | 5.91 | Portable engine and data for a search bar |
| Standalone HTML | 7,933,129 | 7.93 | Offline demo with the engine and index included |
| C download helper | 18,008 | 0.02 | Optional list refresh |

The unchanged index is **74.5% smaller than the CSV** and **40.3% smaller than the ZIP**. The standalone page embeds a Base64 copy of the database and WebAssembly module. Copying the page alone is sufficient to try the demo.

### RAM

| Measurement | Result | What it includes |
| --- | ---: | --- |
| Index and lookup structures | 6.90 MB | 5,782,309 bytes of compressed data plus 1,120,954 bytes of tables |
| Native process | 7.73 MB | Highest peak resident memory in eleven `--bench` runs, including the index and executable |
| Browser engine | 7.41 MB | 7,405,568 bytes of WebAssembly linear memory, including the index |

The 6.90 MB of search data is already included in each runtime figure. Linux reports current and peak resident memory through `VmRSS` and `VmHWM`. Native verification, export, benchmark and rebuild tests passed under a 9,999,999-byte process address-space limit.

The HTML build caps WebAssembly linear memory at 152 pages of 65,536 bytes, or 9,961,472 bytes. Chromium, its worker, page loading and rendering use additional memory. The 10 MB requirement covers the engine. Use the native program if the whole search process must fit the budget.

### Interactive speed

In the [Chromium test](tranco/chromium.csv), the suggestions updated in **0.5 ms** at the median across five batches of simulated typing. Timing included worker communication and updating the list, ending before screen painting. The page requests suggestions immediately and waits 65 ms for typing to pause before refreshing the full table. Press **Search** or Enter without a highlighted suggestion to refresh it immediately. The **Index details** timing covers the latest full search inside the engine.

The following native measurements include writing the query and reading the results through pipes. They are medians of five run medians with the process already open. See the [interactive log](tranco/pipes.csv).

| Operation | Native CLI |
| --- | ---: |
| `google.com`, exact | 2.604 µs |
| `a*`, 10 most popular | 5.498 µs |
| `goo*`, 10 most popular | 5.865 µs |
| `*pedia*`, 10 most popular | 1.244 ms |
| `#25`, rank | 2.601 µs |

### Search engine throughput

`./domains --bench` excludes startup, query preparation, terminal output and rendering. The [warm log](tranco/warm.csv) contains eleven rounds in alternating order, using the same Tranco index. Each value is the median of the run averages. The [older benchmark](benchmarks.csv) remains available for historical reference.

| Workload | Queries per run | Before | Autocomplete build |
| --- | ---: | ---: | ---: |
| Shuffled successful exact matches | 200,000 | 277 ns | 249 ns |
| Generated exact misses | 100,000 | 217 ns | 149 ns |
| Up to ten alphabetical matches for a short prefix | 20,000 | 172 ns | 162 ns |

A separate [full-snapshot test](tranco/million.csv) measured 49.60 ms to load and validate, then 186.43 ns per exact hit in rank order. Short-prefix autocomplete uses popularity ordering and returns up to five names. The [Rust benchmark](tranco/suggestions.csv) measured 4.14 µs per shortlist, including result allocation. Workload, CPU frequency and cache state all affect the numbers.

## Data and attribution

**The original download was [Tranco’s top-1m.csv.zip](https://tranco-list.eu/top-1m.csv.zip).** This is the rolling URL used by [download-tranco.c](../download-tranco.c). It can return a newer list on a later visit.

For an exact reproduction, use **[Tranco list 797ZX](https://tranco-list.eu/list/797ZX)**, generated on **29 December 2026** from the 30-day interval **30 November through 29 December 2026**. The [dated API response](https://tranco-list.eu/api/lists/date/2026-12-29) identifies this list and its providers. The [pinned million-row download](https://tranco-list.eu/download/797ZX/1000000) returns a CSV. That file, the file extracted from the saved ZIP and the repository CSV matched byte for byte.

| Source artifact | SHA-256 |
| --- | --- |
| `top-1m.csv.zip` | `bec4e5c5b031f9ca248b3eaa8d194c05644ff1df1f553daede7f7005ac90f81b` |
| `top-1m.csv` | `392258e215a6e7f4f604611ad036927468771e1144b4e4fc4eb22decccaf632a` |
| `top-1m.idx` | `f23e13a3f555e2d70caa428649452945265a908b5b2f46a5565daf03ab55a82c` |

Tranco combines several popularity signals over time and provides a permanent identifier. That makes it useful when an exact, reproducible rank matters. The snapshot draws on the Chrome User Experience Report, Farsight, Majestic, Cloudflare Radar and Cisco Umbrella. Rank is an ordinal position in that aggregate and cannot be read as a visitor count. See the [Tranco methodology](https://tranco-list.eu/methodology) and [attribution and provider terms](https://tranco-list.eu/).

**Research credit.** Victor Le Pochat, Tom Van Goethem, Samaneh Tajalizadehkhoob, Maciej Korczyński and Wouter Joosen, [*Tranco: A Research-Oriented Top Sites Ranking Hardened Against Manipulation*](https://doi.org/10.14722/ndss.2019.23386), NDSS 2019. This project preserves the original ranked names and adds its own search representation.

## Other ranking options

| Source | What it measures or offers | When to choose it |
| --- | --- | --- |
| [Tranco standard, historical and subdomain lists](https://tranco-list.eu/) | Aggregated rankings with dated snapshots and optional host-level detail | Use the standard list for a reproducible rank. Use the subdomain version if individual hosts are important. The [API](https://tranco-list.eu/api_documentation) supports repeatable retrieval. |
| [Cisco Umbrella Popularity List](https://umbrella-static.s3-us-west-1.amazonaws.com/index.html) | Daily DNS activity, which includes infrastructure and background applications | Useful for names people’s devices resolve, including hosts they never visit in a browser. |
| [Majestic Million](https://majestic.com/reports/majestic-million) | One million domains ordered by the number of referring network subnets | Useful for comparing how broadly sites are linked across the web. Extract the rank and domain columns from its CSV. |
| [Cloudflare Radar](https://developers.cloudflare.com/radar/investigate/domain-ranking-datasets/) | Resolver activity with an ordered top 100 and broader unordered popularity groups up to one million | Useful for deciding whether a domain is in a popularity group. The million-domain group cannot supply a unique popularity rank for each member. |
| [Chrome UX Report on BigQuery](https://developer.chrome.com/docs/crux/bigquery/) | Eligible real-world Chrome origins and [rank groups](https://developer.chrome.com/blog/crux-rank-magnitude) | Useful for browser usage and country comparisons. Convert origins to hostnames, account for duplicate hosts and preserve the meaning of rank groups. |
| [Similarweb](https://www.similarweb.com/top-websites/) | Rankings of visited websites | Useful for examining a shortlist of leading visitor destinations. The public web table is a separate product from a downloadable million-row CSV. |

The repository includes Tranco and [a Google CrUX snapshot](../google-crux/README.md). The [combined engine](combined/README.md) retains Tranco positions and CrUX groups. Other providers use different formats and coverage. Before importing another source, decide what its rank means. Assigning line numbers to an unordered group would create artificial ranks. For exact-rank search, use a source with meaningful ordering.

## Build and verify

### Check the supplied files

From the repository root on Linux, run the following commands. The hash manifest includes both executables, the C helper source, the HTML, WebAssembly and the three dataset files. The CSV comparison is silent on success.

```sh
unset TRANCO_INDEX
sha256sum --check docs/SHA256SUMS
unzip -p top-1m.csv.zip top-1m.csv | cmp - top-1m.csv
prlimit --as=9999999 -- ./domains --stats
prlimit --as=9999999 -- ./domains --check top-1m.csv
prlimit --as=9999999 -- ./domains --export | cmp - top-1m.csv
prlimit --as=9999999 -- ./domains --bench
```

`--check` searches for all one million input names and checks each rank. `--export` reconstructs the original ranked CSV byte for byte. To measure a single long session, pipe all one million domains through the same running program and ask it for a final memory report.

```sh
{ cut -d, -f2 top-1m.csv; printf ':stats\n'; } | prlimit --as=9999999 -- ./domains | tail -n 6
```

### Build the independent source release

The [release directory](../release/README.md) is self-contained. Copy the whole directory, including hidden configuration files, to build elsewhere. The tested toolchain was Rust and Cargo 1.98.1 on x86-64 Linux. The release uses GNU Make, Bash, Rust, a C17 compiler and standard Linux command-line tools. Cargo uses only the standard library and the local project. It can build offline once the required target libraries are installed.

```sh
make -C release
make -C release verify rebuild test
./release/build/domains --stats
```

The default target compiles the Rust CLI and the C download helper. The verification targets check the original archive, exercise the CLI under the process memory limit, rebuild the index and compare it with the shipped file. The suite contains 19 tests covering the library, CLI and browser adapter, including checks for invalid inputs, failed replacements, result order and full-snapshot correctness.

For the smaller static build and the browser file, add the corresponding Rust targets once if needed. Then run the two build targets.

```sh
rustup target add x86_64-unknown-linux-musl wasm32-unknown-unknown
make -C release musl web
./release/build/musl/domains --index release/top-1m.idx --check release/top-1m.csv
```

The outputs are `release/build/musl/domains`, its adjacent `top-1m.idx`, `release/build/domains.wasm` and `release/build/domains.html`. The public build removes the local source path from the WebAssembly module. Two isolated builds with the same Rust toolchain produced identical musl binaries and HTML pages. Other toolchain versions can change the compiled bytes. To check a rebuild with the same toolchain, use these comparisons.

```sh
cmp top-1m.idx release/build/rebuilt.idx
cmp domains release/build/musl/domains
cmp domains.html release/build/domains.html
cmp domains.wasm release/build/domains.wasm
```

### How the index stays small

The Rust builder sorts small groups of records on disk, merges them and learns up to 6,144 recurring fragments. It writes an index with a checksum. The first three characters select a bucket. The remaining names are stored in sorted blocks of up to nine entries. Shared prefixes, suffixes and Huffman-coded fragments save space. Each rank takes 20 bits.

Startup validates the checksum, domain ordering and rank uniqueness. It keeps the compressed data and a small block directory in memory. An exact lookup narrows the search to the appropriate block. The first 8,192 ranks have direct pointers. Short prefixes can use these to collect popular names without reconstructing whole buckets. Later rank lookups and substring searches can scan the list. Ordered export uses batches of 32,768 pointers to keep memory bounded.

## Updating the list

The C helper uses `/usr/bin/curl` and `/usr/bin/unzip` on Linux. It saves files beside its own executable, preserves an existing CSV and reuses an existing ZIP. Run a copy in an empty directory to obtain a new snapshot without overwriting the included one.

```sh
mkdir -p .tmp
snapshot=$(mktemp -d .tmp/tranco.XXXXXXXX)
cp download-tranco "$snapshot/"
"$snapshot/download-tranco"
./domains --build "$snapshot/top-1m.csv" --index "$snapshot/top-1m.idx"
./domains --index "$snapshot/top-1m.idx" --check "$snapshot/top-1m.csv"
./domains --index "$snapshot/top-1m.idx" --stats
```

For a previously downloaded ZIP, pass its path to the copied helper on the first run. For the specific included version, use the files already in the repository or fetch the [pinned CSV](https://tranco-list.eu/download/797ZX/1000000). The current [Tranco list ID](https://tranco-list.eu/top-1m-id) can change. Record the ID and compare its dated CSV with the retrieved content before labeling a new release.

The CLI builder accepts sequential, headerless `rank,domain` rows starting at 1 or one domain per line in rank order. Use unique lowercase ASCII names of up to 253 bytes. Both LF and CRLF are supported. The format allows up to 1,048,575 ranks and 8,192 distinct encoded suffixes. The memory budget may reject an unusually large or long-name dataset. Allow about 35 MB of temporary disk space to rebuild this snapshot.

**To replace an existing native index**, use `./domains --build new.csv --replace` with the intended destination set through `--index` if needed. The builder verifies the candidate and checks the previous index before replacing it. For the browser, package the new index separately. The existing HTML retains the original snapshot until rebuilt.

When publishing a refreshed release, keep the ZIP, CSV and index together, update the source release from the working source, regenerate the HTML and checksums, and revise the snapshot ID and test expectations. The pinned tests refer to known domains and ranks from list 797ZX.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| The browser displays source text | Save the whole HTML file locally, then open it in a browser with WebAssembly and JavaScript enabled. |
| The CLI cannot open the index | Keep the binary beside the index, check `TRANCO_INDEX` or pass `--index PATH`. |
| An exact lookup misses | Check spelling, subdomains and Punycode. Try a prefix or substring. |
| The helper keeps the current CSV | It intentionally preserves existing data. Use a fresh directory as shown above. |
| A checksum or CSV comparison fails | Check that the CSV, ZIP, index and HTML belong to the same snapshot. Preserve the existing files and rebuild a separate candidate before replacing anything. |
| The CLI and browser disagree | The CLI defaults to exact match. Select **Exact match** in the browser and confirm both copies contain the same snapshot. |
