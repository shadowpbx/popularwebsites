# Domain Atlas source release

This folder can be copied and built on its own. It includes the Rust command-line application, its WebAssembly adapter, the HTML template and bundler, the C download helper, tests, and the complete [Tranco 797ZX](https://tranco-list.eu/list/797ZX) dataset. Generated files go in `build/`. The original snapshot files remain in this directory.

## Quick start

Run these commands in this directory on x86-64 Linux. The tested toolchain was Rust and Cargo 1.98.1. Use GNU Make, Bash and a C17 compiler. Verification also uses `sha256sum`, `unzip`, `cmp` and `prlimit`. The Rust code has no third-party crate dependencies.

```sh
sha256sum --check SHA256SUMS
make
./build/domains --limit 5 --suggest amazon
./build/domains google.com --limit 3 'goo*' '#25'
./build/domains --stats
make verify
make test
```

For an interactive session run `./build/domains`. Use `*pedia*` for a substring, `#25` for a rank, `:stats` for memory and `:quit` to exit. The executable expects `top-1m.idx` beside it. If you set `TRANCO_INDEX`, it will use that path unless you specify `--index PATH`.

| Command | Output or check |
| --- | --- |
| `make` | Builds `build/domains` and `build/download-tranco`, then leaves a copy of the index alongside the search binary. |
| `make verify` | Checks all data hashes, compares the ZIP entry with the CSV, checks all one million lookups and compares the exported CSV byte for byte. |
| `make test` | Runs the library, CLI and browser adapter tests, including the complete Linux memory test and snapshot checks. |
| `make rebuild` | Rebuilds `build/rebuilt.idx` from the CSV and compares it with the included index. |
| `make musl` | Produces the smaller static executable and its index in `build/musl/`. |
| `make web` | Produces a self-contained `build/domains.html` and a reusable `build/domains.wasm` for the supplied `top-1m.idx`. |

The browser and musl targets need their matching Rust standard libraries. If they are missing, install the targets once with rustup. The builds run offline after installation.

```sh
rustup target add wasm32-unknown-unknown x86_64-unknown-linux-musl
make web musl
./build/musl/domains --bench
```

Open `build/domains.html` in a recent browser. Try `goo`, `*pedia*`, or `#25`. The **Index details** dialog reports WebAssembly memory, which excludes the rest of the browser. The native executable is the option tested under a 9,999,999-byte process limit.

The **Autocomplete** page works on its own. For the optional header links, place the [two previews](../preview/README.md) in `preview/` and the [combined page](../combined/domains.html) in `combined/` beside the generated `domains.html`. This source release builds the original Tranco version.

## Use it in a search bar

In **Starts with** mode, type `amazon`. Pick a suggestion by tapping or clicking, or use the arrow keys and Enter. Escape dismisses the list. Selection fills the hostname without opening it.

In Rust, keep a loaded snapshot and its `compact()` index alive. Call `index.suggest("amazon", 5)` for ranked hostname bytes. The first entry is `amazon.com` at rank 30. The unmodified popularity table starts with `amazonaws.com` at rank 3. Suggestions give priority to an exact domain, then a complete first label among the top three matches for a dotless input of at least two characters.

For WebAssembly, instantiate `build/domains.wasm` with no imports, copy the index into the memory returned by `allocate(size)`, then check that `open_index()` returns 1,000,000. For each edit, write at most 8,192 UTF-8 bytes to `query_buffer()`, call `suggest(length, 5)` and read that many bytes at `response_buffer()`. Read each tab-separated rank and hostname before calling again. The response has one row per match and no header. See `domain-search/web/page.html` for an offline example.

## What is included

| Path | Purpose |
| --- | --- |
| `domain-search/src/` | Rust index builder, decoder, input handling, commands and benchmarks |
| `domain-search/tests/` | Integration tests, suggestions, CSV comparisons and the Linux memory check |
| `domain-search/web/` | Rust browser adapter, HTML template, browser controls and Rust packaging tool |
| `domain-search/.cargo/config.toml` | Static GNU/Linux linking and WebAssembly memory settings |
| `download-tranco.c` | Optional Linux downloader and validator using curl and unzip |
| `top-1m.csv.zip`, `top-1m.csv`, `top-1m.idx` | Original archive, ranked CSV and searchable index |
| `SHA256SUMS` | SHA-256 digests of the three data files |

## Data credit

The snapshot is the top million rows of the [29 December 2026 Tranco ranking](https://tranco-list.eu/list/797ZX). The [dated CSV](https://tranco-list.eu/download/797ZX/1000000) was compared byte for byte with the included CSV. The index retains all names and ranks in a compressed representation.

Victor Le Pochat, Tom Van Goethem, Samaneh Tajalizadehkhoob, Maciej Korczyński and Wouter Joosen, [*Tranco: A Research-Oriented Top Sites Ranking Hardened Against Manipulation*](https://doi.org/10.14722/ndss.2019.23386), NDSS 2019.

The ranking draws on the Chrome User Experience Report, Farsight, Majestic, Cloudflare Radar and Cisco Umbrella. See [Tranco’s attribution and provider terms](https://tranco-list.eu/) before redistributing or reusing the data.
