# Domain Atlas agent guide

**For search-bar autocomplete, start in [combined/](../combined/README.md).** It searches 1,613,937 hostnames from Tranco and Google CrUX offline. The top-level `./domains` and `domains.html` search Tranco alone. Several folders use the same filenames, so keep the paths together.

[Run a quick check](#run-a-quick-check) · [Pick a version](#pick-a-version) · [Embed autocomplete](#embed-autocomplete) · [Find the source](#find-the-source) · [Build and test](#build-and-test) · [Before handing off](#before-handing-off)

**Working agreement.** Use Rust or C for new program code and Chromium for browser tests. Keep writes, caches, browser profiles and downloads inside this repository unless the user authorizes another location. Use the ignored `.tmp/` directories for scratch files.

## Run a quick check

**Browser.** Open [combined/domains.html](../combined/domains.html) locally in Chromium, or choose **Combined** in the [Fast preview](../preview/domains.html) header. Wait for **Offline ready**. Type `ama`, press ↓ and Enter, and check that the field contains `amazon.com`. Selecting a suggestion fills the field. Opening a result link visits the site. No server, download or build is needed.

**Linux x86-64.** All commands below start at the repository root. On this workstation, enter the existing checkout first. Skip the `cd` if you are already there.

```bash
cd "$HOME/Application/Tools/09 LeanwickExtra/01 Website Links"
git status --short --branch
test -f combined/domains.idx && test -x combined/domains
printf 'ama\nwha\ndocs\n:quit\n' | prlimit --as=9999999 -- ./combined/domains --limit 1
```

Expect these three tab-separated rows from the supplied snapshot.

```text
30	amazon.com	1000
62	whatsapp.com	1000
0	docs.google.com	1000
```

Read each row as **Tranco rank, hostname, CrUX group**. Zero means the source has no entry. The last row means that `docs.google.com` is in CrUX's top 1,000 and has no Tranco position. An unmatched query prints `No match`.

If `combined/` is missing, check the repository root and revision. The published snapshot at `03f9ddb` predates the merge. Use the existing local files or a revision containing `combined/`. Preserve uncommitted work.

## Pick a version

| Task | Entry point | Data and behavior |
| --- | --- | --- |
| Suggest destinations as someone types | [Combined](../combined/domains.html) or `./combined/domains` | Uses both sources. Bare CLI input requests suggestions. |
| Reproduce original Tranco positions | [Tranco](../domains.html) or `./domains` | 1,000,000 ranked names. Bare CLI input requests an exact match. [Tranco API](tranco/README.md) |
| Compare Tranco index layouts | [Fast](../preview/domains.html) and [Compact](../preview/domains-compact.html) | Seven or nine names per block. [Preview guide](../preview/README.md) |
| Browse Chrome origins alphabetically | [Google CrUX](../google-crux/domains.html) | 986,818 normalized names. [CrUX guide](../google-crux/README.md) |
| Investigate C compression or search speed | [C experiments](../experiments/one-mb/README.md) | CrUX-only data. [C and Rust comparison](c-vs-rust.md) |
| Build the independent Tranco release | [release/](../release/README.md) | Includes Tranco source, input and index. Combined has its own build. |

### Useful combined commands

```bash
prlimit --as=9999999 -- ./combined/domains --stats
prlimit --as=9999999 -- ./combined/domains --suggest ama
prlimit --as=9999999 -- ./combined/domains --prefix --tranco --limit 1 ama
prlimit --as=9999999 -- ./combined/domains --exact 'https://WWW.GitHub.com:443/features'
prlimit --as=9999999 -- ./combined/domains --limit 1 'goo*' '*pedia*' '#25'
```

**Best match** promotes likely browsing destinations and can show fewer than five suggestions. `ama` favors `amazon.com`. Switching the table to **Tranco rank** puts `amazonaws.com` first. Service names remain available by exact lookup. Use `--prefix` to bypass the suggestion cutoff, `--alpha` for alphabetical order and `--contains` for a full scan. Quote shell wildcards and ranks. See [all modes and limits](../combined/README.md#run-the-native-search).

## Embed autocomplete

Load the index once. Starting a new process on every keystroke would repeat about 232 ms of loading and validation. For interactive testing, `make -C combined search` keeps the process open until `:quit`. With multiple suggestions the CLI prints consecutive rows without a query separator. Use the library or WebAssembly for one response per edit.

| Deployment | Copy from `combined/` | Total disk | Measured RAM |
| --- | --- | ---: | ---: |
| Standalone browser demo | `domains.html` only | 8.98 MB | 9.44 MB WebAssembly |
| [WebAssembly integration](../combined/README.md#embed-webassembly) | `domains.wasm` and `domains.idx` | 8.82 MB | 9.44 MB WebAssembly |
| Linux process | `domains` and `domains.idx` | 9.21 MB | 9.70 MB peak process RAM |

The database itself occupies **8,723,006 bytes**. Keep each deployed option and its runtime memory below **10,000,000 bytes**. The `prlimit` commands cap the entire Linux search process. WebAssembly caps linear memory at 9,961,472 bytes. Browser, host app and offline build tools need additional memory. The checkout holds several independent copies.

- **Rust** — Use the [`atlas-combined` library example](../combined/README.md#embed-the-rust-library). From the repository root, load `combined/domains.idx`. Keep the bytes alive, open `Index` once and call `index.suggest(text, 5)`. Use `hit.signals.crux()` to get the group displayed to users.
- **WebAssembly** — Pair the module with its own `DUO1` index. Allocate space for the raw file, copy it into memory and call `open_index()`. Expect `1613937`. Pass UTF-8 byte lengths to `suggest` and read the response before the next call. The [demo page](../combined/web/page.html) ignores stale responses and delays full table searches by 65 ms.
- **Performance** — Recorded native autocomplete took 1.60 µs per request on 96 example sites. Exact hits took 1.69 µs in alphabetical order. Chromium updated the list in 0.4 ms at the median before painting. See [workloads, raw measurements and limitations](combined/README.md#speed).

## Find the source

| Change | Edit here |
| --- | --- |
| Ranking, service penalties, exact-name priority or suggestion cutoff | [order.rs](../combined/src/order.rs) and [search.rs](../combined/src/search.rs) |
| URL parsing, modes, pagination or terminal behavior | [query.rs](../combined/src/query.rs), [search.rs](../combined/src/search.rs) and [domains.rs](../combined/src/bin/domains.rs) |
| Source normalization, compression or decoding | [source.rs](../combined/src/source.rs), [build.rs](../combined/src/build.rs), [format.rs](../combined/src/format.rs) and [index.rs](../combined/src/index.rs) |
| Expected results and regression tests | [Search cases](../combined/tests/search.rs), [full source comparison](../combined/tests/source.rs) and [96 example destinations](combined/targets.txt) |
| Combined UI, WebAssembly exports or HTML packaging | [page.html](../combined/web/page.html), [adapter](../combined/web/src/lib.rs) and [bundler](../combined/src/bin/bundle.rs) |
| Links on Fast and Compact | Both use the [preview template](../preview/domain-search/web/page.html) and [preview bundler](../preview/domain-search/web/bundle.rs). Their Combined link is `../combined/domains.html`. [Preview build commands](../preview/domain-search/README.md#rebuild-the-standalone-html) |
| Original Tranco page | [Root template](../domain-search/web/page.html) and [bundler](../domain-search/web/bundle.rs). Keep the matching [release sources](../release/domain-search/web/) in sync when updating the Tranco release. |

Each generated HTML file embeds its own engine and data. Edit the source template and rebundle. Copy `combined/domains.html` byte for byte because it stores packed data using Windows-1252. Saving it as UTF-8 can break the index.

## Build and test

Use Bash and GNU Make on Linux. Run the commands from the repository root. The `-C` and `-f` options select the right Makefile.

**Verify the shipped version without compiling.** The first command checks the combined files, disk sizes, capped searches and full export. Run the other checks from the indicated directories.

```bash
make -C combined verify
sha256sum --check docs/SHA256SUMS
(cd preview && sha256sum --check SHA256SUMS)
(cd google-crux && sha256sum --check SHA256SUMS)
```

**Prepare a dedicated Bash build session.** This workstation has Rust 1.98.1, Clippy, rustfmt and the `x86_64-unknown-linux-musl` and `wasm32-unknown-unknown` target libraries. The exports redirect caches and change `HOME` for the current shell. Use a separate shell to keep your normal Git settings. See [build prerequisites](../combined/README.md#verify-or-rebuild-offline) for other machines.

```bash
export PATH="$HOME/.rustup/toolchains/stable-x86_64-unknown-linux-gnu/bin:$PATH"
mkdir -p .tmp/{scratch,cargo,home}
export TMPDIR="$PWD/.tmp/scratch" TMP="$PWD/.tmp/scratch" TEMP="$PWD/.tmp/scratch"
export CARGO_HOME="$PWD/.tmp/cargo" CARGO_TARGET_DIR="$PWD/.tmp/target"
export CARGO_NET_OFFLINE=true RUSTUP_NO_UPDATE_CHECK=1
unset TRANCO_INDEX
export HOME="$PWD/.tmp/home"
rustc --version
```

**Try a change.** The build writes candidates to `combined/.tmp/`. It uses the existing index, so pass its path explicitly to the candidate executable.

```bash
make -C combined build
prlimit --as=9999999 -- ./combined/.tmp/domains --index combined/domains.idx --limit 1 ama
make -C combined lint test
```

Open `combined/.tmp/domains.html` to test search. Test navigation in the final folder layout because the extra `.tmp/` level changes where relative links point. Check keyboard and touch selection, Escape, URL lookup, `#25`, result sorting, paging and the **Index details** memory figures.

**Reproduce a baseline.** Use these checks on an unchanged snapshot. Intentional code or ranking changes can produce differences. Review them before updating any reference files.

```bash
make -C combined lint check
make -f docs/combined/Makefile score
cmp docs/combined/scores.csv .tmp/combined-tests/scores.csv
cmp docs/combined/prefixes.csv .tmp/combined-tests/prefixes.csv
```

- `make -C combined lint check` rebuilds the database from [Tranco 797ZX](../top-1m.csv) and [November 2026 CrUX](../google-crux/data/202611.csv.gz), checks all names against the sources and compares all four runtime artifacts byte for byte. The standalone CrUX index omits the popularity groups needed for this merge.
- `make -f docs/combined/Makefile time memory exact` records new measurements in `.tmp/combined-tests/`. The [ranking results](combined/README.md#did-suggestions-improve) cover simulated input. Review the shared-name and Tranco-only results as well as the overall score.
- When changing source data, stage a fresh candidate first. `make -C combined rebuild` compares the rebuilt index against the supplied file. `make -C combined web` packages `combined/domains.idx`, so a different candidate index needs an explicit [bundle step](../combined/src/bin/bundle.rs). Record dates, normalization, counts, credits and new checksums with a refreshed dataset.

### Check a rebuilt index before replacing files

Try the newly packed pair in an ignored folder. The bundler creates a new file and refuses to overwrite a previous page. This example uses the pinned snapshots.

```bash
make -C combined build rebuild
stage=$(mktemp -d .tmp/candidate.XXXXXXXX)
combined/.tmp/bundle combined/.tmp/domains.wasm combined/.tmp/domains.idx "$stage/domains.html"
prlimit --as=9999999 -- ./combined/.tmp/domains --index combined/.tmp/domains.idx --stats
wc -c "$stage/domains.html"
```

For the supplied snapshot, expect 1,613,937 names and an 8,976,258-byte page with the recorded toolchain. For a new snapshot, verify its own counts and the same storage and RAM limits. See [data sources and normalization](combined/README.md#two-inputs-one-record-per-name).

## Before handing off

Run `git diff --check` and `git status --short`. Check the relevant manifests again. If a build differs, inspect the snapshot, toolchain and output paths before changing checksums. [Preview checksums](../preview/SHA256SUMS) cover source and documentation as well as the pages. [Combined checksums](../combined/SHA256SUMS) cover the four runtime files.

Keep temporary files out of Git. Limit any requested commit or push to this repository. Report the changed files, checks performed, memory scope and whether anything was pushed.
