# Build entirely from this directory. All generated files stay under build/.
SHELL := /bin/bash
.SHELLFLAGS := -eu -o pipefail -c
CARGO ?= cargo
RUSTC ?= rustc
CC ?= cc
CARGO_FLAGS := --offline --locked --release
LIMIT := prlimit --as=9999999 --
WASM := wasm32-unknown-unknown
MUSL := x86_64-unknown-linux-musl
unexport TRANCO_INDEX

.PHONY: all native downloader musl web verify test rebuild
all: native downloader

native:
	cd domain-search && $(CARGO) build $(CARGO_FLAGS) --target-dir ../build/cargo
	install -m 755 build/cargo/release/domains build/domains
	cp top-1m.idx build/top-1m.idx

downloader:
	mkdir -p build
	$(CC) -std=c17 -O2 -Wall -Wextra download-tranco.c -o build/download-tranco

musl:
	cd domain-search && $(CARGO) build $(CARGO_FLAGS) --target $(MUSL) --target-dir ../build/cargo
	mkdir -p build/musl
	install -m 755 build/cargo/$(MUSL)/release/domains build/musl/domains
	cp top-1m.idx build/musl/top-1m.idx

web:
	cd domain-search && $(CARGO) build $(CARGO_FLAGS) --manifest-path web/Cargo.toml --target $(WASM) --target-dir ../build/cargo \
		--config "target.$(WASM).rustflags=['--remap-path-prefix=$$(pwd -P)=domain-search']"
	$(RUSTC) --edition=2021 -O domain-search/web/bundle.rs -o build/bundle
	install -m 644 build/cargo/$(WASM)/release/domain_atlas.wasm build/domains.wasm
	build/bundle build/domains.wasm top-1m.idx build/domains.html

verify: native
	sha256sum --check SHA256SUMS
	unzip -p top-1m.csv.zip top-1m.csv | cmp - top-1m.csv
	$(LIMIT) build/domains --check top-1m.csv
	$(LIMIT) build/domains --export | cmp - top-1m.csv

rebuild: native
	$(LIMIT) build/domains --index build/rebuilt.idx --build top-1m.csv --replace
	$(LIMIT) build/domains --index build/rebuilt.idx --check top-1m.csv
	cmp build/rebuilt.idx top-1m.idx

test:
	cd domain-search && $(CARGO) test $(CARGO_FLAGS) --target-dir ../build/cargo -- --include-ignored
	cd domain-search && RUSTFLAGS="" $(CARGO) test $(CARGO_FLAGS) --target-dir ../build/cargo --manifest-path web/Cargo.toml -- --include-ignored
