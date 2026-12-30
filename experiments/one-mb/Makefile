# Run inside experiments/one-mb. Outputs stay in the ignored local .tmp/.
SHELL := /bin/bash
.SHELLFLAGS := -eo pipefail -c
.DELETE_ON_ERROR:
unexport MAKEFLAGS MFLAGS
export LC_ALL := C
export TMPDIR := $(CURDIR)/.tmp
export TMP := $(TMPDIR)
export TEMP := $(TMPDIR)
export RUSTUP_NO_UPDATE_CHECK := 1
CC ?= cc
CLANG ?= clang-18
WASM_LD ?= wasm-ld-18
RUSTC ?= rustc
PIN ?=
ROUNDS ?= 11
CRUX := ../../google-crux
CSV := $(CRUX)/data/202611.csv.gz
PAGE := $(CRUX)/web/page.html
REF := $(CRUX)/domains.idx
CORE := direct.c search.h format.h books.h transport.h
CFLAGS := -O3 -std=c11 -Wall -Wextra -Wpedantic -D_POSIX_C_SOURCE=200809L
NATIVE := -march=native -static -s
WASM := --target=wasm32 -O3 -mno-bulk-memory -mno-sign-ext -mno-multivalue \
        -mno-reference-types -flto -ffreestanding -nostdlib -Wall -Wextra -std=c11 \
        -Wl,--no-entry,--strip-all,--stack-first,-z,stack-size=65536,--max-memory=9961472,--export-memory \
        -Wl,--export=allocate,--export=open_index,--export=directory_size,--export=origins \
        -Wl,--export=query_buffer,--export=response_buffer,--export=query,--export=accept_block \
        -Wl,--export=sample_hits,--export=time_hits
SAN := -O1 -g -fno-omit-frame-pointer -fsanitize=address,undefined -fno-sanitize-recover=all

.PHONY: all native test verify check pack wasm html utf8 rebuild low-memory \
        compare benchmark bench-c archives sanitize standard hashes chromium fast test-fast
all: test
native: .tmp/search
pack: .tmp/domains.cdx
wasm: .tmp/search.wasm
html: .tmp/domains.html
fast: .tmp/domains-fast.html
utf8: .tmp/domains-utf8.html .tmp/domains-fast-utf8.html
rebuild: .tmp/rebuilt.html

.tmp:
	@mkdir -p $@

.tmp/search: runner.c $(CORE) Makefile | .tmp
	$(CC) $(CFLAGS) $(NATIVE) runner.c direct.c -o $@

.tmp/reject: reject.c $(CORE) Makefile | .tmp
	$(CC) $(CFLAGS) reject.c direct.c -o $@

.tmp/prepare: prepare.c rows.h format.h Makefile | .tmp
	$(CC) $(CFLAGS) prepare.c -lm -o $@

.tmp/crux.tsv: .tmp/prepare $(CSV)
	gzip -dc $(CSV) | .tmp/prepare crux > $@

.tmp/tranco.tsv: .tmp/prepare ../../top-1m.csv
	.tmp/prepare tranco < ../../top-1m.csv > $@

.tmp/pack: pack.c rows.h codes.h format.h books.h Makefile | .tmp
	$(CC) $(CFLAGS) pack.c -lm -o $@

.tmp/domains.cdx: .tmp/crux.tsv .tmp/pack
	.tmp/pack .tmp/crux.tsv $@
	cmp domains.cdx $@

.tmp/fast.cdx: .tmp/crux.tsv .tmp/pack
	.tmp/pack .tmp/crux.tsv $@ 8

.tmp/search.wasm: $(CORE) wasm_memory.c Makefile | .tmp
	"$(CLANG)" $(WASM) -fuse-ld="$(WASM_LD)" direct.c wasm_memory.c -o $@

.tmp/bundle: bundle.c rows.h transport.h format.h Makefile | .tmp
	$(CC) $(CFLAGS) bundle.c -o $@

.tmp/domains.html: .tmp/bundle $(PAGE) search.wasm domains.cdx
	.tmp/bundle $(PAGE) search.wasm domains.cdx $@
	cmp domains.html $@

.tmp/domains-fast.html: .tmp/bundle $(PAGE) search.wasm .tmp/fast.cdx
	.tmp/bundle $(PAGE) search.wasm .tmp/fast.cdx $@
	cmp domains-fast.html $@

.tmp/domains-fast-utf8.html: .tmp/bundle $(PAGE) search.wasm .tmp/fast.cdx
	.tmp/bundle $(PAGE) search.wasm .tmp/fast.cdx $@ --utf8

.tmp/domains-utf8.html: .tmp/bundle $(PAGE) search.wasm domains.cdx
	.tmp/bundle $(PAGE) search.wasm domains.cdx $@ --utf8

.tmp/rebuilt.html: .tmp/bundle $(PAGE) .tmp/search.wasm .tmp/domains.cdx
	.tmp/bundle $(PAGE) .tmp/search.wasm .tmp/domains.cdx $@

# The optional comparison page embeds all three indexes and the expected rows.
chromium: .tmp/chromium.html
	@echo 'Open .tmp/chromium.html in Chromium to check and time all three indexes.'

.tmp/chromium.html: chromium.html.in .tmp/crux.tsv .tmp/fast.cdx search.wasm domains.cdx $(REF) $(CRUX)/domains.html Makefile
	{ cat $<; \
	  sed -n 's/^<script id="engine" type="application\/wasm">/<script id="oldWasm" type="application\/wasm">/p' $(CRUX)/domains.html; \
	  for pair in newWasm=search.wasm newDb=domains.cdx fastWasm=search.wasm fastDb=.tmp/fast.cdx \
	      oldDb=$(REF) rows=.tmp/crux.tsv; do \
	    printf '<script id="%s" type="application/octet-stream">' "$${pair%%=*}"; \
	    base64 -w 0 "$${pair#*=}"; \
	    printf '</script>\n'; \
	  done; \
	  printf '</body></html>\n'; \
	} > $@

hashes:
	sha256sum -c SHA256SUMS

verify: .tmp/search .tmp/crux.tsv domains.cdx
	.tmp/search domains.cdx verify .tmp/crux.tsv
	.tmp/search domains.cdx exact .tmp/crux.tsv

.tmp/probes: .tmp/search .tmp/crux.tsv domains.cdx
	.tmp/search domains.cdx probes .tmp/crux.tsv > $@
	printf '%s  %s\n' 2534779118cf4e641eb13f07171788b6af6a47caefce16d5a4aa44211bfd8176 $@ | sha256sum -c -

PREFIX_HASH := 43fb7dcbe13fab6d119b8f90e31df44de4bc300fc2e80d297c8bf6b0f72d0d4d
.tmp/prefixes: .tmp/search .tmp/crux.tsv domains.cdx
	.tmp/search domains.cdx prefixes .tmp/crux.tsv | sha256sum > $@
	grep -q '^$(PREFIX_HASH) ' $@

test: hashes verify .tmp/probes .tmp/prefixes .tmp/reject
	.tmp/reject domains.cdx

low-memory: .tmp/search .tmp/crux.tsv
	prlimit --as=9999999 -- .tmp/search domains.cdx verify .tmp/crux.tsv
	prlimit --as=9999999 -- .tmp/search domains.cdx exact .tmp/crux.tsv
	prlimit --as=9999999 -- .tmp/search domains.cdx stats > .tmp/limited.txt

test-fast: fast low-memory .tmp/search .tmp/probes .tmp/prefixes .tmp/reject
	prlimit --as=9999999 -- .tmp/search .tmp/fast.cdx verify .tmp/crux.tsv
	prlimit --as=9999999 -- .tmp/search .tmp/fast.cdx exact .tmp/crux.tsv
	prlimit --as=9999999 -- .tmp/search .tmp/fast.cdx stats > .tmp/limited-fast.txt
	cmp .tmp/limited.txt .tmp/limited-fast.txt
	.tmp/search .tmp/fast.cdx probes .tmp/crux.tsv | cmp .tmp/probes -
	.tmp/search .tmp/fast.cdx prefixes .tmp/crux.tsv | sha256sum | cmp .tmp/prefixes -
	.tmp/reject .tmp/fast.cdx

check: test low-memory test-fast html rebuild
	cmp search.wasm .tmp/search.wasm
	cmp domains.html .tmp/rebuilt.html

# Only the optional comparison targets build the original Rust engine.
.tmp/original.a: $(CRUX)/src/web.rs $(CRUX)/src/index.rs $(CRUX)/src/codec.rs Makefile | .tmp
	$(RUSTC) --edition=2021 --crate-type staticlib -C opt-level=3 -C target-cpu=native \
	    -C codegen-units=1 -C lto=fat -C panic=abort -C strip=symbols $< -o $@

.tmp/original: runner.c search.h .tmp/original.a Makefile
	$(CC) $(CFLAGS) $(NATIVE) runner.c .tmp/original.a -lpthread -ldl -lm -o $@

compare: .tmp/original .tmp/probes .tmp/prefixes verify
	.tmp/original $(REF) verify .tmp/crux.tsv
	.tmp/original $(REF) exact .tmp/crux.tsv
	.tmp/original $(REF) probes .tmp/crux.tsv > .tmp/original-probes
	cmp .tmp/probes .tmp/original-probes
	.tmp/original $(REF) prefixes .tmp/crux.tsv | sha256sum | cmp .tmp/prefixes -

bench-c: .tmp/search .tmp/crux.tsv
	$(PIN) .tmp/search domains.cdx bench .tmp/crux.tsv $(ROUNDS) | tee .tmp/bench-c.txt

benchmark: .tmp/original .tmp/search .tmp/crux.tsv .tmp/fast.cdx
	$(PIN) .tmp/original $(REF) bench .tmp/crux.tsv $(ROUNDS) > .tmp/bench-rust.txt
	$(PIN) .tmp/search domains.cdx bench .tmp/crux.tsv $(ROUNDS) > .tmp/bench-c.txt
	$(PIN) .tmp/search .tmp/fast.cdx bench .tmp/crux.tsv $(ROUNDS) > .tmp/bench-fast.txt
	diff <(cut -d' ' -f1,2,4 .tmp/bench-rust.txt) <(cut -d' ' -f1,2,4 .tmp/bench-c.txt)
	diff <(cut -d' ' -f1,2,4 .tmp/bench-rust.txt) <(cut -d' ' -f1,2,4 .tmp/bench-fast.txt)
	@printf 'case\tround\toriginal_us\tcompact_us\tfast_us\toutput_bytes\n' > .tmp/benchmarks.tsv
	@paste <(cut -d' ' -f1,2,3 .tmp/bench-rust.txt) <(cut -d' ' -f3 .tmp/bench-c.txt) \
	    <(cut -d' ' -f3,4 .tmp/bench-fast.txt) | tr ' ' '\t' >> .tmp/benchmarks.tsv
	@echo 'Median microseconds per API call'
	@printf '%-12s %12s %12s %12s\n' Query Original Compact Fast
	@for op in hit miss prefix page contains suffix end absent common deep; do \
	    printf '%-12s' "$$op"; \
	    for which in rust c fast; do \
	        printf ' %12.3f' "$$(grep "^$$op " .tmp/bench-$$which.txt | cut -d' ' -f3 | sort -n | sed -n "$$((($(ROUNDS)+1)/2))p")"; \
	    done; echo; \
	done

.tmp/learn: learn.c rows.h format.h model.h range.h Makefile | .tmp
	$(CC) $(CFLAGS) -march=native learn.c -lm -o $@

archives: .tmp/learn .tmp/crux.tsv .tmp/tranco.tsv
	for db in crux tranco; do \
	    $(PIN) .tmp/learn pack $$db .tmp/$$db.tsv .tmp/$$db.lm 26 1; \
	    /usr/bin/time -f 'Unpack %e seconds, peak %M KiB' $(PIN) .tmp/learn unpack .tmp/$$db.lm .tmp/$$db.decoded; \
	    cmp .tmp/$$db.tsv .tmp/$$db.decoded; \
	    sha256sum .tmp/$$db.lm; \
	done

standard: | .tmp
	for file in $(REF) ../../top-1m.idx; do \
	    base=.tmp/$$(basename "$$file"); \
	    xz -T1 -9e -c "$$file" > "$$base.xz"; \
	    zstd -T1 -q --ultra -22 -c "$$file" > "$$base.zst"; \
	    xz -dc "$$base.xz" | cmp "$$file" -; \
	    zstd -dc "$$base.zst" | cmp "$$file" -; \
	    wc -c "$$file" "$$base.xz" "$$base.zst"; \
	done

sanitize: .tmp/crux.tsv .tmp/probes .tmp/fast.cdx
	$(CC) $(CFLAGS) $(SAN) reject.c direct.c -o .tmp/safe-open
	$(CC) $(CFLAGS) $(SAN) runner.c direct.c -o .tmp/safe-search
	.tmp/safe-open domains.cdx
	.tmp/safe-search domains.cdx verify .tmp/crux.tsv
	.tmp/safe-search domains.cdx exact .tmp/crux.tsv
	.tmp/safe-search domains.cdx probes .tmp/crux.tsv > .tmp/safe-probes
	cmp .tmp/safe-probes .tmp/probes
	.tmp/safe-open .tmp/fast.cdx
	.tmp/safe-search .tmp/fast.cdx verify .tmp/crux.tsv
	.tmp/safe-search .tmp/fast.cdx exact .tmp/crux.tsv
	.tmp/safe-search .tmp/fast.cdx probes .tmp/crux.tsv | cmp .tmp/probes -
