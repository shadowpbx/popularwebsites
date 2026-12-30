# Offline search for the Tranco top million

See the [project guide and measurements](../docs/README.md) for the dataset, benchmarks and memory limits. The [source release](../release/README.md) can be built independently.

## Test in a browser

Double-click [domains.html](../domains.html). The file includes the complete ranked list and the Rust search engine compiled to WebAssembly. It works offline without a server or an installation. Browser JavaScript connects the controls to the engine. Opening a result in a new tab visits that website.

Type `goo` for up to five ranked suggestions. Choose with ↑ or ↓ and press Enter to fill the field. Escape dismisses suggestions. Try `*pedia*` or `#25` for other modes. Choose **Exact match** for a full hostname or a pasted URL. The **Index details** panel shows search timing and the engine's memory. The 10 MB cap applies to WebAssembly linear memory. The browser and its page rendering use additional RAM.

## Run in a terminal

The ready-to-run Linux x86-64 program `domains` and its `top-1m.idx` file are one folder above this README. Keep them together. Those two files are sufficient for offline searches. The original CSV and ZIP are separate source copies.

```sh
# From the repository root
./domains
```

Enter a query per line. Type `:stats` for memory use, `:help` for commands, and `:quit` to leave. The program validates and loads the index once per session. Reuse the prompt or pipe queries into a single process for fast repeated searches.

| Query | Result |
| --- | --- |
| `google.com` | Exact match and popularity rank |
| `https://Google.com:443/path` | Same hostname lookup |
| `:suggest amazon` | Autocomplete starting with `amazon.com`, followed by `amazonaws.com` |
| `goo*` | Ten most popular names starting with `goo` |
| `*pedia*` | Ten most popular names containing `pedia` |
| `#25` | The domain at rank 25 |
| `*` | The top ten domains |

Each result contains the rank and the domain separated by a tab. Rank 1 is the most popular. The stored names omit URL schemes, ports, paths, and credentials. Subdomains remain distinct. Enter international names in ASCII Punycode. No network connection is used.

## Shell commands

Quote wildcards and rank queries in the shell. The limit can be 1 through 1,000.

```sh
./domains google.com github.com 'https://example.com/path'
./domains --limit 5 --suggest amazon
./domains --limit 5 'goo*'
./domains --alpha --prefix goo
./domains --contains pedia
./domains --rank 25
printf 'google.com\ngoo*\n#25\n:stats\n' | ./domains
./domains --stats
./domains --bench
```

## Memory and speed

The supplied snapshot has 1,000,000 ranked domains. Its index is 5,782,309 bytes. Search holds about 6.90 MB of index data in RAM, **included in** the roughly 8 MB measured for the complete supplied process. One MB is 1,000,000 bytes. On Linux, `--stats` reads current and peak resident memory from `/proc/self/status`. Memory use can vary with the build, system and snapshot.

The following commands enforce a limit of 9,999,999 bytes on the process's entire virtual address space, including startup. The CSV check performs an exact lookup at every rank. The export comparison verifies the original CRLF file byte for byte.

```sh
prlimit --as=9999999 -- ./domains --check top-1m.csv
prlimit --as=9999999 -- ./domains --bench
prlimit --as=9999999 -- ./domains --export | cmp - top-1m.csv
```

The benchmark times 200,000 shuffled exact hits, 100,000 generated misses and 20,000 short alphabetical prefix queries for this snapshot. It excludes startup, sample preparation and terminal output. Popularity sorting uses rank bounds to skip blocks. Short prefixes can use a cache of 8,192 ranked pointers. Rare substring searches and ranks beyond the cache can scan the full list. Alphabetical prefixes can stop at the requested limit.

## Export and update

```sh
./domains --export > ranked-copy.csv
./domains --list > names.txt
./domains --build top-1m.csv --index copy.idx
./domains --index copy.idx --check top-1m.csv
```

Use `--index PATH` or set `TRANCO_INDEX` to select a different index. The default is `top-1m.idx` next to the executable. To update it from a new CSV, run `./domains --build new.csv --replace`. The builder verifies the new index before replacing a valid previous one. It uses small sorted runs on disk during rebuilding. Allow about 35 MB of temporary space for this snapshot.

Input can be a headerless `rank,domain` CSV numbered consecutively from 1, or one lowercase ASCII domain per line in rank order. LF and CRLF are supported. Names must be unique and at most 253 bytes. The format supports up to 1,048,575 ranks, 8,192 distinct encoded suffixes and a bounded index size. A list with substantially longer names may exceed the memory budget and be rejected.

## Rust source

The code uses the Rust standard library and forbids unsafe code. From the folder containing the executable, use a recent stable Rust toolchain. The project config selects static linking on x86-64 GNU/Linux. The supplied smaller executable uses the musl target.

```sh
cd domain-search
cargo build --offline --release
cargo test --offline
cargo test --offline --release -- --include-ignored
RUSTFLAGS="" cargo test --offline --release --manifest-path web/Cargo.toml -- --include-ignored
target/release/domains --index ../top-1m.idx --stats
```

The full test needs Linux, `prlimit`, and the original `../top-1m.csv`. It runs the release executable under the memory limit for creation, replacement, verification, searching, benchmarking and export. The compiler and test runner run separately.

For the smaller static build, use a toolchain with the musl standard library installed.

```sh
rustup target add x86_64-unknown-linux-musl
cargo build --offline --release --target x86_64-unknown-linux-musl
target/x86_64-unknown-linux-musl/release/domains --index ../top-1m.idx --stats
```

### Rebuild the standalone HTML

The page contains a snapshot of `top-1m.idx`. Rebuild the HTML after changing the index. From the `domain-search` directory, use the following commands with a recent Rust toolchain. Adding the WebAssembly target only needs to be done once.

```sh
rustup target add wasm32-unknown-unknown
cargo build --offline --release --manifest-path web/Cargo.toml --target wasm32-unknown-unknown \
  --config "target.wasm32-unknown-unknown.rustflags=['--remap-path-prefix=$(pwd -P)=domain-search']"
rustc --edition=2021 -O web/bundle.rs -o web/target/bundle
install -m 644 web/target/wasm32-unknown-unknown/release/domain_atlas.wasm ../domains.wasm
web/target/bundle ../domains.wasm ../top-1m.idx ../domains.html
```

The source template lives in `web/page.html`. The Rust bundler embeds the engine and index into the final file. The ready-to-open file is `../domains.html`.

### Autocomplete integration

Open the snapshot once with `domain_search::load` and `snapshot.compact()`. Call `index.suggest(text, 5)` on edits. The [integration guide](../docs/tranco/README.md) covers ranking, the standalone WebAssembly interface and the timing data.

### Index format

The first three characters select a bucket. Each bucket holds alphabetically sorted blocks of up to nine names. Names share common prefixes and use Huffman codes for suffixes and recurring text fragments. Each rank uses 20 bits. Startup checks a CRC, validates record order and rank uniqueness, and builds a small block directory. Queries read the relevant blocks directly. Export reconstructs popularity order in batches of 32,768 pointers to keep RAM bounded.
