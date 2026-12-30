# Combined domain autocomplete

[Open domains.html](domains.html) in Chromium. This offline page searches **1,613,937 distinct names** from Tranco and the Chrome UX Report (CrUX). The first few letters favor likely browsing destinations. The results table shows the original popularity signals separately.

Try `ama`, `wha` and `docs`. The first suggestions are `amazon.com`, `whatsapp.com` and `docs.google.com`. Click, tap or use the arrow keys and Enter to fill the field. Escape dismisses the suggestions. Activating a link opens an external HTTPS address. The app records no history and makes no lookup requests.

## Choose one runtime

One MB is 1,000,000 bytes. Each row describes a complete deployment. The HTML file already contains the engine and a copy of the database.

| Use | Files to copy | Disk bytes | Measured memory |
| --- | --- | ---: | ---: |
| Linux x86-64 process | [domains](domains) and [domains.idx](domains.idx) | 9,211,062 | 9,703,424 B peak process RAM |
| Embed in a browser | [domains.wasm](domains.wasm) and [domains.idx](domains.idx) | 8,820,307 | 9,437,184 B WebAssembly memory |
| Offline demo | [domains.html](domains.html) alone | 8,976,258 | 9,437,184 B WebAssembly memory |

**For a hard limit on the entire search process, use the supplied Linux executable under `prlimit`.** WebAssembly has a 9,961,472-byte linear-memory ceiling. Browser code, HTML parsing, the DOM, the worker and host buffers use additional RAM. The development directory contains multiple deployment options, source and tests. Copy one row for a device with a 10 MB storage budget.

Keep the HTML file byte-for-byte intact. The page uses Windows-1252 to store compressed data. Avoid opening and saving it in a text editor. To enable the optional links to the other databases, keep `combined/` alongside `../domains.html` and `../google-crux/domains.html` in their repository layout.

## Run the native search

From this directory on Linux, start one process and send a prefix per line. Enter `:quit` to finish. The executable locates the index beside itself. Use `--index PATH` to select a different combined index.

```sh
prlimit --as=9999999 -- ./domains
```

`make search` runs the same command. For one-off queries, use the examples below.

```sh
./domains --suggest ama wha docs
./domains --exact 'https://WWW.GitHub.com:443/features'
./domains --prefix --limit 10 ama
./domains --prefix --tranco --limit 10 ama
./domains --alpha --prefix goo
./domains --contains pedia
./domains --rank 25
./domains --stats
```

| Option | Behavior |
| --- | --- |
| `--suggest` | Default for a bare prefix. Returns up to five likely completions. A complete hostname wins. |
| `--prefix` | Includes every matching name, with no suggestion threshold. Use `--limit N` for the first 1 to 100 rows. |
| `--tranco` or `--alpha` | Changes full result order to Tranco position or alphabetical order. Names without Tranco ranks come last in Tranco order. |
| `--exact` | Looks for a hostname. HTTP and HTTPS URLs automatically select this mode. A final dot is accepted. |
| `--contains` | Searches anywhere in a name. This scans the database, so use prefix suggestions for typing. |
| `--rank` | Looks up an original Tranco position, from 1 to 1,000,000. |
| `--export` | Streams every record in alphabetical order to standard output. The expanded TSV is 43,177,203 bytes. |

Browser and CLI shortcuts include `goo*`, `*pedia*` and `#25`. Use ASCII Punycode for internationalized names. Output rows are the Tranco position, hostname and CrUX group, separated by tabs. A zero means the corresponding source has no entry. For example, `30  amazon.com  1000` means Tranco rank 30 and CrUX top 1,000. An empty CLI result prints `No match`.

## Embed the Rust library

Use this folder as the local Cargo dependency `atlas-combined`. Keep the raw bytes alive while the index borrows them. Load once at startup and call `suggest` on each edit. A host application needs its own memory allowance.

```rust
use atlas_combined::{load, Index};

fn main() -> std::io::Result<()> {
    let bytes = load("domains.idx")?;
    let index = Index::open(&bytes)?;
    for hit in index.suggest("ama", 5) {
        println!("{}\t{}\t{}", hit.signals.tranco, hit.name, hit.signals.crux());
    }
    Ok(())
}
```

For pages, call `index.query(text, Mode::Prefix, Sort::Relevance, 0, 10)`. Reuse `answer.page.next` as the next cursor while keeping the same query, mode and sort. Track how many rows you displayed and stop at `answer.page.total`. Reset the cursor on a new search. The lower-level `exact` and `prefix` methods expect lowercase ASCII bytes.

## Embed WebAssembly

The [adapter](web/src/lib.rs) has no imports. The [page template](web/page.html) shows the worker, keyboard handling and rendering. Use one instance per open index and serialize calls. This API expects the `DUO1` file in this directory.

1. Instantiate `domains.wasm` and call `allocate(8723006)`. Reject a zero pointer. Copy the raw `domains.idx` bytes into exported `memory` at that offset. Stream chunks into that allocation to avoid keeping a second copy.
2. Call `open_index()` once. Check for `1613937`. A zero means validation failed. Start a fresh instance if the load fails. Refresh memory views after allocations.
3. For each edit, put the UTF-8 bytes at `query_buffer()`. The buffer holds 8,192 bytes. Call `suggest(byteLength, 5)` for a bare prefix of up to 253 bytes. Empty, invalid and unmatched prefixes return zero bytes.
4. Read the returned number of bytes at `response_buffer()` before another call. Each UTF-8 row is `tranco<TAB>hostname<TAB>crux_group<LF>`. Render as plain text. Discard replies for obsolete edits.
5. To display a full page, use `query(length, mode, sort, after, limit)`. Mode 0–3 selects prefix, exact, contains or rank. Sort 0–2 selects best match, alphabetical or Tranco. Start `after` at zero. The first line is `total<TAB>mode<TAB>normalized_query<TAB>next<LF>` or `error<TAB>message`. Subsequent rows use the same format as `suggest`. Treat the cursor as an opaque integer, safe to store as a JavaScript Number. Both calls accept limits from 1 to 100.

The demo asks for suggestions immediately. It waits 65 ms after the last edit to request the table. This keeps the more expensive work off the typing path.

## Verify or rebuild offline

`make verify` checks the [hashes](SHA256SUMS), file sizes, capped native searches and full export. The Linux build uses GNU Make, Bash, GNU coreutils, gzip, util-linux and Rust 1.98.1. There are no third-party Rust dependencies. Install the `x86_64-unknown-linux-musl` and `wasm32-unknown-unknown` standard libraries before rebuilding. Use the source compiler version above to reproduce the packaged executables exactly.

| Command here | Result |
| --- | --- |
| `make build` | Rebuilds the native executable, module and offline page under `.tmp/` using the supplied index. |
| `make rebuild` | Reads the source lists, builds an index in `.tmp/` and checks it against `domains.idx`. |
| `make test` | Runs Rust tests including a separate reference comparison with both source lists. |
| `make lint check` | Checks formatting and Clippy, runs tests and limits, and compares all four rebuilt artifacts byte for byte. |

To rebuild the index or run the source check, keep [top-1m.csv](../top-1m.csv) and [202611.csv.gz](../google-crux/data/202611.csv.gz) at their repository paths. The supplied applications run without these source files. Offline training, building and reference tests use more than 10 MB. See [measurements and reproducible benchmarks](../docs/combined/README.md) for source hashes, ranking rules and tradeoffs.

## Data credits

The snapshot combines [Tranco 797ZX](https://tranco-list.eu/list/797ZX), generated 29 December 2026, and Google's November 2026 [Chrome UX Report](https://developer.chrome.com/docs/crux/methodology), distributed through [Zakir Durumeric's CSV mirror](https://github.com/zakird/crux-top-lists). CrUX data is licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). We normalized origins to hostnames, deduplicated names, retained the most popular CrUX group and combined them with Tranco positions. The suggestion order is local to this project.

Tranco research credit goes to Victor Le Pochat, Tom Van Goethem, Samaneh Tajalizadehkhoob, Maciej Korczyński and Wouter Joosen, [Tranco, NDSS 2019](https://doi.org/10.14722/ndss.2019.23386). See [Tranco's provider terms](https://tranco-list.eu/).
