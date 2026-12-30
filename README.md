# Domain Atlas

**Working on this project?** The [agent guide](docs/AGENT_GUIDE.md) starts with an offline check and shows where to edit, rebuild and test each version.

For search-bar suggestions, open [**Combined autocomplete**](combined/domains.html). It searches **1,613,937 distinct names** from Tranco and Google CrUX offline. Try `ama`, `wha` or `docs`. The 8.72 MB index keeps each source’s popularity information separate.

The [original Tranco page](domains.html) and top-level Linux app still use the same **1,000,000 ranked domains** from [Tranco list 797ZX](https://tranco-list.eu/list/797ZX), generated on 29 December 2026.

| To do this | Start here |
| --- | --- |
| Embed combined suggestions | See the [Rust and WebAssembly guide](combined/README.md) and [speed, memory and ranking tests](docs/combined/README.md). |
| Use combined search under a 10 MB process limit | Keep `combined/domains` and `combined/domains.idx` together on Linux x86-64. Run `prlimit --as=9999999 -- ./combined/domains`. |
| Try Tranco autocomplete | Open [domains.html](domains.html) locally. Type `amazon`, then press ↓ and Enter to fill `amazon.com`. |
| Embed Tranco suggestions | Use [domains.wasm](domains.wasm) and [top-1m.idx](top-1m.idx), or call the Rust library. See the [integration guide](docs/tranco/README.md). |
| Search Tranco alone under a 10 MB RAM budget | Keep [domains](domains) and [top-1m.idx](top-1m.idx) together on x86-64 Linux and run `./domains`. |
| Understand the results, speed and memory | Read the [usage guide and measurements](docs/README.md). |
| Compare the two earlier Tranco previews | See [preview/](preview/README.md) for both offline pages, the Rust code and the benchmark results. |
| Build from a clean source package | Copy [release/](release/) and follow its [build instructions](release/README.md). |

## Tranco quick start

```sh
git clone https://github.com/shadowpbx/popularwebsites.git
cd popularwebsites
./domains --limit 5 --suggest amazon
./domains google.com
./domains --limit 3 'goo*'
./domains '*pedia*' '#25'
./domains --stats
```

Run `./domains` without arguments to keep the index loaded. Enter `:quit` to exit. Smaller ranks are more popular. Opening a result in the browser visits that website.

## Original Tranco measurements

The original 5.78 MB index still holds all one million ranks. In the new measurements the native program peaked at **7.73 MB** during the benchmark. WebAssembly used **7.41 MB**. Chromium updated the five-item suggestion list in **0.5 ms** at the median on the test machine, before screen painting. The browser uses additional memory.

See [the full results and test methods](docs/README.md#measurements) for startup, interactive latency and the distinction between engine memory and disk usage. The [dataset credits](docs/README.md#data-and-attribution) identify the ranking and its providers.
