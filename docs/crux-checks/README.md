# Reproduce the CrUX exact search experiment

[Return to the C and Rust comparison](../c-vs-rust.md) · [Exact-hit timings](exact.tsv) · [Decoder counts](records.tsv) · [Rust test patch](rust-reuse.patch)

The aim is to separate two effects. Can Rust speed up by keeping the match it just decoded? How much does checkpoint spacing matter with one C reader? The middle C build and the Rust patch are temporary controls. The standalone browser pages use the original engines.

| Label | Database and reader | Median µs per exact hit | Decodes per 32,768 hits |
| --- | --- | ---: | ---: |
| `rust` | Original Rust and CRX1 | 1.001660 | 977,020 |
| `reuse` | Same CRX1, Rust reuses the matching address | 0.752857 | 422,045 |
| `compact` | C and CDX7, checkpoint every 32 names | 0.748222 | 562,170 |
| `c16` | Same C reader, checkpoint every 16 names | 0.523073 | 308,024 |
| `fast` | Same C reader, checkpoint every 8 names | 0.428867 | 186,322 |

The patch changes the nonempty exact query path only. It checks the next checkpoint when the match falls on a block boundary, preserves pagination and uses the matched address to reconstruct the URL. The prefix path still uses the original search logic. The three C databases were encoded independently at their respective spacings. Their compressed bytes and lookup table sizes differ.

## 1. Build and check the controls

Run the following Bash blocks in order from the repository root on Linux. In addition to the [native build tools](../../experiments/one-mb/README.md), use GNU patch, sed, diffutils, util-linux and Rust. The recorded run used an Intel Core i7-13700K, GCC 13.3 and rustc 1.98.1 on x86-64. Set `RUSTC` before the first block to select a compiler.

All generated files stay under `experiments/one-mb/.tmp/`. Apply the patch only to the copy created below. Each added reader must reproduce the normalized rows, all 986,818 exact responses, the query probes and the prefix checksum before timing.

```bash
set -eo pipefail
cd experiments/one-mb
mkdir -p .tmp
export TMPDIR="$PWD/.tmp" TMP="$PWD/.tmp" TEMP="$PWD/.tmp"
export RUSTC="${RUSTC:-rustc}"
make hashes native fast test-fast compare

d=.tmp/why
ref=../../google-crux/domains.idx
mkdir -p "$d/reuse"
cp ../../google-crux/src/{codec,index,web}.rs "$d/reuse/"
patch --batch --fuzz=0 "$d/reuse/index.rs" < ../../docs/crux-checks/rust-reuse.patch
.tmp/pack .tmp/crux.tsv "$d/control-16.cdx" 16
"$RUSTC" --edition=2021 --crate-type staticlib -C opt-level=3 -C target-cpu=native \
    -C codegen-units=1 -C lto=fat -C panic=abort -C strip=symbols "$d/reuse/web.rs" -o "$d/reuse.a"
cc -O3 -std=c11 -Wall -Wextra -Wpedantic -D_POSIX_C_SOURCE=200809L -march=native -static -s \
    runner.c "$d/reuse.a" -lpthread -ldl -lm -o "$d/search-reuse"

verify_reader() {
  "$1" "$2" verify .tmp/crux.tsv
  "$1" "$2" exact .tmp/crux.tsv
  "$1" "$2" probes .tmp/crux.tsv | cmp .tmp/probes -
  "$1" "$2" prefixes .tmp/crux.tsv | sha256sum | cmp .tmp/prefixes -
}
verify_reader "$d/search-reuse" "$ref"
verify_reader .tmp/search "$d/control-16.cdx"
```

## 2. Time the uninstrumented readers

Each [native harness](../../experiments/one-mb/runner.c) process does one warm-up and eleven timed rounds. Each hit round uses the same 32,768 shuffled sample names, rotating the starting point. Database opening and sample preparation are outside the timed loop. The commands rotate the running order across five trials and check that every engine returns the same total output bytes per workload. The verification in step 1 checks content separately.

Replace CPU 2 with an available core if necessary. The final loop prints the median of the five trial medians in microseconds per query. The saved [exact.tsv](exact.tsv) contains the hit measurements from all 55 timed rounds per build. Times vary with CPU, load and compiler.

```bash
export LC_ALL=C
mkdir -p "$d/time"
names=(rust reuse compact c16 fast)
programs=(.tmp/original "$d/search-reuse" .tmp/search .tmp/search .tmp/search)
inputs=("$ref" "$ref" domains.cdx "$d/control-16.cdx" .tmp/fast.cdx)
for ((trial=0; trial<5; trial++)); do
  for ((pos=0; pos<5; pos++)); do
    i=$(( (trial+pos)%5 ))
    name=${names[i]}
    taskset -c 2 "${programs[i]}" "${inputs[i]}" bench .tmp/crux.tsv 11 \
      > "$d/time/$name-$trial.txt" 2> "$d/time/$name-$trial.log"
    diff <(cut -d' ' -f1,2,4 "$d/time/rust-0.txt") <(cut -d' ' -f1,2,4 "$d/time/$name-$trial.txt")
    printf '%d %s ' "$trial" "$name"
    grep '^hit ' "$d/time/$name-$trial.txt" | cut -d' ' -f3 | sort -n | sed -n '6p'
  done
done

{
  printf 'trial\tround\trust_us\treuse_us\tcompact_us\tc16_us\tfast_us\n'
  for trial in {0..4}; do
    paste <(grep '^hit ' "$d/time/rust-$trial.txt" | cut -d' ' -f2,3 | tr ' ' '\t') \
          <(grep '^hit ' "$d/time/reuse-$trial.txt" | cut -d' ' -f3) \
          <(grep '^hit ' "$d/time/compact-$trial.txt" | cut -d' ' -f3) \
          <(grep '^hit ' "$d/time/c16-$trial.txt" | cut -d' ' -f3) \
          <(grep '^hit ' "$d/time/fast-$trial.txt" | cut -d' ' -f3) |
    sed "s/^/$trial\t/"
  done
} > "$d/exact.tsv"

for name in rust reuse compact c16 fast; do
  printf '%-10s ' "$name"
  for trial in {0..4}; do
    grep '^hit ' "$d/time/$name-$trial.txt" | cut -d' ' -f3 | sort -n | sed -n '6p'
  done | sort -n | sed -n '3p'
done
```

## 3. Count records independently

This block instruments local copies of [Rust `Index::read`](../../google-crux/src/index.rs) and [C `read_name`](../../experiments/one-mb/direct.c). Each call counts once, including repeated decoding of the same name or a checkpoint. Resetting the counter after the index opens excludes validation. Calling `bench` with zero timed rounds runs the warm-up batch once for each of the three selected cases. These binaries are for counting only.

The columns in [records.tsv](records.tsv) give totals for exact hits, misses made by appending `.invalid`, and three-character prefix lookups. Divide each by 32,768 for the per-query average. The final `cmp` should produce no output for the recorded sources and data.

```bash
mkdir -p "$d/count"
sed '/^static inline bool read_name(/i\
static uint64_t reads;\
uint64_t take_reads(void) { uint64_t n = reads; reads = 0; return n; }
     /^static inline bool read_name(/a\    ++reads;' direct.c > "$d/count/direct.c"
sed '/^static void bench(/i\extern uint64_t take_reads(void);
     /for (unsigned mode = 0; mode < 10;/s/< 10;/< 3;/
     /double start = now();/a\            take_reads();
     /double us = (now() - start)/i\            printf("%s %u %llu %zu\\n", names[mode], reps, (unsigned long long)take_reads(), bytes);' \
  runner.c > "$d/count/runner.c"

cp ../../google-crux/src/{web,codec}.rs "$d/count/"
cat >> "$d/count/web.rs" <<'RS'
static READS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
#[unsafe(no_mangle)]
pub extern "C" fn take_reads() -> u64 {
    READS.swap(0, std::sync::atomic::Ordering::Relaxed)
}
RS

driver=(cc -std=c11 -O2 -D_POSIX_C_SOURCE=200809L -I. "$d/count/runner.c")
"${driver[@]}" "$d/count/direct.c" -o "$d/count/c"
for name in rust reuse; do
  src=../../google-crux/src
  if [[ $name == reuse ]]; then src="$d/reuse"; fi
  sed '/^    fn read(&self, bits: /a\        crate::READS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);' \
    "$src/index.rs" > "$d/count/index.rs"
  "$RUSTC" --edition=2021 --crate-type staticlib -C opt-level=3 -C panic=abort \
    "$d/count/web.rs" -o "$d/count/$name.a"
  "${driver[@]}" "$d/count/$name.a" -lpthread -ldl -lm -o "$d/count/$name"
done

count_reads() {
  "$d/count/$2" "$3" bench .tmp/crux.tsv 0 > "$d/count/$1.txt"
  printf '%s\t32768\t' "$1"
  cut -d' ' -f3 "$d/count/$1.txt" | paste -sd '\t' -
}
{
  printf 'variant\tqueries\thit_reads\tmiss_reads\tprefix_reads\n'
  count_reads rust rust "$ref"
  count_reads reuse reuse "$ref"
  count_reads compact c domains.cdx
  count_reads c16 c "$d/control-16.cdx"
  count_reads fast c .tmp/fast.cdx
} | tee "$d/records.tsv"
cmp "$d/records.tsv" ../../docs/crux-checks/records.tsv
```
