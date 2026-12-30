# Rebuilds never overwrite the shipped index or demo.
SHELL := /bin/bash
.SHELLFLAGS := -eo pipefail -c
.DELETE_ON_ERROR:
unexport MAKEFLAGS MFLAGS
export LC_ALL := C
export TMPDIR := $(CURDIR)/.tmp
export TMP := $(TMPDIR)
export TEMP := $(TMPDIR)
export CARGO_HOME := $(CURDIR)/.tmp/cargo
export CARGO_TARGET_DIR := $(CURDIR)/.tmp/target
export CARGO_NET_OFFLINE := true
export RUSTUP_NO_UPDATE_CHECK := 1
CARGO := cargo
FLAGS := --offline --locked --release
NATIVE := x86_64-unknown-linux-musl
WASM := wasm32-unknown-unknown
TR := ../top-1m.csv
CR := ../google-crux/data/202611.csv.gz
CORE := $(wildcard src/*.rs src/build/*.rs) Cargo.toml Cargo.lock .cargo/config.toml Makefile
RUN := prlimit --as=9999999 --
.PHONY: all build native web rebuild test verify limits lint check search
all: verify
search:
	$(RUN) ./domains
.tmp:
	mkdir -p .tmp

.tmp/domains: $(CORE) src/bin/domains.rs | .tmp
	$(CARGO) build $(FLAGS) --target $(NATIVE) --bin domains
	cp .tmp/target/$(NATIVE)/release/domains $@

.tmp/domains.wasm: $(CORE) web/Cargo.toml web/src/lib.rs web/wire.rs | .tmp
	$(CARGO) build $(FLAGS) --target $(WASM) -p atlas-combined-web \
	  --config "target.$(WASM).rustflags=['--remap-path-prefix=$(CURDIR)=combined']"
	install -m 644 .tmp/target/$(WASM)/release/atlas_combined_web.wasm $@

.tmp/pack: $(CORE) src/bin/pack.rs | .tmp
	$(CARGO) build $(FLAGS) --bin pack
	cp .tmp/target/release/pack $@

.tmp/bundle: $(CORE) src/bin/bundle.rs web/wire.rs web/page.html | .tmp
	$(CARGO) build $(FLAGS) --bin bundle
	cp .tmp/target/release/bundle $@

.tmp/domains.idx: .tmp/pack $(TR) $(CR)
	gzip -dc "$(CR)" | .tmp/pack "$(TR)" "$@.$$$$.part" && mv "$@.$$$$.part" "$@"

.tmp/domains.html: .tmp/bundle .tmp/domains.wasm domains.idx
	.tmp/bundle .tmp/domains.wasm domains.idx ".tmp/page.$$$$.html" && mv ".tmp/page.$$$$.html" "$@"

native: .tmp/domains
web: .tmp/domains.wasm .tmp/domains.html
build: native web
rebuild: .tmp/domains.idx
	cmp domains.idx .tmp/domains.idx

# Test each runtime distribution separately. A database plus its executable
# or WASM must fit in 10 decimal MB, as must the self-contained browser file.
limits:
	test "$$(stat -c %s domains.html)" -lt 10000000
	test "$$(($$(stat -c %s domains.idx)+$$(stat -c %s domains)))" -lt 10000000
	test "$$(($$(stat -c %s domains.idx)+$$(stat -c %s domains.wasm)))" -lt 10000000
	$(RUN) ./domains --stats
	$(RUN) ./domains --stats --limit 100 --prefix a 'go*' 'm*' '*pedia*' '#1000000' | tail -6
	$(RUN) ./domains --tranco --prefix --limit 100 '*' >/dev/null
	$(RUN) ./domains --alpha --prefix --limit 100 'www.' >/dev/null
	$(RUN) ./domains --suggest ama wha fb ez goo docs
	$(RUN) ./domains --export | sha256sum | grep -F 5ce176d1f819da7d440421506aff699a8c7a8288991932cd870b3fd7f2550b85

verify: limits
	sha256sum --check SHA256SUMS

test: | .tmp
	$(CARGO) test $(FLAGS) --workspace
	$(CARGO) test $(FLAGS) --test source -- --ignored --nocapture
lint: | .tmp
	$(CARGO) fmt --all -- --check
	$(CARGO) clippy $(FLAGS) --workspace --all-targets -- -D warnings

check: build rebuild test verify
	cmp domains .tmp/domains
	cmp domains.wasm .tmp/domains.wasm
	cmp domains.html .tmp/domains.html
