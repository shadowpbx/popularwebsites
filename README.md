# Domain Atlas

Search **1,000,000 ranked domains offline** from [Tranco list 797ZX](https://tranco-list.eu/list/797ZX), generated on 29 December 2026. The Rust program and the browser page use the same compressed index.

| To do this | Start here |
| --- | --- |
| Try it in a browser | Save [domains.html](https://github.com/shadowpbx/popularwebsites/raw/refs/heads/main/domains.html) and open the file locally. It includes the complete snapshot. |
| Search under a 10 MB RAM budget | Keep [domains](domains) and [top-1m.idx](top-1m.idx) together on x86-64 Linux and run `./domains`. |
| Understand the results, speed and memory | Read the [usage guide and measurements](docs/README.md). |
| Compare the faster and lower-RAM previews | See [preview/](preview/README.md) for both offline pages, the Rust code and the benchmark results. |
| Build from a clean source package | Copy [release/](release/) and follow its [build instructions](release/README.md). |

## Quick start

```sh
git clone https://github.com/shadowpbx/popularwebsites.git
cd popularwebsites
./domains google.com
./domains --limit 3 'goo*'
./domains '*pedia*' '#25'
./domains --stats
```

Run `./domains` without arguments to keep the index loaded. Enter `:quit` to exit. Smaller ranks are more popular. Opening a result in the browser visits that website.

## Measured on the supplied snapshot

The index occupies **5.78 MB**. The native program peaked at **8.05 MB** across seven release benchmark runs. Its median run averaged **0.200 µs** per successful exact lookup with the index loaded. The HTML file uses **7.73 MB** of WebAssembly memory. Chrome adds its own memory costs, so use the native program when the whole process must stay below 10 MB.

See [the full results and test methods](docs/README.md#measurements) for startup, interactive latency, browser overhead and the distinction between memory and disk usage. The [dataset credits](docs/README.md#data-and-attribution) identify the ranking and its providers.
