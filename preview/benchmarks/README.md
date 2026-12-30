# Running the native comparisons

Run from the `preview/` directory on x86-64 Linux, with Rust and its musl target installed. The commands below use the current root executable and source. The recorded preview baseline predates autocomplete. For that baseline, use the root executable and source from commit `03f9ddb385930d2e51e39c024a89ef3651d9407b`. Adjust the CPU number if needed.

```sh
release=..
rustc -O --edition=2021 benchmarks/measure.rs -o measure
rustc -O --edition=2021 benchmarks/interactive.rs -o interactive
ln -s "$release/domains" released
ln -s ./domains whole
ln -s ./top-1m.idx s7.idx
taskset -c 2 ./measure 23 released:compact.idx whole:s7.idx whole:compact.idx
taskset -c 2 ./interactive 5 released:compact.idx whole:s7.idx whole:compact.idx
```

The original measurements used a separate working directory with `top-1m.idx` as the name of the published index. In the preview folder `compact.idx` denotes that same file. Each Rust driver accepts a list of executable names with an optional index after a colon. Alternate rounds run in reverse order. Each child process runs with an address-space limit of 9,999,999 bytes. The interactive test assumes Tranco list 797ZX and compares the output from every repeat with the first program.

## Measure one exact lookup per rank

The following builds two copies of the reference driver. They read the same CSV in batches of 2,048 names, time only calls to the Rust lookup function, then compare each returned rank to the corresponding CSV row.

```sh
target=x86_64-unknown-linux-musl
cargo build --manifest-path "$release/domain-search/Cargo.toml" --offline --locked --release --target "$target" --target-dir ./target-original --lib
cargo build --manifest-path domain-search/Cargo.toml --offline --locked --release --target "$target" --target-dir ./target-preview --lib
rustc --edition=2021 -O -C codegen-units=1 -C panic=abort -C lto=thin -C strip=symbols --target "$target" --extern domain_search="target-original/$target/release/libdomain_search.rlib" benchmarks/pairs.rs -o releasePairs
rustc --edition=2021 -O -C codegen-units=1 -C panic=abort -C lto=fat -C strip=symbols --target "$target" --extern domain_search="target-preview/$target/release/libdomain_search.rlib" benchmarks/pairs.rs -o packedPairs
taskset -c 2 prlimit --as=9999999 -- ./releasePairs compact.idx
taskset -c 2 prlimit --as=9999999 -- ./packedPairs s7.idx
taskset -c 2 prlimit --as=9999999 -- ./packedPairs compact.idx
```

The output fields are the number of verified names, milliseconds to load and validate the index, and mean nanoseconds per lookup. For the published measurements in this preview the order alternated across 23 rounds. Timing depends on CPU frequency, scheduling, cache pressure and other work on the machine. All raw samples are included.
