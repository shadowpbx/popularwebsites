# Google CrUX domain search

Open [domains.html](domains.html) locally in a browser with WebAssembly enabled. It contains the complete search engine and database. Search works offline without a server, an account or an installation.

**Copy just the HTML file to search on another device.** Copy this whole directory to keep the source, database, original data and build tools together. The build has no dependency on the Tranco project. When opened from the Faster search preview, the page shows an optional link back to that preview.

## Finding a name

The November 2026 snapshot contains **986,818 distinct names**. Results start in alphabetical order, with digits before letters. Choose a letter to browse a prefix. Choose **All** to clear the filter. Use the sort control to reverse the order.

| Input | What it does |
| --- | --- |
| `facebook` | Shows names beginning with facebook. Select **Look up facebook.com** to narrow the list. |
| `goo*` | Shows 1,447 names beginning with goo. |
| `*pedia*` | Finds 601 names with pedia anywhere in the name. |
| `*.co.uk` | Finds 9,812 names ending in .co.uk. |
| `https://www.github.com/features` | Looks for the exact name github.com. |

Use **Starts with**, **Exact match**, **Contains** or **Ends with** for plain text. The shortcuts above temporarily select the corresponding mode. With a single word in prefix mode, **Look up** offers matching .com, .net and .org names only when present in the database. Press `/` to focus the field and Escape to clear it. Internationalized names use the ASCII spelling stored in CrUX, such as labels beginning with `xn--`.

The copy button copies a bare name. Selecting a name or its arrow opens a recorded address in a new tab. Search stays local. Opening an external link needs a network connection. Entries can change ownership or disappear.

## Where the names come from

Google’s [Chrome UX Report](https://developer.chrome.com/docs/crux/methodology) collects browsing data from eligible Chrome users. This is the worldwide top million from the [November 2026 release](https://developer.chrome.com/docs/crux/release-notes/). We used [Zakir Durumeric’s CSV mirror](https://github.com/zakird/crux-top-lists) of the public BigQuery data. A copy of the [November download](https://raw.githubusercontent.com/zakird/crux-top-lists/main/data/global/202611.csv.gz) is included in [data/202611.csv.gz](data/202611.csv.gz).

The original compressed CSV has 1,000,000 origin rows. Dropping schemes and ports from search keys gives 998,978 hostnames. Folding one leading `www.` when at least two labels remain gives 986,818 names. Other subdomains stay distinct. For example, `www.facebook.com` is searchable as `facebook.com`, while `m.facebook.com` remains separate. Two-label domains such as `www.com` stay intact.

The index omits Google's [rank groups](https://developer.chrome.com/docs/crux/methodology/metrics). When several addresses share one name, the builder prefers HTTPS, then the default port, then the bare hostname. The index keeps compact flags and any required port so the page can reconstruct the selected address. It contains no Tranco data.

**Attribution.** The data comes from the Chrome UX Report by Google, licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). This project normalized and deduplicated hostnames, dropped rank groups, sorted the names and compressed them for search.

## Files and measurements

| Item | Size |
| --- | ---: |
| Original compressed CSV | 8,836,670 bytes |
| [domains.idx](domains.idx), the searchable database | 5,179,455 bytes |
| [domains.html](domains.html), including its own database copy | 7,028,478 bytes |
| Index and runtime lookup tables | 6,008,617 bytes |
| WebAssembly memory in the Chrome test | 6.29 MB |

One MB is 1,000,000 bytes. The browser engine has a 9,961,472-byte WebAssembly memory limit. Browser rendering, the worker and offline rebuilding use additional memory. **Index details** shows the current engine size and last query time.

The Rust engine uses sorted blocks of 16 names. It shares common prefixes, compresses recurring text with a dictionary and Huffman codes, and builds a small lookup table on load. Exact and prefix queries seek directly to a range of names. Contains and suffix queries scan the compressed blocks to count all matches. Search keeps a single page of results.

A local headless Chrome test used three warm-ups and eleven measured searches per term. The median exact lookup of `facebook.com` and prefix lookup of `goo` were below the timer’s 0.1 ms resolution. The medians for `*pedia*` and `*.co.uk` were 37.4 ms and 25.0 ms. These times cover the Rust query and formatting of its first ten results. Typing adds an 80 ms pause before the search starts. Enter and **Search** run immediately.

## Using the database separately

Run these commands inside this directory on Linux with a recent Rust compiler and GNU Make. The Rust tools have no third-party crate dependencies.

```sh
make tool
.tmp/crux find domains.idx 'facebook.com'
.tmp/crux find domains.idx '*pedia*'
make -s names > names.txt
```

The export writes one name per line. The command-line search prints up to ten matches with their source URLs. The supplied search data works directly with the native tool. The tool also builds and verifies the database.

## Rebuilding offline

The build uses GNU Make, Bash, gzip, sha256sum and rustc. The WebAssembly build needs the `wasm32-unknown-unknown` Rust standard library. Rust 1.98.1 was used for the supplied files. With the toolchain installed, all inputs are local. Builds write to the ignored `.tmp/` directory and leave the supplied files untouched.

| Command | Result |
| --- | --- |
| `sha256sum -c SHA256SUMS` | Checks the original archive, database and HTML. |
| `make test` | Runs Rust tests for normalization, sorting, pagination, invalid input and snapshot queries. |
| `make verify` | Checks file hashes and compares every name and link to the original data. |
| `make html` | Packages the existing database and a freshly compiled engine into `.tmp/domains.html`. |
| `make rebuild` | Rebuilds `.tmp/domains.idx` and `.tmp/domains.html` from the original compressed CSV. |
| `make check` | Runs all checks and compares both rebuilt files byte for byte. Compiler differences can change the embedded WebAssembly. |

The [HTML template](web/page.html) contains the styling, controls and browser worker bridge. The [Rust source](src/) contains the encoder, index reader, search logic, command-line tool, WebAssembly adapter, tests and HTML bundler.
