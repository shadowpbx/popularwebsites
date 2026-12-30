# This folder builds on its own, using the bundled data and the Rust standard library.
SHELL := /bin/bash
.SHELLFLAGS := -eo pipefail -c
RUSTC ?= rustc
# These are direct compiler calls. They have no recursive Make jobs.
unexport MAKEFLAGS MFLAGS
FLAGS := --edition=2021 -C opt-level=3
NATIVE := -C strip=symbols -C panic=abort
ifeq ($(shell uname -s),Linux)
NATIVE += -C target-feature=+crt-static
endif
WASM := --target wasm32-unknown-unknown --crate-type cdylib -C codegen-units=1 \
        -C lto=fat -C strip=symbols -C panic=abort -C link-arg=-zstack-size=131072 \
        -C link-arg=--max-memory=9961472
SOURCE := data/202611.csv.gz
CORE := src/codec.rs src/index.rs
CLI := src/tool.rs src/train.rs $(CORE)
export TMPDIR := $(CURDIR)/.tmp
export TEMP := $(TMPDIR)
export TMP := $(TMPDIR)

.PHONY: all check verify rebuild test html tool names
all: html
html: .tmp/domains.html
tool: .tmp/crux
names: .tmp/crux
	@.tmp/crux names domains.idx

.tmp:
	@mkdir -p "$@"

.tmp/crux: $(CLI) Makefile | .tmp
	@$(RUSTC) $(FLAGS) $(NATIVE) src/tool.rs -o "$@"

.tmp/crux.wasm: src/web.rs $(CORE) Makefile | .tmp
	$(RUSTC) $(FLAGS) $(WASM) --remap-path-prefix="$(CURDIR)=google-crux" src/web.rs -o "$@"

.tmp/bundle: src/bundle.rs web/page.html Makefile | .tmp
	$(RUSTC) $(FLAGS) src/bundle.rs -o "$@"

.tmp/domains.idx: $(SOURCE) .tmp/crux
	gzip -dc $(SOURCE) | .tmp/crux build "$@.part"
	mv "$@.part" "$@"

.tmp/domains.html: domains.idx .tmp/crux.wasm .tmp/bundle
	.tmp/bundle .tmp/crux.wasm domains.idx "$@"

# Build both outputs from the CSV without overwriting the supplied originals.
rebuild: .tmp/domains.idx .tmp/crux.wasm .tmp/bundle
	.tmp/bundle .tmp/crux.wasm .tmp/domains.idx .tmp/domains.html

.tmp/tests: $(CLI) src/tests.rs Makefile | .tmp
	$(RUSTC) $(FLAGS) --test src/tool.rs -o "$@"

test: .tmp/tests
	.tmp/tests

verify: .tmp/crux
	sha256sum -c SHA256SUMS
	gzip -dc $(SOURCE) | .tmp/crux check domains.idx

check: test verify rebuild
	cmp domains.idx .tmp/domains.idx
	cmp domains.html .tmp/domains.html
