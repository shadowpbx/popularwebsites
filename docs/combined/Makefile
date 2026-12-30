# Run as make -f docs/combined/Makefile at the project root on Linux.
SHELL := /bin/bash
.SHELLFLAGS := -eu -o pipefail -c
export LC_ALL := C
export TMPDIR := $(CURDIR)/.tmp/combined-tests
export TMP := $(TMPDIR)
export TEMP := $(TMPDIR)
export CARGO_TARGET_DIR := $(TMPDIR)/target
export CARGO_HOME := $(TMPDIR)/cargo
export CARGO_NET_OFFLINE := true
export RUSTUP_NO_UPDATE_CHECK := 1
D := .tmp/combined-tests
SRC := docs/combined
T := x86_64-unknown-linux-musl
LIB := $(D)/target/$(T)/release
BUILD := cargo build --lib --offline --locked --target $(T) --release --manifest-path
RUST := rustc --edition=2021 -O --target $(T) -C panic=abort -C codegen-units=1 -C strip=symbols -C lto=fat
TR := --extern domain_search=$(LIB)/libdomain_search.rlib
CO := --extern atlas_combined=$(LIB)/libatlas_combined.rlib
PIN := $(if $(CPU),taskset -c $(CPU))
RUN := $(PIN) prlimit --as=9999999 --
.PHONY: all libs score time memory exact
all: score time memory
libs:
	mkdir -p $(D)
	$(BUILD) domain-search/Cargo.toml
	$(BUILD) combined/Cargo.toml

score: libs
	$(RUST) $(TR) $(CO) $(SRC)/evaluate.rs -o $(D)/evaluate
	$(D)/evaluate combined/domains.idx $(D)/prefixes.csv | tee $(D)/scores.csv

time: libs
	$(RUST) $(TR) --cfg tranco $(SRC)/bench.rs -o $(D)/tranco
	$(RUST) $(CO) $(SRC)/bench.rs -o $(D)/combined
	@{ echo engine,sites,batch,calls,mean_us,open_ms; \
	for n in {1..11}; do \
	  if ((n%2)); then names="tranco combined"; else names="combined tranco"; fi; \
	  for name in $$names; do $(RUN) $(D)/$$name $$n; done; \
	done; } | tee $(D)/native.csv

exact: libs
	$(RUST) $(CO) $(SRC)/exact.rs -o $(D)/exact
	$(RUN) $(D)/exact | tee $(D)/exact.csv

memory:
	@mkdir -p $(D)
	@{ echo batch,peak_address_bytes,peak_rss_bytes,final_rss_bytes; \
	for n in {1..11}; do \
	  $(RUN) ./combined/domains --stats --limit 100 --prefix 'a' 'go*' 'm*' '*pedia*' '#1000000' | \
	    awk -v n=$$n '/^Peak address/{a=$$3} /^Peak RAM/{b=$$3} /^Current RAM/{c=$$3} END{if (!a||!b||!c||a>=10000000||b>=10000000) exit 1; print n "," a "," b "," c}'; \
	done; } | tee $(D)/memory.csv
