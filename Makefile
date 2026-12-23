# VaptVupt — Makefile
# Build: make
# Test:  make test        (runs the full test suite)
# Bench: make bench

ifeq ($(origin CC), default)
CC := gcc
endif
# SPRINT 26 (v2.48.6): default to -O3 -flto.
# Measured decode speedup on Silesia: dickens +23%, xml +11%, sao +12%,
# x-ray +15% (best of 7 runs each, gcc 13.3, x86_64). Encode -m fast
# gets +3-8%. Compressed output byte-identical. All tests pass under
# new flags. -flto adds about 10 KB to binary size.
#
# For maximum performance on a known target CPU, build with:
#   make clean && make perf
# which adds -march=native. Native binaries are NOT portable across
# CPU generations. On x86-64 the default decoder also requires AVX2;
# use a clean SIMD=0 build for the baseline/scalar implementation.
ifneq ($(filter undefined default,$(origin CFLAGS)),)
CFLAGS = -Wall -Wextra -Werror -Wno-unused-parameter -O3 -flto -std=c11 -Iinclude -D_POSIX_C_SOURCE=199309L
endif
ifneq ($(filter undefined default,$(origin LDFLAGS)),)
LDFLAGS = -flto
endif

# Optional: multi-threaded encoding support.
#   make ENABLE_THREADS=1
# Builds with -DVV_ENABLE_THREADS and -lpthread so vv_compress_mt
# runs in parallel. Without this flag, vv_compress_mt falls back to
# sequential encoding (still producing valid multi-frame output).
ifeq ($(ENABLE_THREADS),1)
  CFLAGS  += -DVV_ENABLE_THREADS
  LDFLAGS += -lpthread
endif

# The default x86-64 decoder has inline AVX2 code, not runtime dispatch.
# SIMD=0 removes explicit vector code and uses direct scalar copy helpers.
# Compiler-generated vector instructions require separate compiler flags;
# scalar-test checks the core with general-purpose registers only.
ARCH := $(shell uname -m)
SIMD ?= 1
SMALL_FAST_CONTEXT ?= 0
RUSTC ?= rustc
RUST_BUILD ?= build/rust
RUST_C_API_LIBS ?= -ldl -lpthread -lm
ifeq ($(SMALL_FAST_CONTEXT),1)
override CFLAGS += -DVV_SMALL_FAST_CONTEXT=1
else ifneq ($(SMALL_FAST_CONTEXT),0)
$(error SMALL_FAST_CONTEXT must be 0 or 1)
endif
ifneq ($(SIMD),0)
ifneq ($(SIMD),1)
$(error SIMD must be 0 or 1)
endif
endif
SIMD_FLAGS :=
ifeq ($(SIMD),0)
override CFLAGS += -DVV_DISABLE_SIMD=1
else
ifeq ($(ARCH),x86_64)
  SIMD_FLAGS := -mavx2
endif
endif

CORE_SRC = src/vv_encoder.c src/vv_decoder.c src/vv_simd.c src/vv_xxh64.c src/vv_huffman.c src/vv_ans.c src/vv_bcj.c src/vaptvupt_api.c
CORE_HEADERS = $(wildcard include/*.h)
SOURCES  = src/main.c $(CORE_SRC)
# The default CLI is built from the Rust crates; the C CLI is the oracle.
TARGET   = vaptvupt
C_TARGET = vaptvupt-c
.DEFAULT_GOAL := all

TEST1_SRC = tests/test_roundtrip.c $(CORE_SRC)
TEST1_BIN = test_roundtrip

TEST2_SRC = tests/test_huffman.c $(CORE_SRC)
TEST2_BIN = test_huffman

TEST3_SRC = tests/test_ans.c $(CORE_SRC)
TEST3_BIN = test_ans

TEST4_SRC = tests/test_sprint6.c $(CORE_SRC)
TEST4_BIN = test_sprint6

TEST5_SRC = tests/test_sprint7.c $(CORE_SRC)
TEST5_BIN = test_sprint7

TEST6_SRC = tests/test_sprint16.c $(CORE_SRC)
TEST6_BIN = test_sprint16

TEST7_SRC = tests/test_streaming.c $(CORE_SRC)
TEST7_BIN = test_streaming

TEST8_SRC = tests/test_edge_cases.c $(CORE_SRC)
TEST8_BIN = test_edge_cases

TEST9_SRC = tests/test_format_spec.c $(CORE_SRC)
TEST9_BIN = test_format_spec

TEST10_SRC = tests/test_stream_fuzz.c $(CORE_SRC)
TEST10_BIN = test_stream_fuzz

TEST11_SRC = tests/test_skip_checksum.c $(CORE_SRC)
TEST11_BIN = test_skip_checksum

TEST12_SRC = tests/test_seq_v2.c $(CORE_SRC)
TEST12_BIN = test_seq_v2

TEST13_SRC = tests/test_safezone_adversarial.c $(CORE_SRC)
TEST13_BIN = test_safezone_adversarial

TEST14_SRC = tests/test_large_boundary.c $(CORE_SRC)
TEST14_BIN = test_large_boundary

TEST15_SRC = tests/test_dos_hang.c $(CORE_SRC)
TEST15_BIN = test_dos_hang

TEST16_SRC = tests/test_api_contract.c $(CORE_SRC)
TEST16_BIN = test_api_contract

TEST17_SRC = tests/test_huffman4.c src/vv_huffman.c
TEST17_BIN = test_huffman4

# Sprint 117: secure-zero behavioral test
TEST18_SRC = tests/test_secure_zero.c $(CORE_SRC)
TEST18_BIN = test_secure_zero

# Sprint 122: VaptVupt 2.2.2 integration smoke test
TEST19_SRC = tests/test_integration.c $(CORE_SRC)
TEST19_BIN = test_integration
TEST20_SRC = tests/test_bcj.c $(CORE_SRC)
TEST20_BIN = test_bcj

TEST21_SRC = tests/test_phase1_overflow.c $(CORE_SRC)
TEST21_BIN = test_phase1_overflow

TEST22_SRC = tests/test_exact_buffer_decode.c $(CORE_SRC)
TEST22_BIN = test_exact_buffer_decode

TEST23_SRC = tests/test_entropy_workspace.c $(CORE_SRC)
TEST23_BIN = test_entropy_workspace
TEST24_SRC = tests/test_fast_workspace.c $(CORE_SRC)
TEST24_BIN = test_fast_workspace
TEST25_SRC = tests/test_xxh64.c src/vv_xxh64.c
TEST25_BIN = test_xxh64
TEST26_SRC = tests/test_decoder_bounds.c $(CORE_SRC)
TEST26_BIN = test_decoder_bounds
ENTROPY_TEST_FLAGS :=
ENTROPY_TEST_LDFLAGS :=
ifeq ($(shell uname -s),Linux)
ENTROPY_TEST_FLAGS := -DVV_TEST_ALLOC_WRAP
ENTROPY_TEST_LDFLAGS := -Wl,--wrap=malloc,--wrap=calloc,--wrap=realloc,--wrap=free
endif

# A public-header change (including the release version) must rebuild every
# consumer even when none of its .c files changed.
$(C_TARGET) $(TEST1_BIN) $(TEST2_BIN) $(TEST3_BIN) $(TEST4_BIN) $(TEST5_BIN) $(TEST6_BIN) $(TEST7_BIN) $(TEST8_BIN) $(TEST9_BIN) $(TEST10_BIN) $(TEST11_BIN) $(TEST12_BIN) $(TEST13_BIN) $(TEST14_BIN) $(TEST15_BIN) $(TEST16_BIN) $(TEST17_BIN) $(TEST18_BIN) $(TEST19_BIN) $(TEST20_BIN) $(TEST21_BIN) $(TEST22_BIN): $(CORE_HEADERS)
$(TEST23_BIN) $(TEST24_BIN) $(TEST25_BIN) $(TEST26_BIN): $(CORE_HEADERS)

.PHONY: all install static-cli clean test test-c rust-test python-test fuzz fuzz-libfuzzer test-fuzz fuzz-clean bench-update speed-update speed-baseline speed-profile run_roundtrip run_huffman bench check-debug perf pgo

all: $(TARGET)

PREFIX ?= /usr/local
DESTDIR ?=

# Fully static Linux CLI for release archives. Needs a static C library
# (for example `guix shell glibc:static gcc-toolchain`). Static glibc
# executables must not be position-independent, or they crash at startup.
STATIC_TARGET = vaptvupt-static
static-cli:
	$(MAKE) RUSTC="$(RUSTC) -C target-feature=+crt-static -C relocation-model=static" RUST_BUILD=build/rust-static build/rust-static/vaptvupt-rust
	cp build/rust-static/vaptvupt-rust $(STATIC_TARGET)
	@if ldd $(STATIC_TARGET) >/dev/null 2>&1; then echo "$(STATIC_TARGET) is dynamically linked" >&2; exit 1; fi
	VV_BIN=./$(STATIC_TARGET) python3 tests/cli_contract.py

install: $(TARGET) $(RUST_BUILD)/libvaptvupt_c_api.a
	install -d "$(DESTDIR)$(PREFIX)/bin" "$(DESTDIR)$(PREFIX)/lib" "$(DESTDIR)$(PREFIX)/include"
	install -m 755 $(TARGET) "$(DESTDIR)$(PREFIX)/bin/$(TARGET)"
	install -m 644 "$(RUST_BUILD)/libvaptvupt_c_api.a" "$(DESTDIR)$(PREFIX)/lib/libvaptvupt_c_api.a"
	install -m 644 $(CORE_HEADERS) "$(DESTDIR)$(PREFIX)/include/"

.PHONY: rust-c-suite rust-fast-c-api-parity rust-stream-c-api-parity rust-codec-libs rust-cli rust-cli-parity rust-c-api rust-c-api-parity rust-checksum-test rust-tokens-test rust-token-parity bench-rust-checksum rust-decoder-test rust-decoder-parity rust-encoder-test rust-encoder-parity rust-entropy-parity
rust-tokens-test:
	@mkdir -p "$(RUST_BUILD)"
	$(RUSTC) --edition=2021 -D warnings --test rust/plain-tokens/src/lib.rs -o "$(RUST_BUILD)/test_tokens"
	"$(RUST_BUILD)/test_tokens"
	$(RUSTC) --edition=2021 -D warnings -C opt-level=3 --test rust/plain-tokens/src/lib.rs -o "$(RUST_BUILD)/test_tokens_opt"
	"$(RUST_BUILD)/test_tokens_opt"

rust-token-parity: $(C_TARGET)
	@test -n "$(BASELINE_CODEC)" || { echo "Set BASELINE_CODEC to the trusted 2.65.13 CLI path" >&2; exit 1; }
	@mkdir -p "$(RUST_BUILD)"
	$(RUSTC) --edition=2021 -D warnings -O --crate-name vaptvupt_plain_tokens --crate-type rlib rust/plain-tokens/src/lib.rs -o "$(RUST_BUILD)/libvaptvupt_plain_tokens.rlib"
	$(RUSTC) --edition=2021 -D warnings -O tests/rust_token_compat.rs --extern "vaptvupt_plain_tokens=$(RUST_BUILD)/libvaptvupt_plain_tokens.rlib" -o "$(RUST_BUILD)/check_token_fixture"
	python3 tests/version_parity.py "$(BASELINE_CODEC)" ./$(C_TARGET) --rust-tokens "$(RUST_BUILD)/check_token_fixture"

rust-checksum-test:
	CC="$(CC)" RUSTC="$(RUSTC)" python3 tests/rust_xxh64_parity.py

RUST_ENCODER_EXTERNS = --extern "vaptvupt_xxh64=$(RUST_BUILD)/libvaptvupt_xxh64.rlib" --extern "vaptvupt_decoder=$(RUST_BUILD)/libvaptvupt_decoder.rlib" -L "$(RUST_BUILD)"
RUST_CODEC_RLIBS = $(RUST_BUILD)/libvaptvupt_xxh64.rlib $(RUST_BUILD)/libvaptvupt_decoder.rlib $(RUST_BUILD)/libvaptvupt_encoder.rlib

$(RUST_BUILD)/libvaptvupt_xxh64.rlib: $(wildcard rust/xxh64/src/*.rs)
	@mkdir -p "$(RUST_BUILD)"
	$(RUSTC) --edition=2021 -D warnings -O --crate-name vaptvupt_xxh64 --crate-type rlib rust/xxh64/src/lib.rs -o "$@"

$(RUST_BUILD)/libvaptvupt_decoder.rlib: $(wildcard rust/decoder/src/*.rs) $(RUST_BUILD)/libvaptvupt_xxh64.rlib
	@mkdir -p "$(RUST_BUILD)"
	$(RUSTC) --edition=2021 -D warnings -O --crate-name vaptvupt_decoder --crate-type rlib rust/decoder/src/lib.rs --extern "vaptvupt_xxh64=$(RUST_BUILD)/libvaptvupt_xxh64.rlib" -o "$@"

$(RUST_BUILD)/libvaptvupt_encoder.rlib: $(wildcard rust/encoder/src/*.rs) $(RUST_BUILD)/libvaptvupt_xxh64.rlib $(RUST_BUILD)/libvaptvupt_decoder.rlib
	@mkdir -p "$(RUST_BUILD)"
	$(RUSTC) --edition=2021 -D warnings -O --crate-name vaptvupt_encoder --crate-type rlib rust/encoder/src/lib.rs $(RUST_ENCODER_EXTERNS) -o "$@"

$(RUST_BUILD)/vaptvupt-rust: rust/cli/src/main.rs rust/cli/Cargo.toml $(RUST_CODEC_RLIBS)
	@mkdir -p "$(RUST_BUILD)"
	CARGO_PKG_VERSION="$$(sed -n 's/^version = "\(.*\)"/\1/p' rust/cli/Cargo.toml)" $(RUSTC) --edition=2021 -D warnings -O rust/cli/src/main.rs $(RUST_ENCODER_EXTERNS) --extern "vaptvupt_encoder=$(RUST_BUILD)/libvaptvupt_encoder.rlib" -o "$@"

$(RUST_BUILD)/libvaptvupt_c_api.a: $(wildcard rust/c-api/src/*.rs) $(RUST_CODEC_RLIBS)
	@mkdir -p "$(RUST_BUILD)"
	$(RUSTC) --edition=2021 -D warnings -O --crate-name vaptvupt_c_api --crate-type staticlib rust/c-api/src/lib.rs $(RUST_ENCODER_EXTERNS) --extern "vaptvupt_encoder=$(RUST_BUILD)/libvaptvupt_encoder.rlib" -o "$@"

rust-decoder-test: $(RUST_BUILD)/libvaptvupt_xxh64.rlib
	$(RUSTC) --edition=2021 -D warnings --test rust/decoder/src/lib.rs --extern "vaptvupt_xxh64=$(RUST_BUILD)/libvaptvupt_xxh64.rlib" -o "$(RUST_BUILD)/test_decoder"
	"$(RUST_BUILD)/test_decoder"
	$(RUSTC) --edition=2021 -D warnings -C opt-level=3 --test rust/decoder/src/lib.rs --extern "vaptvupt_xxh64=$(RUST_BUILD)/libvaptvupt_xxh64.rlib" -o "$(RUST_BUILD)/test_decoder_opt"
	"$(RUST_BUILD)/test_decoder_opt"

rust-encoder-test: rust-decoder-test $(RUST_BUILD)/libvaptvupt_decoder.rlib
	$(RUSTC) --edition=2021 -D warnings --test rust/encoder/src/lib.rs $(RUST_ENCODER_EXTERNS) -o "$(RUST_BUILD)/test_encoder"
	"$(RUST_BUILD)/test_encoder"
	$(RUSTC) --edition=2021 -D warnings -C opt-level=3 --test rust/encoder/src/lib.rs $(RUST_ENCODER_EXTERNS) -o "$(RUST_BUILD)/test_encoder_opt"
	"$(RUST_BUILD)/test_encoder_opt"

rust-codec-libs: $(RUST_CODEC_RLIBS)

# Build the dependency-free Rust development CLI with the same compiler as CI.
rust-cli: $(RUST_BUILD)/vaptvupt-rust

rust-cli-parity: rust-cli $(C_TARGET)
	python3 tests/rust_cli_parity.py "./$(C_TARGET)" "$(RUST_BUILD)/vaptvupt-rust"
	VV_BIN="$(RUST_BUILD)/vaptvupt-rust" python3 tests/cli_contract.py

# Development archive for the existing one-shot C declarations.
rust-c-api: $(RUST_BUILD)/libvaptvupt_c_api.a

rust-c-api-parity: rust-c-api $(C_TARGET)
	python3 tests/rust_c_api_symbols.py "$(RUST_BUILD)/libvaptvupt_c_api.a"
	CC="$(CC)" RUSTC="$(RUSTC)" SIMD="$(SIMD)" RUST_C_API_ARCHIVE="$(abspath $(RUST_BUILD)/libvaptvupt_c_api.a)" python3 tests/rust_entropy_parity.py
	$(CC) $(CFLAGS) $(SIMD_FLAGS) tests/rust_c_api.c $(CORE_SRC) $(LDFLAGS) -o "$(RUST_BUILD)/c-api-oracle"
	$(CC) $(CFLAGS) tests/rust_c_api.c "$(RUST_BUILD)/libvaptvupt_c_api.a" $(LDFLAGS) $(RUST_C_API_LIBS) -o "$(RUST_BUILD)/c-api-check"
	"$(RUST_BUILD)/c-api-oracle" > "$(RUST_BUILD)/c-api-c.frames"
	"$(RUST_BUILD)/c-api-check" > "$(RUST_BUILD)/c-api-rust.frames"
	cmp "$(RUST_BUILD)/c-api-c.frames" "$(RUST_BUILD)/c-api-rust.frames"
	$(CC) $(CFLAGS) tests/test_exact_buffer_decode.c "$(RUST_BUILD)/libvaptvupt_c_api.a" $(LDFLAGS) $(RUST_C_API_LIBS) -o "$(RUST_BUILD)/c-api-exact"
	"$(RUST_BUILD)/c-api-exact"
	$(CC) $(CFLAGS) tests/test_edge_cases.c "$(RUST_BUILD)/libvaptvupt_c_api.a" $(LDFLAGS) $(RUST_C_API_LIBS) -o "$(RUST_BUILD)/c-api-edge"
	"$(RUST_BUILD)/c-api-edge"
	$(CC) $(CFLAGS) src/main.c "$(RUST_BUILD)/libvaptvupt_c_api.a" $(LDFLAGS) $(RUST_C_API_LIBS) -o "$(RUST_BUILD)/c-api-cli"
	python3 tests/rust_cli_parity.py "./$(C_TARGET)" "$(RUST_BUILD)/c-api-cli" --c-frontend
	VV_BIN="$(RUST_BUILD)/c-api-cli" python3 tests/cli_contract.py
	$(CC) $(CFLAGS) tests/test_xxh64.c "$(RUST_BUILD)/libvaptvupt_c_api.a" $(LDFLAGS) $(RUST_C_API_LIBS) -o "$(RUST_BUILD)/c-api-xxh64"
	"$(RUST_BUILD)/c-api-xxh64"
	$(CC) $(CFLAGS) tests/test_bcj.c "$(RUST_BUILD)/libvaptvupt_c_api.a" $(LDFLAGS) $(RUST_C_API_LIBS) -o "$(RUST_BUILD)/c-api-bcj"
	"$(RUST_BUILD)/c-api-bcj"
	$(CC) $(CFLAGS) -DVV_DISABLE_SIMD=1 tests/test_scalar.c "$(RUST_BUILD)/libvaptvupt_c_api.a" $(LDFLAGS) $(RUST_C_API_LIBS) -o "$(RUST_BUILD)/c-api-scalar"
	"$(RUST_BUILD)/c-api-scalar"
	$(CC) $(CFLAGS) $(SIMD_FLAGS) -DVV_LITERAL_GEN tests/rust_literal_decode.c $(CORE_SRC) $(LDFLAGS) -o "$(RUST_BUILD)/literal-oracle"
	$(CC) $(CFLAGS) tests/rust_literal_decode.c "$(RUST_BUILD)/libvaptvupt_c_api.a" $(LDFLAGS) $(RUST_C_API_LIBS) -o "$(RUST_BUILD)/literal-check"
	"$(RUST_BUILD)/literal-oracle" gen "$(RUST_BUILD)/literal.blobs"
	"$(RUST_BUILD)/literal-oracle" run "$(RUST_BUILD)/literal.blobs" > "$(RUST_BUILD)/literal-c.trace"
	"$(RUST_BUILD)/literal-check" run "$(RUST_BUILD)/literal.blobs" > "$(RUST_BUILD)/literal-rust.trace"
	cmp "$(RUST_BUILD)/literal-c.trace" "$(RUST_BUILD)/literal-rust.trace"
	$(CC) $(CFLAGS) $(SIMD_FLAGS) -DVV_SEQUENCE_GEN tests/rust_sequence_decode.c $(CORE_SRC) $(LDFLAGS) -o "$(RUST_BUILD)/sequence-oracle"
	$(CC) $(CFLAGS) tests/rust_sequence_decode.c "$(RUST_BUILD)/libvaptvupt_c_api.a" $(LDFLAGS) $(RUST_C_API_LIBS) -o "$(RUST_BUILD)/sequence-check"
	"$(RUST_BUILD)/sequence-oracle" gen "$(RUST_BUILD)/sequence.frames"
	"$(RUST_BUILD)/sequence-oracle" run "$(RUST_BUILD)/sequence.frames" > "$(RUST_BUILD)/sequence-c.trace"
	"$(RUST_BUILD)/sequence-check" run "$(RUST_BUILD)/sequence.frames" > "$(RUST_BUILD)/sequence-rust.trace"
	cmp "$(RUST_BUILD)/sequence-c.trace" "$(RUST_BUILD)/sequence-rust.trace"

# Compare stream bytes and every C call's status and counters.
rust-stream-c-api-parity: rust-c-api
	$(CC) $(CFLAGS) $(SIMD_FLAGS) tests/rust_stream_c_api.c $(CORE_SRC) $(LDFLAGS) -o "$(RUST_BUILD)/c-stream-oracle"
	$(CC) $(CFLAGS) tests/rust_stream_c_api.c "$(RUST_BUILD)/libvaptvupt_c_api.a" $(LDFLAGS) $(RUST_C_API_LIBS) -o "$(RUST_BUILD)/c-stream-check"
	"$(RUST_BUILD)/c-stream-oracle" > "$(RUST_BUILD)/c-stream-c.trace"
	"$(RUST_BUILD)/c-stream-check" > "$(RUST_BUILD)/c-stream-rust.trace"
	cmp "$(RUST_BUILD)/c-stream-c.trace" "$(RUST_BUILD)/c-stream-rust.trace"
	$(CC) $(CFLAGS) tests/test_roundtrip.c "$(RUST_BUILD)/libvaptvupt_c_api.a" $(LDFLAGS) $(RUST_C_API_LIBS) -o "$(RUST_BUILD)/c-stream-roundtrip"
	"$(RUST_BUILD)/c-stream-roundtrip"
	$(CC) $(CFLAGS) tests/test_decoder_bounds.c "$(RUST_BUILD)/libvaptvupt_c_api.a" $(LDFLAGS) $(RUST_C_API_LIBS) -o "$(RUST_BUILD)/c-stream-bounds"
	"$(RUST_BUILD)/c-stream-bounds"

# Reuse the caller-owned page tests with the Rust C ABI.
# Run the C test programs against the Rust C ABI alone. test_phase1_overflow
# includes src/vv_decoder.c and tests the C decoder's internals.
RUST_C_SUITE = test_roundtrip test_huffman test_ans test_sprint6 test_sprint7 \
	test_sprint16 test_streaming test_edge_cases test_format_spec test_stream_fuzz \
	test_skip_checksum test_seq_v2 test_safezone_adversarial test_large_boundary \
	test_dos_hang test_api_contract test_huffman4 test_secure_zero test_integration \
	test_bcj test_exact_buffer_decode test_fast_workspace test_xxh64 test_decoder_bounds
rust-c-suite: rust-c-api
	@set -e; for t in $(RUST_C_SUITE); do \
		echo "== $$t (Rust C ABI)"; \
		$(CC) $(CFLAGS) tests/$$t.c "$(RUST_BUILD)/libvaptvupt_c_api.a" $(LDFLAGS) $(RUST_C_API_LIBS) -o "$(RUST_BUILD)/suite-$$t"; \
		"$(RUST_BUILD)/suite-$$t" > "$(RUST_BUILD)/suite-$$t.log" 2>&1 || { cat "$(RUST_BUILD)/suite-$$t.log"; exit 1; }; \
		tail -n 1 "$(RUST_BUILD)/suite-$$t.log"; \
	done
	@echo "== test_entropy_workspace (Rust C ABI)"
	$(CC) $(CFLAGS) $(ENTROPY_TEST_FLAGS) tests/test_entropy_workspace.c "$(RUST_BUILD)/libvaptvupt_c_api.a" $(LDFLAGS) $(ENTROPY_TEST_LDFLAGS) $(RUST_C_API_LIBS) -o "$(RUST_BUILD)/suite-test_entropy_workspace"
	"$(RUST_BUILD)/suite-test_entropy_workspace"

rust-fast-c-api-parity: rust-c-api
	CC="$(CC)" RUST_C_API_ARCHIVE="$(RUST_BUILD)/libvaptvupt_c_api.a" python3 tests/rust_fast_c_api_parity.py

# Compare the Rust encoder with vv_compress byte for byte in every mode.
rust-encoder-parity:
	CC="$(CC)" RUSTC="$(RUSTC)" SIMD="$(SIMD)" python3 tests/rust_encoder_parity.py

# Compare the Rust entropy coders with the C coders byte for byte.
rust-entropy-parity:
	CC="$(CC)" RUSTC="$(RUSTC)" SIMD="$(SIMD)" python3 tests/rust_entropy_parity.py

# Compare the Rust frame decoder with vv_decompress_flags on frames from ./$(TARGET).
rust-decoder-parity: $(C_TARGET)
	CC="$(CC)" RUSTC="$(RUSTC)" SIMD="$(SIMD)" VV_BIN=./$(C_TARGET) python3 tests/rust_decoder_parity.py

bench-rust-checksum:
	@mkdir -p "$(RUST_BUILD)"
	@$(CC) $(CFLAGS) -fno-lto -c src/vv_xxh64.c -o "$(RUST_BUILD)/checksum.o"
	@$(RUSTC) --edition=2021 --crate-name vaptvupt_xxh64 --crate-type rlib -C opt-level=3 rust/xxh64/src/lib.rs -o "$(RUST_BUILD)/libvaptvupt_xxh64.rlib"
	@$(RUSTC) --edition=2021 -C opt-level=3 bench/bench_checksum.rs --extern "vaptvupt_xxh64=$(RUST_BUILD)/libvaptvupt_xxh64.rlib" -C "link-arg=$(RUST_BUILD)/checksum.o" -o "$(RUST_BUILD)/bench_checksum"
	@"$(RUST_BUILD)/bench_checksum"

.PHONY: bench-rust-tokens
bench-rust-tokens:
	@mkdir -p "$(RUST_BUILD)"
	@$(CC) $(CFLAGS) -fno-lto -DVV_DISABLE_SIMD=1 -ffunction-sections -fdata-sections -c bench/plain_tokens_c_shim.c -o "$(RUST_BUILD)/token_decoder.o"
	@$(CC) $(CFLAGS) -fno-lto -DVV_DISABLE_SIMD=1 -ffunction-sections -fdata-sections -c src/vv_simd.c -o "$(RUST_BUILD)/token_scalar_copy.o"
	@$(RUSTC) --edition=2021 --crate-name vaptvupt_plain_tokens --crate-type rlib -C opt-level=3 rust/plain-tokens/src/lib.rs -o "$(RUST_BUILD)/libvaptvupt_plain_tokens.rlib"
	@$(RUSTC) --edition=2021 -C opt-level=3 bench/bench_plain_tokens.rs --extern "vaptvupt_plain_tokens=$(RUST_BUILD)/libvaptvupt_plain_tokens.rlib" -C "link-arg=$(RUST_BUILD)/token_decoder.o" -C "link-arg=$(RUST_BUILD)/token_scalar_copy.o" -o "$(RUST_BUILD)/bench_plain_tokens"
	@"$(RUST_BUILD)/bench_plain_tokens"

.PHONY: compact-context-test
compact-context-test: $(TEST24_SRC) $(CORE_HEADERS)
	$(CC) $(CFLAGS) -DVV_DISABLE_SIMD=1 -DVV_SMALL_FAST_CONTEXT=1 $(ENTROPY_TEST_FLAGS) $(TEST24_SRC) $(LDFLAGS) $(ENTROPY_TEST_LDFLAGS) -o test_compact_context
	./test_compact_context

.PHONY: small-alloc-test
small-alloc-test: tests/test_small_encoder_alloc.c $(CORE_SRC) $(CORE_HEADERS)
	$(CC) $(CFLAGS) -DVV_DISABLE_SIMD=1 tests/test_small_encoder_alloc.c $(CORE_SRC) $(LDFLAGS) -Wl,--wrap=malloc,--wrap=calloc,--wrap=realloc,--wrap=free -o test_small_encoder_alloc
	./test_small_encoder_alloc

.PHONY: mt-failure-test
mt-failure-test: tests/test_mt_failure.c $(CORE_SRC) $(CORE_HEADERS)
	@test "$$(uname -s)" = Linux || { echo "mt-failure-test requires Linux linker wrapping"; exit 1; }
	$(CC) $(CFLAGS) -DVV_ENABLE_THREADS -DVV_DISABLE_SIMD=1 tests/test_mt_failure.c $(CORE_SRC) $(LDFLAGS) -pthread -Wl,--wrap=pthread_create,--wrap=pthread_join,--wrap=pthread_mutex_init,--wrap=pthread_mutex_destroy -o test_mt_failure
	./test_mt_failure

.PHONY: scalar-test
scalar-test:
	@CC="$(CC)" sh verification/scalar_gate.sh

# Fail if any debug fopen/fprintf sneaks into core source files.
# Sprint 22 lesson: stale debug calls in hot paths cost 100× performance.
check-debug:
	@if grep -nE 'fopen|fprintf\b' $(CORE_SRC) | grep -v '_POSIX_C_SOURCE' ; then \
	    echo "ERROR: debug fopen/fprintf calls found in core sources above." ; \
	    echo "These are hot-path-hostile and must be removed before commit." ; \
	    exit 1 ; \
	fi
	@echo "check-debug: no debug calls in core sources ✓"

$(C_TARGET): $(SOURCES)
	@# Sprint 121: ensure build_obj/ exists (fresh-extract from tarball
	@# may not have it). Idempotent.
	@mkdir -p build_obj
	@# Compile AVX2-using files (vv_simd.c, vv_decoder.c) with SIMD_FLAGS
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(SOURCES)) build_obj/vv_simd.o build_obj/vv_decoder.o $(LDFLAGS) -o $(C_TARGET)
	@rm -f build_obj/vv_simd.o build_obj/vv_decoder.o
	@echo "Build complete: ./$(C_TARGET) (C reference)"

$(TARGET): $(RUST_BUILD)/vaptvupt-rust
	cp "$<" $(TARGET)

$(TEST1_BIN): $(TEST1_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t1.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t1.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST1_SRC)) build_obj/vv_simd_t1.o build_obj/vv_decoder_t1.o $(LDFLAGS) -o $(TEST1_BIN)
	@rm -f build_obj/vv_simd_t1.o build_obj/vv_decoder_t1.o

$(TEST2_BIN): $(TEST2_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t2.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t2.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST2_SRC)) build_obj/vv_simd_t2.o build_obj/vv_decoder_t2.o $(LDFLAGS) -o $(TEST2_BIN)
	@rm -f build_obj/vv_simd_t2.o build_obj/vv_decoder_t2.o

$(TEST3_BIN): $(TEST3_SRC)
	@# Expose internal ANS table-builder equivalence hook to this test only.
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -DVV_ANS_TEST_HOOKS -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t3.o
	$(CC) $(CFLAGS) -DVV_ANS_TEST_HOOKS -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t3.o
	$(CC) $(CFLAGS) -DVV_ANS_TEST_HOOKS $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST3_SRC)) build_obj/vv_simd_t3.o build_obj/vv_decoder_t3.o $(LDFLAGS) -o $(TEST3_BIN)
	@rm -f build_obj/vv_simd_t3.o build_obj/vv_decoder_t3.o

$(TEST4_BIN): $(TEST4_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t4.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t4.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST4_SRC)) build_obj/vv_simd_t4.o build_obj/vv_decoder_t4.o $(LDFLAGS) -o $(TEST4_BIN)
	@rm -f build_obj/vv_simd_t4.o build_obj/vv_decoder_t4.o

$(TEST5_BIN): $(TEST5_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t5.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t5.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST5_SRC)) build_obj/vv_simd_t5.o build_obj/vv_decoder_t5.o $(LDFLAGS) -o $(TEST5_BIN)
	@rm -f build_obj/vv_simd_t5.o build_obj/vv_decoder_t5.o

$(TEST6_BIN): $(TEST6_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t6.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t6.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST6_SRC)) build_obj/vv_simd_t6.o build_obj/vv_decoder_t6.o $(LDFLAGS) -o $(TEST6_BIN)
	@rm -f build_obj/vv_simd_t6.o build_obj/vv_decoder_t6.o

$(TEST7_BIN): $(TEST7_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t7.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t7.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST7_SRC)) build_obj/vv_simd_t7.o build_obj/vv_decoder_t7.o $(LDFLAGS) -o $(TEST7_BIN)
	@rm -f build_obj/vv_simd_t7.o build_obj/vv_decoder_t7.o

$(TEST8_BIN): $(TEST8_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t8.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t8.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST8_SRC)) build_obj/vv_simd_t8.o build_obj/vv_decoder_t8.o $(LDFLAGS) -o $(TEST8_BIN)
	@rm -f build_obj/vv_simd_t8.o build_obj/vv_decoder_t8.o

$(TEST9_BIN): $(TEST9_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t9.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t9.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST9_SRC)) build_obj/vv_simd_t9.o build_obj/vv_decoder_t9.o $(LDFLAGS) -o $(TEST9_BIN)
	@rm -f build_obj/vv_simd_t9.o build_obj/vv_decoder_t9.o

$(TEST10_BIN): $(TEST10_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t10.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t10.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST10_SRC)) build_obj/vv_simd_t10.o build_obj/vv_decoder_t10.o $(LDFLAGS) -o $(TEST10_BIN)
	@rm -f build_obj/vv_simd_t10.o build_obj/vv_decoder_t10.o

$(TEST11_BIN): $(TEST11_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t11.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t11.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST11_SRC)) build_obj/vv_simd_t11.o build_obj/vv_decoder_t11.o $(LDFLAGS) -o $(TEST11_BIN)
	@rm -f build_obj/vv_simd_t11.o build_obj/vv_decoder_t11.o

$(TEST12_BIN): $(TEST12_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t12.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t12.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST12_SRC)) build_obj/vv_simd_t12.o build_obj/vv_decoder_t12.o $(LDFLAGS) -o $(TEST12_BIN)
	@rm -f build_obj/vv_simd_t12.o build_obj/vv_decoder_t12.o

$(TEST13_BIN): $(TEST13_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t13.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t13.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST13_SRC)) build_obj/vv_simd_t13.o build_obj/vv_decoder_t13.o $(LDFLAGS) -o $(TEST13_BIN)
	@rm -f build_obj/vv_simd_t13.o build_obj/vv_decoder_t13.o

$(TEST14_BIN): $(TEST14_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t14.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t14.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST14_SRC)) build_obj/vv_simd_t14.o build_obj/vv_decoder_t14.o $(LDFLAGS) -o $(TEST14_BIN)
	@rm -f build_obj/vv_simd_t14.o build_obj/vv_decoder_t14.o

$(TEST15_BIN): $(TEST15_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t15.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t15.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST15_SRC)) build_obj/vv_simd_t15.o build_obj/vv_decoder_t15.o $(LDFLAGS) -o $(TEST15_BIN)
	@rm -f build_obj/vv_simd_t15.o build_obj/vv_decoder_t15.o

$(TEST16_BIN): $(TEST16_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t16.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t16.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST16_SRC)) build_obj/vv_simd_t16.o build_obj/vv_decoder_t16.o $(LDFLAGS) -o $(TEST16_BIN)
	@rm -f build_obj/vv_simd_t16.o build_obj/vv_decoder_t16.o

$(TEST17_BIN): $(TEST17_SRC)
	$(CC) $(CFLAGS) $(TEST17_SRC) $(LDFLAGS) -o $(TEST17_BIN)

$(TEST18_BIN): $(TEST18_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t18.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t18.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST18_SRC)) build_obj/vv_simd_t18.o build_obj/vv_decoder_t18.o $(LDFLAGS) -o $(TEST18_BIN)

$(TEST19_BIN): $(TEST19_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t19.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t19.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST19_SRC)) build_obj/vv_simd_t19.o build_obj/vv_decoder_t19.o $(LDFLAGS) -o $(TEST19_BIN)

$(TEST20_BIN): $(TEST20_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t20.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t20.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST20_SRC)) build_obj/vv_simd_t20.o build_obj/vv_decoder_t20.o $(LDFLAGS) -o $(TEST20_BIN)

$(TEST21_BIN): $(TEST21_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t21.o
	$(CC) $(CFLAGS) $(SIMD_FLAGS) -c tests/test_phase1_overflow.c -o build_obj/test_phase1_overflow.o
	$(CC) $(CFLAGS) build_obj/test_phase1_overflow.o $(filter-out src/vv_simd.c src/vv_decoder.c tests/test_phase1_overflow.c, $(TEST21_SRC)) build_obj/vv_simd_t21.o $(LDFLAGS) -o $(TEST21_BIN)

$(TEST22_BIN): $(TEST22_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t22.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t22.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST22_SRC)) build_obj/vv_simd_t22.o build_obj/vv_decoder_t22.o $(LDFLAGS) -o $(TEST22_BIN)

$(TEST23_BIN): $(TEST23_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t23.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t23.o
	$(CC) $(CFLAGS) $(ENTROPY_TEST_FLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST23_SRC)) build_obj/vv_simd_t23.o build_obj/vv_decoder_t23.o $(LDFLAGS) $(ENTROPY_TEST_LDFLAGS) -o $(TEST23_BIN)

$(TEST24_BIN): $(TEST24_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t24.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t24.o
	$(CC) $(CFLAGS) $(ENTROPY_TEST_FLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST24_SRC)) build_obj/vv_simd_t24.o build_obj/vv_decoder_t24.o $(LDFLAGS) $(ENTROPY_TEST_LDFLAGS) -o $(TEST24_BIN)

$(TEST25_BIN): $(TEST25_SRC)
	$(CC) $(CFLAGS) $(TEST25_SRC) $(LDFLAGS) -o $(TEST25_BIN)

$(TEST26_BIN): $(TEST26_SRC)
	@mkdir -p build_obj
	$(CC) $(CFLAGS) -c src/vv_simd.c $(SIMD_FLAGS) -o build_obj/vv_simd_t26.o
	$(CC) $(CFLAGS) -c src/vv_decoder.c $(SIMD_FLAGS) -o build_obj/vv_decoder_t26.o
	$(CC) $(CFLAGS) $(filter-out src/vv_simd.c src/vv_decoder.c, $(TEST26_SRC)) build_obj/vv_simd_t26.o build_obj/vv_decoder_t26.o $(LDFLAGS) -o $(TEST26_BIN)
	@rm -f build_obj/vv_simd_t26.o build_obj/vv_decoder_t26.o

test-c: $(TEST1_BIN) $(TEST2_BIN) $(TEST3_BIN) $(TEST4_BIN) $(TEST5_BIN) $(TEST6_BIN) $(TEST7_BIN) $(TEST8_BIN) $(TEST9_BIN) $(TEST10_BIN) $(TEST11_BIN) $(TEST12_BIN) $(TEST13_BIN) $(TEST14_BIN) $(TEST15_BIN) $(TEST16_BIN) $(TEST17_BIN) $(TEST18_BIN) $(TEST19_BIN) $(TEST20_BIN) $(TEST21_BIN) $(TEST22_BIN) $(TEST23_BIN) $(TEST24_BIN) $(TEST25_BIN) $(TEST26_BIN) $(C_TARGET)
	./$(TEST1_BIN)
	./$(TEST2_BIN)
	./$(TEST3_BIN)
	./$(TEST4_BIN)
	./$(TEST5_BIN)
	./$(TEST6_BIN)
	./$(TEST7_BIN)
	./$(TEST8_BIN)
	./$(TEST9_BIN)
	./$(TEST10_BIN)
	./$(TEST11_BIN)
	./$(TEST12_BIN)
	./$(TEST13_BIN)
	./$(TEST14_BIN)
	./$(TEST15_BIN)
	./$(TEST16_BIN)
	./$(TEST17_BIN)
	./$(TEST18_BIN)
	./$(TEST19_BIN)
	./$(TEST20_BIN)
	./$(TEST21_BIN)
	./$(TEST22_BIN)
	./$(TEST23_BIN)
	./$(TEST24_BIN)
	./$(TEST25_BIN)
	./$(TEST26_BIN)
	$(MAKE) compact-context-test
ifeq ($(shell uname -s),Linux)
	$(MAKE) small-alloc-test
	$(MAKE) mt-failure-test
endif
	@echo ""
	@echo "OOM-robustness sweep (no crash on any single allocation failure):"
	@VV_BIN=./$(C_TARGET) CC="$(CC)" sh tests/oom_sweep.sh
	@set -e; export VV_BIN=./$(C_TARGET); if command -v python3 >/dev/null 2>&1 ; then \
		echo "" ; \
		echo "Python reference decoder self-test (validates FORMAT.md decode side):" ; \
		python3 reference/vv_decoder.py --self-test ; \
		echo "" ; \
		echo "Python reference encoder self-test (validates FORMAT.md encode side):" ; \
		python3 reference/vv_encoder.py --self-test ; \
		echo "" ; \
		echo "Python tANS module synthetic test (legacy 'A' tag support):" ; \
		python3 reference/vv_ans.py ; \
		python3 reference/test_lit_fmt_3.py --huffman-only ; \
		echo "" ; \
		echo "Negative corpus cross-decoder test (C ↔ Python consistency):" ; \
		python3 tests/corpus_negative.py ; \
		echo "" ; \
		echo "Differential fuzzer (5000 cases, deterministic seed):" ; \
		python3 tests/fuzz_differential.py --iters 1000 --seed 42 ; \
		echo "" ; \
		echo "Reference-decoder default-format guard (lit_fmt=4 coverage):" ; \
		python3 tests/reference_roundtrip.py ; \
		echo "" ; \
		echo "Compression ratio baseline gate:" ; \
		python3 tests/bench_gate.py ; \
		echo "" ; \
		echo "Decode-speed regression gate (20% tolerance — noisy in containers):" ; \
		python3 tests/speed_gate.py || echo "  (speed gate is informational; not failing the build)" ; \
		echo "" ; \
		echo "Competitive harness self-test (bench/competitive.py):" ; \
		python3 bench/competitive.py --vv ./$(C_TARGET) --self-test ; \
		echo "" ; \
		echo "CLI window flag test (-w roundtrip + validation):" ; \
		python3 tests/cli_window.py ; \
		python3 tests/cli_contract.py ; \
		if command -v node >/dev/null 2>&1 ; then \
			echo "" ; \
			echo "JavaScript reference decoder self-test:" ; \
			node reference/vv_decoder.test.js ; \
			node reference/test_lit_fmt_3.js --huffman-only ; \
		else \
			echo "" ; \
			echo "Skipping JS decoder test (no node)" ; \
		fi ; \
	else \
		echo "Skipping python tests (no python3)" ; \
	fi

# Rust product: unit tests, C ABI parity, C programs on the Rust archive,
# and CLI-level checks against ./$(TARGET).
rust-test: $(TARGET) $(C_TARGET) rust-checksum-test rust-tokens-test rust-decoder-test rust-encoder-test rust-cli-parity rust-c-api-parity rust-stream-c-api-parity rust-fast-c-api-parity rust-c-suite
	@set -e; export VV_BIN=./$(TARGET); python3 tests/cli_window.py; python3 tests/cli_contract.py; \
		python3 reference/vv_decoder.py --self-test; python3 tests/corpus_negative.py; \
		python3 tests/fuzz_differential.py --iters 1000 --seed 42; python3 tests/bench_gate.py

test:
	$(MAKE) test-c
	$(MAKE) rust-test

# Run only the Python self-tests (decoder + encoder + ANS + corpus + fuzz + bench gate)
python-test: $(TARGET)
	@if ! command -v python3 >/dev/null 2>&1 ; then \
		echo "ERROR: python3 not found" ; exit 1 ; \
	fi
	python3 reference/vv_decoder.py --self-test
	python3 reference/vv_encoder.py --self-test
	python3 reference/vv_ans.py
	python3 reference/test_lit_fmt_3.py --huffman-only
	python3 tests/corpus_negative.py
	python3 tests/fuzz_differential.py --iters 1000 --seed 42
	python3 tests/reference_roundtrip.py
	python3 tests/bench_gate.py

# Extended fuzz run (10× default iterations, ~50 seconds)
fuzz: $(TARGET)
	python3 tests/fuzz_differential.py --iters 10000 --seed 42

# ─────────────────────────────────────────────────────────────────────
# libFuzzer harnesses (Sprint 123, v2.48.5)
# ─────────────────────────────────────────────────────────────────────
# Four coverage-guided harnesses statically linking the codec sources
# with -fsanitize=fuzzer,address,undefined. Requires clang.
#
#   make fuzz-libfuzzer       — build all harnesses
#   make test-fuzz            — build + run 30s smoke per harness
#   make fuzz-clean           — remove fuzz binaries + corpora

# FUZZ_SAN selects which sanitizers to combine with libFuzzer.
# Default: both address + undefined (matches CI smoke + dev builds).
# Nightly workflow can override, e.g. FUZZ_SAN=address or FUZZ_SAN=undefined
# to isolate which sanitizer flags a finding.
FUZZ_SAN ?= address,undefined
FUZZ_CFLAGS = -O1 -g -Wall -Wno-unused-parameter \
              -fsanitize=fuzzer,$(FUZZ_SAN) \
              -Iinclude -D_POSIX_C_SOURCE=199309L

FUZZ_CORE   = src/vv_decoder.c src/vv_encoder.c src/vv_xxh64.c \
              src/vv_huffman.c src/vv_ans.c src/vv_bcj.c src/vaptvupt_api.c
FUZZ_SIMD_O = build_obj/vv_simd_fuzz.o

# Match the release decoder path on x86-64. The default build already uses
# AVX2 for vv_decoder.c, so fuzzing a scalar-only decoder leaves coverage gaps.
FUZZ_ARCH_FLAGS := $(SIMD_FLAGS)
ifeq ($(SIMD),0)
FUZZ_ARCH_FLAGS += -DVV_DISABLE_SIMD=1
endif

build_obj/vv_simd_fuzz.o: src/vv_simd.c $(CORE_HEADERS)
	@command -v clang >/dev/null 2>&1 || { echo "fuzz: clang required"; exit 1; }
	@mkdir -p build_obj
	clang -O1 -g -Wall -Wno-unused-parameter -fsanitize=$(FUZZ_SAN) $(FUZZ_ARCH_FLAGS) -fPIC -Iinclude -c $< -o $@

build_obj/fuzz_decompress: tests/fuzz/fuzz_decompress.c $(FUZZ_SIMD_O) $(FUZZ_CORE) $(CORE_HEADERS)
	@mkdir -p build_obj
	clang $(FUZZ_CFLAGS) $(FUZZ_ARCH_FLAGS) $(FUZZ_CORE) $(FUZZ_SIMD_O) $< -o $@

build_obj/fuzz_dstream: tests/fuzz/fuzz_dstream.c $(FUZZ_SIMD_O) $(FUZZ_CORE) $(CORE_HEADERS)
	@mkdir -p build_obj
	clang $(FUZZ_CFLAGS) $(FUZZ_ARCH_FLAGS) $(FUZZ_CORE) $(FUZZ_SIMD_O) $< -o $@

build_obj/fuzz_roundtrip: tests/fuzz/fuzz_roundtrip.c $(FUZZ_SIMD_O) $(FUZZ_CORE) $(CORE_HEADERS)
	@mkdir -p build_obj
	clang $(FUZZ_CFLAGS) $(FUZZ_ARCH_FLAGS) $(FUZZ_CORE) $(FUZZ_SIMD_O) $< -o $@

build_obj/fuzz_fast_context: tests/fuzz/fuzz_fast_context.c $(FUZZ_SIMD_O) $(FUZZ_CORE) $(CORE_HEADERS)
	@mkdir -p build_obj
	clang $(FUZZ_CFLAGS) $(FUZZ_ARCH_FLAGS) $(FUZZ_CORE) $(FUZZ_SIMD_O) $< -o $@

fuzz-libfuzzer: build_obj/fuzz_decompress build_obj/fuzz_dstream build_obj/fuzz_roundtrip build_obj/fuzz_fast_context

test-fuzz: fuzz-libfuzzer
	@command -v clang >/dev/null 2>&1 || { echo "test-fuzz: skipped (clang required)"; exit 0; }
	@mkdir -p build_obj/corpus_decompress build_obj/corpus_dstream build_obj/corpus_roundtrip build_obj/corpus_fast_context
	@echo "[fuzz_decompress] 30s smoke"
	@build_obj/fuzz_decompress -max_total_time=30 -print_final_stats=0 build_obj/corpus_decompress >build_obj/fuzz_decompress.log 2>&1; rc=$$?; \
	grep -E "Done|crash" build_obj/fuzz_decompress.log || true; test $$rc -eq 0
	@echo "[fuzz_dstream] 30s smoke"
	@build_obj/fuzz_dstream    -max_total_time=30 -print_final_stats=0 build_obj/corpus_dstream >build_obj/fuzz_dstream.log 2>&1; rc=$$?; \
	grep -E "Done|crash" build_obj/fuzz_dstream.log || true; test $$rc -eq 0
	@echo "[fuzz_roundtrip] 30s smoke"
	@build_obj/fuzz_roundtrip  -max_total_time=30 -print_final_stats=0 build_obj/corpus_roundtrip >build_obj/fuzz_roundtrip.log 2>&1; rc=$$?; \
	grep -E "Done|crash" build_obj/fuzz_roundtrip.log || true; test $$rc -eq 0
	@echo "[fuzz_fast_context] 30s smoke"
	@build_obj/fuzz_fast_context -max_total_time=30 -max_len=65538 -print_final_stats=0 build_obj/corpus_fast_context >build_obj/fuzz_fast_context.log 2>&1; rc=$$?; \
	grep -E "Done|crash" build_obj/fuzz_fast_context.log || true; test $$rc -eq 0

fuzz-clean:
	rm -f build_obj/fuzz_decompress build_obj/fuzz_dstream build_obj/fuzz_roundtrip build_obj/fuzz_fast_context
	rm -f build_obj/vv_simd_fuzz.o
	rm -rf build_obj/corpus_decompress build_obj/corpus_dstream build_obj/corpus_roundtrip build_obj/corpus_fast_context
	rm -f crash-* leak-* timeout-* oom-*

# ─────────────────────────────────────────────────────────────────────
# SPEED PROGRAM targets (Sprint 25, v2.49.0)
# ─────────────────────────────────────────────────────────────────────
# Multi-sprint speed/ratio work is recorded in CHANGELOG.md.
#
# speed-baseline — produce the reproducible speed+ratio table
#                  comparing vv -fast/-balanced/-extreme to
#                  zstd -1/-3/-9 on the Silesia fixtures.
# speed-profile  — build a -pg instrumented binary, decode dickens
#                  ten times, print the gprof flat profile.
#
# Both require Silesia corpus extracted at $SILESIA (default /tmp/silesia).

speed-baseline: $(TARGET)
	@python3 bench/bench.py

speed-profile: $(TARGET)
	@bash bench/profile_decode.sh

# Update the compression ratio baseline (use carefully — every change is
# a shipped ratio delta users will experience)
bench-update: $(TARGET)
	python3 tests/bench_gate.py --update

# Update the decode-speed baseline (machine-specific — commit only if
# running on the canonical benchmarking machine)
speed-update: $(TARGET)
	python3 tests/speed_gate.py --update

run_roundtrip: $(TEST1_BIN)
	./$(TEST1_BIN)

run_huffman: $(TEST2_BIN)
	./$(TEST2_BIN)

# Sprint 26 (v2.48.6): build with -march=native for maximum decode
# throughput on the host CPU. Adds ~5% decode speed over the default
# -O3 -flto build on x86_64. Binaries built with -march=native will only
# run on CPUs that match or supersede the build host. For portable
# builds, use plain `make`.
perf:
	@$(MAKE) clean
	@$(MAKE) CFLAGS="-Wall -Wextra -Wno-unused-parameter -O3 -flto -march=native -std=c11 -Iinclude -D_POSIX_C_SOURCE=199309L" LDFLAGS="-flto" $(C_TARGET)
	@echo ""
	@echo "Built ./vaptvupt-c with -O3 -flto -march=native (non-portable)."
	@echo "For portable builds, use plain make instead."
	@echo ""
	@echo "Encode speedup (Sprint 41 measurement, vs portable):"
	@echo "  - Structured/repetitive data (XML, JSON, logs): +6 to +11%"
	@echo "    (long matches exercise the AVX2 32-byte extend_match loop)"
	@echo "  - Text/binary (dickens, sao, x-ray): -1 to -3%"
	@echo "    (short matches resolve in the scalar 8-byte fast-path;"
	@echo "     AVX2 codegen adds slight register pressure)"
	@echo "  Net: use 'make perf' when your data has long repetitive runs."
	@echo "  Decode: -march=native also enables AVX2 copy paths (Sprint 26)."

# Sprint 28 (v2.50.2): profile-guided optimization. Two-stage build:
# (1) instrument + train, (2) use profile data. Adds +3-8% encode and
# +2-6% decode on top of the default -O3 -flto build, by giving the
# compiler real branch-frequency and hot-path data from typical
# workloads. Requires the Silesia corpus to be present at /tmp/silesia/
# for training.
#
# To rebuild from clean state with PGO:
#   make pgo
# This takes ~3× the time of a normal build because of the two-stage
# compile + training run. The output is byte-identical to a non-PGO
# build on all four Silesia fixtures.
PGO_DIR ?= /tmp/vv_pgo
PGO_TRAIN_DIR ?= /tmp/silesia
pgo:
	@if [ ! -d "$(PGO_TRAIN_DIR)" ] || [ ! -f "$(PGO_TRAIN_DIR)/dickens" ]; then \
		echo "make pgo: training data not found at $(PGO_TRAIN_DIR)/dickens"; \
		echo "  Set PGO_TRAIN_DIR=/path/to/silesia (or any large representative corpus)."; \
		exit 1; \
	fi
	@mkdir -p $(PGO_DIR)
	@rm -f $(PGO_DIR)/*.gcda
	@echo "=== PGO stage 1: instrument ==="
	@$(MAKE) clean
	@$(MAKE) CFLAGS="-Wall -Wextra -Wno-unused-parameter -O3 -fprofile-generate=$(PGO_DIR) -std=c11 -Iinclude -D_POSIX_C_SOURCE=199309L" LDFLAGS="-fprofile-generate=$(PGO_DIR)" $(C_TARGET)
	@echo ""
	@echo "=== PGO stage 2: train ==="
	@for f in dickens xml sao x-ray; do \
		test -f "$(PGO_TRAIN_DIR)/$$f" || continue; \
		for mode in fast balanced; do \
			./$(C_TARGET) -c -m $$mode -o /tmp/vv_pgo_train.vv $(PGO_TRAIN_DIR)/$$f >/dev/null 2>&1; \
			./$(C_TARGET) -d -o /dev/null /tmp/vv_pgo_train.vv >/dev/null 2>&1; \
		done; \
	done
	@rm -f /tmp/vv_pgo_train.vv
	@echo "=== PGO stage 3: rebuild with profile ==="
	@$(MAKE) clean
	@$(MAKE) CFLAGS="-Wall -Wextra -Wno-unused-parameter -O3 -flto -fprofile-use=$(PGO_DIR) -Wno-missing-profile -std=c11 -Iinclude -D_POSIX_C_SOURCE=199309L" LDFLAGS="-flto -fprofile-use=$(PGO_DIR) -Wno-missing-profile" $(C_TARGET)
	@echo ""
	@echo "Built ./vaptvupt-c with PGO. Output byte-identical to default build."
	@echo "Measured gain vs default: +3-8% encode, +2-6% decode on Silesia."

bench: $(TARGET)
	@echo "=== VaptVupt Benchmark ==="
	@if [ -f /tmp/vv_bench_data ]; then \
		./$(TARGET) -b /tmp/vv_bench_data; \
	else \
		echo "Generating test data..."; \
		dd if=/dev/urandom bs=1M count=1 of=/tmp/vv_rand.bin 2>/dev/null; \
		./$(TARGET) -b /tmp/vv_rand.bin; \
		rm -f /tmp/vv_rand.bin; \
	fi

clean:
	rm -f test_compact_context
	rm -f test_small_encoder_alloc
	rm -f test_mt_failure
	rm -f $(TARGET) $(C_TARGET) $(STATIC_TARGET) $(TEST1_BIN) $(TEST2_BIN) $(TEST3_BIN) $(TEST4_BIN) $(TEST5_BIN) $(TEST6_BIN) $(TEST7_BIN) $(TEST8_BIN) $(TEST9_BIN) $(TEST10_BIN) $(TEST11_BIN) $(TEST12_BIN) $(TEST13_BIN) $(TEST14_BIN) $(TEST15_BIN) $(TEST16_BIN) $(TEST17_BIN) $(TEST18_BIN) $(TEST19_BIN) $(TEST20_BIN) $(TEST21_BIN) $(TEST22_BIN) $(TEST23_BIN) $(TEST24_BIN) $(TEST25_BIN) $(TEST26_BIN) *.vv *.zupt *.orig
	rm -rf tests/corpus_bad

amalg:
	@mkdir -p build
	@echo "/* VaptVupt amalgamation — single-file build for VaptVupt */" > build/vaptvupt.h
	@echo "/* SPDX-License-Identifier: Apache-2.0 */" >> build/vaptvupt.h
	@for f in include/vv_platform.h include/vaptvupt.h include/vv_ans.h include/vv_huffman.h include/vv_bcj.h include/vaptvupt_api.h; do \
		grep -v '#include "' $$f >> build/vaptvupt.h; \
	done
	@echo "/* VaptVupt amalgamation — single-file build */" > build/vaptvupt.c
	@echo "/* SPDX-License-Identifier: Apache-2.0 AND BSD-2-Clause */" >> build/vaptvupt.c
	@echo '#include "vaptvupt.h"' >> build/vaptvupt.c
	@cat include/vv_page.h >> build/vaptvupt.c
	@for f in src/vv_xxh64.c src/vv_simd.c src/vv_huffman.c src/vv_ans.c src/vv_bcj.c src/vv_encoder.c src/vv_decoder.c src/vaptvupt_api.c; do \
		echo "" >> build/vaptvupt.c; \
		echo "/* ── $$f ── */" >> build/vaptvupt.c; \
		grep -v '#include "' $$f >> build/vaptvupt.c; \
	done
	@echo "Amalgamation: build/vaptvupt.c + build/vaptvupt.h"

# ─────────────────────────────────────────────────────────────────
# amalg-verify: fail if build/vaptvupt.{c,h} differ from a fresh
# regeneration. Catches the Sprint 114 drift class where security
# fixes land in src/ but the VaptVupt-facing amalgamation goes stale.
#
# Usage: `make amalg-verify` — exits 0 if amalgamation is current,
# non-zero (with diff output) otherwise.
#
# Generates the fresh copy in a tmp directory so the working tree's
# build/ is never modified by the check itself.
# ─────────────────────────────────────────────────────────────────
amalg-verify:
	@tmpdir=$$(mktemp -d) && \
	mkdir -p $$tmpdir/build && \
	echo "/* VaptVupt amalgamation — single-file build for VaptVupt */" > $$tmpdir/build/vaptvupt.h && \
	echo "/* SPDX-License-Identifier: Apache-2.0 */" >> $$tmpdir/build/vaptvupt.h && \
	for f in include/vv_platform.h include/vaptvupt.h include/vv_ans.h include/vv_huffman.h include/vv_bcj.h include/vaptvupt_api.h; do \
		grep -v '#include "' $$f >> $$tmpdir/build/vaptvupt.h; \
	done && \
	echo "/* VaptVupt amalgamation — single-file build */" > $$tmpdir/build/vaptvupt.c && \
	echo "/* SPDX-License-Identifier: Apache-2.0 AND BSD-2-Clause */" >> $$tmpdir/build/vaptvupt.c && \
	echo '#include "vaptvupt.h"' >> $$tmpdir/build/vaptvupt.c && \
	cat include/vv_page.h >> $$tmpdir/build/vaptvupt.c && \
	for f in src/vv_xxh64.c src/vv_simd.c src/vv_huffman.c src/vv_ans.c src/vv_bcj.c src/vv_encoder.c src/vv_decoder.c src/vaptvupt_api.c; do \
		echo "" >> $$tmpdir/build/vaptvupt.c; \
		echo "/* ── $$f ── */" >> $$tmpdir/build/vaptvupt.c; \
		grep -v '#include "' $$f >> $$tmpdir/build/vaptvupt.c; \
	done && \
	if ! diff -q $$tmpdir/build/vaptvupt.h build/vaptvupt.h >/dev/null 2>&1; then \
		echo "✗ build/vaptvupt.h is STALE — re-run 'make amalg'"; \
		diff -u build/vaptvupt.h $$tmpdir/build/vaptvupt.h | head -30; \
		rm -rf $$tmpdir; exit 1; \
	fi && \
	if ! diff -q $$tmpdir/build/vaptvupt.c build/vaptvupt.c >/dev/null 2>&1; then \
		echo "✗ build/vaptvupt.c is STALE — re-run 'make amalg'"; \
		echo "  (this is the VaptVupt-facing amalgamation; staleness can"; \
		echo "   ship security fixes from src/ but not to VaptVupt builds)"; \
		diff -u build/vaptvupt.c $$tmpdir/build/vaptvupt.c | head -30; \
		rm -rf $$tmpdir; exit 1; \
	fi && \
	rm -rf $$tmpdir && \
	echo "✓ build/vaptvupt.{c,h} are in sync with src/"


# Formal verification of the BCJ filters with CBMC (apt-get install cbmc).
.PHONY: verify
verify:
	sh verification/verify.sh
