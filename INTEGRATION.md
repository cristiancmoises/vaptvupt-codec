# Integrating the VaptVupt codec into a host application

This is the integration reference for embedding the VaptVupt compression codec
as the compression layer beneath an application's encryption envelope (for
example, a backup tool that wraps each frame in AES-256-GCM or an ML-KEM + AEAD
construction). It covers the API, the build, the flags that matter, and the
threat-model boundary. Numbers here point to measured data, not headline
claims — see `bench/COMPARISON.md` for the page-sized one-shot API harness,
paired encoder measurements, and separately labeled historical CLI/corpus data.

Current release **2.65.14**.
The wire layout is unchanged from v2.65.10;
valid encoded streams remain compatible. Malformed token extensions, offsets
beyond the declared window, invalid ANS normalization and truncated Huffman
bitstreams are rejected. Changing the streaming encoder's `format_v2` through
reset no longer produces corrupt long-match frames.
Fast mode ignores `format_v2` and retains the four-byte minimum match required
by plain tokens; the previous combination could produce an invalid frame.
Frame footer capacity, checksum tails and decoder spans are checked by remaining
length before advancing a pointer. Both AVX2 prefetch phases validate literal
capacity and match history before forming their lookahead pointer, and
`vv_xxh64(NULL, 0, ...)` is accepted without null-pointer arithmetic.

Copyright 2026 Cristian Cezar Moisés. First-party code and documentation use
Apache-2.0 with an additional option for [page code](COPYING.page).
The XXH64-derived implementation retains BSD-2-Clause attribution
in `NOTICE`. Zupt is a separate userspace consumer, not a former name for this
library or an interchangeable checkout of the broader VaptVupt application. A
kernel adaptation belongs in vaptvupt-linux; Zupt does not require a kernel
module to keep working.

### Frame checksums from Rust

The dependency-free `rust/xxh64` crate exposes the one-shot
`vaptvupt_xxh64::hash(bytes: &[u8], seed: u64) -> u64` in `no_std`
Rust. Hash the concatenated uncompressed contents of all blocks in a
frame with seed zero and compare
the result with the little-endian checksum in the frame footer. For BCJ
frames use the data **before** applying the inverse filter. XXH64 detects
accidental corruption. Authentication requires a separate mechanism.

From the codec checkout, run `make rust-checksum-test` to compare the
native C and Rust checksums in debug and optimized builds. The test
includes inputs through 64 KiB, three seeds and unaligned slices. To run
the crate's fixed vectors separately, use
`cargo test --offline --manifest-path rust/xxh64/Cargo.toml`. The codec
and its C streaming checksum continue to use the C implementation.

### Independent FAST token blocks from Rust

For a Rust consumer decoding an independent FAST page, the
[`vaptvupt-plain-tokens` crate](rust/plain-tokens) accepts the token bytes
of a single version-1 type-1 block with 16-bit little-endian distances.
Pass the payload **after** its three-byte size field and a mutable slice
of the exact declared output length (up to 65536 bytes).
`decode_plain_tokens(payload, output)` returns `Ok(())` after consuming
the entire payload and filling the output exactly. Discard the output on error because
it may already contain decoded bytes. The caller validates frame headers,
block boundaries and the optional checksum. For RAW blocks the caller can
borrow the payload directly. The C API handles other modes and streaming.

Run `make rust-tokens-test` for debug and optimized tests, including every
truncated prefix of fixed overlapping-match fixtures, insufficient output,
independent input/output offsets, and successful reuse after errors.
The fixtures cover 4, 16 and 64 KiB pages and extension-length boundaries.
Given a trusted
2.65.13 CLI, `make rust-token-parity BASELINE_CODEC=/path/to/vaptvupt-2.65.13`
checks both C encoders, both C decoders and the Rust reader. The additional
cases use 4, 16 and 64 KiB pages with checksums on and off.

The Rust frame decoder in `rust/decoder` (3.0.0 development) decodes whole
frames into a caller buffer with `decompress` or `decompress_with`, using
the same frame, block, offset, checksum and BCJ rules as
`vv_decompress_flags`. It decodes RAW, RLE and COMPRESSED blocks and the
SEQ ('S') and SEQ_V2 ('T') ENTROPY blocks of every current mode, and the
legacy 'H', 'A', 'I' and 'C' tags that current encoders no longer emit.
Only legacy blocks allocate (up to about 4 MiB for a 'C' block); allocation
failure returns `Error::OutOfMemory`. Other blocks use up to about 66 KiB of
stack. On the test host it decoded balanced text at about 70% of the AVX2 C
decoder's speed.

`StreamDecoder` follows `vv_dstream_decompress_chunk`: pass each input chunk
with the same output buffer, which must hold the whole frame; `Progress`
reports the bytes consumed, the total bytes written so far and whether the
frame has finished. It decodes one frame, ignores input after its end, and
after an error returns `Error::Corrupt` until `reset`. A different output
buffer returns `Error::Param`. Like the C decoder, it copies each chunk into
an internal buffer that keeps any incomplete block. `make rust-decoder-test` runs the
unit tests; `make rust-decoder-parity` compares both Rust decoders with the
C decoders on valid and mutated frames from the current CLI.

The Rust encoder in `rust/encoder` (3.0.0 development) implements the FAST,
balanced and extreme modes with `compress(src, dst, &Options)`; `compress_bound` gives a
sufficient `dst` size, as `vv_compress_bound` does. Its frames are identical
to `vv_compress` output for every window size and for the checksum, `depth`,
`accel`, `no_rep`, `format_v2`, `compat_v246_5` and BCJ filter options, and
its errors carry the same C codes. It allocates a 1 MiB hash table, match
chains of up to `4 << window_log` bytes, a token buffer of about one block,
about 6 MiB of entropy scratch per 1 MiB block in balanced and extreme
modes, about 24 MiB of optimal-parser state per 1 MiB block in extreme mode
and, with a BCJ filter, a copy of the input. `StreamEncoder` follows
`vv_cstream_compress_chunk`: one block per chunk of at most 1 MiB, the
header with the first chunk and the footer with the last, a content size of
0, the configured window (16 when unset) and no BCJ filters; `reset` starts
a new frame and may change every option except the window.
`compress_chunked` produces the same independent frames as
`vv_compress_mt`. `vaptvupt_encoder::entropy` exposes the
literal and sequence coders, and `make rust-entropy-parity` compares them
with the C coders. `make rust-encoder-test` runs its unit
tests and `make rust-encoder-parity` compares it with the C encoder.

Build the Rust development CLI with `make rust-cli` and run
`build/rust/vaptvupt-rust -h`. Cargo users can also run
`cargo build --offline --release --manifest-path rust/cli/Cargo.toml`.
`make SIMD=0 rust-cli-parity` compares the development CLI against the
scalar C CLI. The Rust CLI encodes sequentially when `-T` selects
independent 4 MiB frames.

### One-shot C consumers of the Rust development codec

On Linux, `make rust-c-api` builds `build/rust/libvaptvupt_c_api.a` for
the one-shot codec, the sequential multi-frame encoder, the frame
metadata reader, the `vvz_*` functions, caller-owned FAST contexts
and the `vv_cstream_*`/`vv_dstream_*`
streaming functions. Use the existing
`vaptvupt.h` and `vaptvupt_api.h` declarations. For example, link with
`cc -Iinclude app.c build/rust/libvaptvupt_c_api.a -ldl -lpthread -lm`.
`make install` (honoring `PREFIX` and `DESTDIR`) installs the Rust CLI
(`./vaptvupt`), `libvaptvupt_c_api.a`, and `include/*.h`.
C destinations may be uninitialized, as from `malloc`. `vv_decompress`
zeroes and then decodes into the destination when the frame's block sizes
fit it; other entry points encode into initialized Rust scratch and copy
only the result. `make rust-c-suite` runs the C test programs against this
archive alone.
The scratch allocation and final copy add memory and runtime costs.
A preliminary Linux x86-64 measurement used the same `bench/bench_encode.c`
harness for C and the Rust C adapter, `-O3 -flto` for C and `rustc -O`
for Rust, 64 KiB fixtures,
three alternating paired runs and each harness's 80 ms calibration.
Median FAST encode times were 1.94, 2.19 and 3.01 times the C times for
varying words, random data and a 43-byte period, respectively.
These measurements cover these fixtures on the test host.

The ABI uses Rust's default panic behavior at an `extern "C"` boundary.
Recoverable errors use the existing negative C codes. Some underlying
encoder allocations are infallible and can abort the process on exhaustion.


`make SIMD=0 rust-c-api-parity` links the same C test against each
backend and compares its frames byte for byte. It also links the
existing exact-buffer and edge-case tests against the Rust archive,
then runs the C CLI linked against Rust through the CLI parity and
contract checks.

`make SIMD=0 rust-stream-c-api-parity` compares the C and Rust streaming
APIs using the same C caller. It compares compressed frames, return codes,
consumed input and cumulative output counts, including resets, invalid
options, changed destination addresses, overflow, terminal errors and
BCJ reversal with a separately delivered footer. It also links the
existing round-trip and decoder-boundary tests against Rust. The boundary
test uses the C XXH64 helper to construct its checksum fixtures.

The streaming adapter keeps decoded history in initialized Rust memory.
Each successful call copies newly decoded bytes into the caller's stable
destination. Finishing a frame republishes the full decoded prefix after
BCJ inversion. Calls after completion return the cumulative size and
consume zero input. The encoder and decoder handles must each be exclusive
to one call at a time.

### Caller-owned FAST contexts

The Rust C adapter implements `vv_fast_context_size`,
`vv_fast_context_alignment`, `vv_fast_context_init` and
`vv_fast_context_compress`. Query size and alignment before allocating the
caller-owned storage. Initialization validates options and capacity before
changing storage, then initializes all bytes for Rust's borrowed slices.
Compression uses the same greedy parser as the owned matcher, with a
512 KiB root map and 16-bit chain entries. The context uses the original
size ceilings of less than 600 KiB for a 4 KiB page and less than 750 KiB
for a 64 KiB page. Encoding writes the frame into the context's scratch,
copies its initialized prefix to the caller and clears the entire scratch
before returning. No heap allocation or free is performed during context
initialization or compression.

`make SIMD=0 rust-fast-c-api-parity` runs the unchanged
`tests/test_fast_workspace.c` with C reference compression/decompression
and the Rust FAST context. The driver namespaces the C reference symbols
to link both implementations into one process. Allocation interception,
failure injection, storage canaries, scratch clearing, epoch rollover and
reuse checks remain active. The test compares 5316 encoded frames against
the C reference.

The Rust compatibility workflow runs these checks and `make rust-checksum-test`
with Rust 1.80.0 and stable. It builds the 2.65.13 reference CLI from commit
`455ab7b63e668348d184e8a96e2b0c2c734b0562`. To reproduce the comparison,
build that revision with `make SIMD=0` in a separate checkout and pass the
resulting executable as `BASELINE_CODEC` to the current build.

On x86-64 GNU/Linux, Rust 1.80.0 passed the eight token tests in debug and
optimized builds, 12,306 checksum comparisons with C at each optimization
level, and 36 token decodes from the two C encoders on 2026-12-12.
The frame comparison checked 219 identical pairs and 876 C decodes.
The independent page reader's eight userspace tests also passed with this
compiler in VaptVupt Linux. These results cover the tested page profile.

### Small independent one-shot inputs

All three modes initialize only reachable hash roots through 4096 bytes.
For independent FAST inputs up to 64 KiB, the 512 KiB map and 16-bit
chain share one allocation. The chain has at most one slot per byte of
the declared window and rounds the input length up to a power of two.
The largest combined request is 640 KiB. Token storage is separate.
Balanced, extreme and streaming matchers retain 32-bit positions.

Check both the bound and the encoder result. A zero return from
`vv_compress_bound` or `vvz_compress_bound` means the size would overflow.
One-shot calls reject input above `VV_MAX_ONESHOT_SIZE` with
`VV_ERR_OVERFLOW` before filtering. For longer streams, feed chunks to
the streaming API or use `vv_compress_mt` with smaller independent frames.
If thread creation fails, the caller drains the queue and joins only
workers that started. If mutex initialization fails, chunks run sequentially.

---

## Five integration points

1. **Link against the amalgamation.** `make amalg` emits
   `build/vaptvupt.c` + `build/vaptvupt.h` — a single translation unit, no
   Makefile wiring required. Include `build/vaptvupt.h`; define
   `VV_DISABLE_SIMD=1` for a build without codec intrinsics/dispatch. An
   amalgamation compiled with `-mavx2` instead requires an AVX2-capable target.

2. **Skip the checksum on decode when an AEAD already authenticates the bytes.**
   If the host wraps the compressed frame in an AEAD (GCM, ChaCha20-Poly1305),
   the outer tag already authenticates the ciphertext, so the codec's XXH64
   footer is redundant work on decode. Pass `VV_DECOMPRESS_SKIP_CHECKSUM`.
   Decode speedups are largest on high-entropy data; re-measure on your inputs.

3. **Drop the checksum on encode in the same situation.** Set
   `opts.checksum = 0` so the encoder omits the XXH64 footer. Pair it with
   `VV_DECOMPRESS_SKIP_CHECKSUM` on decode for the full saving. Only do this
   when an outer AEAD provides integrity — see the threat model below.

4. **Binary-heavy data gets `format_v2` automatically since v2.61.0.** The
   encoder auto-enables min_match=3 ('T' blocks) for binary-detected input in
   balanced/extreme, where it is a measured ratio win; text keeps 'S'. You
   only need `opts.format_v2 = 1` to *force* it for data the detector
   misses, and `opts.compat_v246_5_decoder = 1` to *suppress* it when your
   decode side may be older than v2.33.0. Fast mode always uses plain tokens
   with min_match=4 and ignores `format_v2`. Measure per data class.

5. **Treat any non-OK decode return as a frame-level reject.** Do not attempt
   recovery inside the codec boundary. Propagate the error to the host's
   transaction layer and let it retry from the previous good snapshot. For a
   BCJ-filtered streaming frame, do not expose partial output: the inverse is
   applied to the complete output exactly once, after checksum validation or
   after the final checksumless block.

---

## Minimal API

```c
#include "vaptvupt.h"

/* Encode */
vv_options_t opts;
vv_default_options(&opts);
opts.mode     = VV_MODE_BALANCED;   /* ULTRA_FAST | BALANCED | EXTREME      */
opts.checksum = 0;                  /* outer AEAD authenticates the bytes   */
/* opts.format_v2  = 1; */          /* force v2; auto for binary since v2.61 */
/* opts.filter_auto = 1; */         /* optional: auto x86/ARM64 BCJ on ELF  */

int64_t n = vv_compress(src, src_len, dst, dst_cap, &opts);
if (n < 0) { /* handle VV_ERR_*; insufficient dst is VV_ERR_OVERFLOW */ }

/* Decode (untrusted input) */
int64_t m = vv_decompress_flags(comp, comp_len, out, out_cap,
                                VV_DECOMPRESS_SKIP_CHECKSUM);
if (m < 0) { /* any negative return: reject this frame, do not recover */ }
```

Bound `dst_cap` with `vv_compress_bound(src_len)`. The decoder enforces its own
output and work limits. The API contract is to reject a hostile frame with a
clean negative return; release gates test that behavior under sanitizers and
fuzzing, while formal evidence covers only the selected bounded helpers stated
below.

Only `VV_MODE_ULTRA_FAST`, `VV_MODE_BALANCED`, and `VV_MODE_EXTREME` are valid
`opts.mode` values. Since v2.65.9, `vv_compress` returns `VV_ERR_PARAM` for any
other enum representation and when both `opts.filter_x86` and
`opts.filter_arm64` are set. Choose at most one architecture filter, or use
`filter_auto`, for one-shot compression. The streaming encoder cannot apply a
whole-frame transform while emitting blocks incrementally, so
`vv_cstream_create` returns NULL and `vv_cstream_reset` returns `VV_ERR_PARAM`
for an invalid mode or any BCJ option; use `vv_compress` for filtered frames.
A `window_log` outside 10..24 is likewise rejected before BCJ
allocation or transformation. One-shot decode, streaming decode, and frame-info
parsing reject an input header that sets both BCJ bits. The CLI's `-A 0` setting
is automatic, not disabled: fast uses factor 2 and balanced/extreme use factor
1.

`vv_dstream_decompress_chunk` reports cumulative `written`, including calls
after frame completion; `consumed` remains per-call. Keep the same output
buffer base for the stream. `vv_cstream_reset` now synchronizes the new
`format_v2` option with match-length limits and hash3 enablement. It allocates
required hash3 storage before accepting new options, returning `VV_ERR_NOMEM`
without replacing the current options if that allocation fails.

The decoder requires a terminating byte below 255 for each token length
extension and enforces the frame's advertised window for match offsets. ANS
literal frequencies must sum to the full normalization table before it is
built. Huffman bit writing avoids undefined shifts and reports output overflow;
decoding rejects truncated bitstreams. The CLI validates complete decimal
arguments and known modes, and a failed output flush/close returns failure.
Endpoint regressions cover truncated headers, blocks and footers, oversized
compressed/decompressed lengths, multiframe boundaries, streaming-capacity
retry, and both AVX2 prefetch phases. The pointer-invariant cleanup is not
presented as an observed crash fix; valid encoded bytes remain unchanged.

Since v2.65.10, the encoder skips unused hash4 allocation: 512 KiB less requested memory at
the default window and up to 64.25 MiB at `window_log=24`. Paired internal
measurements against v2.65.9 found +32.3% throughput for 1 KiB fast text and
+17.2%/+39.6% for 1 MiB random input in fast/balanced mode; 1 MiB text was
approximately unchanged. Compressed sizes/hashes matched in all measured
cases. These are allocation savings, not an RSS measurement; see
`bench/COMPARISON.md` for the in-process methodology.

The v2.65.9 sequence decoder also builds its tANS tables directly, reducing
per-block table scratch from 52 KiB to 48 KiB without changing the stream.
Paired pinned in-process measurements found +0.40% text and +1.21% JSON decode
(about +0.80% geometric mean), a modest result that should be re-measured for
the host workload.

SEQ carries a global match count, so an oversize literal run before a later
match is not representable as a midstream matchless entry. v2.65.9 rejects that
SEQ candidate internally and falls back to another lossless block type. This is
transparent to callers: a positive `vv_compress` result still roundtrips, and
valid wire output is unchanged.

---

## Literal-decoder workspaces

The lower-level headers `include/vv_huffman.h` and `include/vv_ans.h` expose
`*_decode_with_workspace` and `*_decode4_with_workspace`. Query the required
size/alignment with `vvh_decode_workspace_size()`,
`vvh_decode_workspace_alignment()`, `vva_decode_workspace_size()`, and
`vva_decode_workspace_alignment()`. The caller must provide exclusive storage
that meets those requirements and does not overlap compressed input or decoded
output. Workspace contents are unspecified after return; reuse is allowed
after either success or failure. NULL/misaligned storage returns `PARAM`,
insufficient capacity returns `OVERFLOW`, and `src_consumed` is mandatory.
The headers describe the zero-literal exception and complete pointer contract.

These helpers allocate no decode table. Existing wrappers retain their
signatures and allocate their own storage. The legacy order-1 ANS context
decoder is not covered. S/T block decoding reuses its existing 48 KiB
sequence-table arena for the literal stage before rebuilding sequence tables;
whole-frame decoding still allocates buffers. Single/four-stream ANS literal
decoding now uses the existing direct-table builder, removing its 4 KiB spread
scratch. GCC 14.3 `-O3` without LTO reports individual function frames dropping
from 4704 to 608 bytes and from 5024 to 960 bytes. Those figures exclude nested
callee frames and do not establish a kernel stack budget; the legacy ANS
context encoder still has a 128 KiB local normalization array.

For one-shot inputs up to 4 KiB in all modes, the encoder initializes only buckets
reachable from input positions and sizes the chain to the next power of two
covering the input, capped by the selected window. The full 18-bit hash
mapping is preserved. At 4 KiB with the default window this avoids requesting
240 KiB of chain storage; it is not an RSS measurement. Larger inputs and
streaming retain the full matcher setup. Paired timings and their controls
are in [bench/COMPARISON.md](bench/COMPARISON.md).

## Caller-owned FAST contexts (development API)

`vv_fast_context_size(max_input)` and `vv_fast_context_alignment()` describe
caller-owned storage for independent inputs of at most 64 KiB. Initialize
it with `vv_fast_context_init`, then reuse it through
`vv_fast_context_compress`. Initialization copies explicit FAST options;
NULL options, other modes, and BCJ/auto-filter requests are rejected.
The storage must be aligned, remain at a stable address, and be exclusive
to one operation at a time. It must not overlap input, output, or the
initialization arguments. There is no destroy operation: the caller frees
its storage when no call can still access it.

Each compression resets dictionary and repeat-offset state, including after
an error. It allocates nothing and has no heap fallback. Supply at least
`vv_compress_bound(src_len)` output bytes; smaller capacities are rejected
before output writes. The original one-shot capacity contract is unchanged.
Token scratch is cleared after parsing. This is not a guarantee that every
byte of caller storage is cleared; callers needing that policy must clear
their entire allocation before releasing it.

For memory-limited processes, build the library in a fresh checkout with
`make SMALL_FAST_CONTEXT=1`. The option changes the internal layout of
caller-owned contexts whose configured maximum input is at most 4096 bytes.
The top 15 hash bits select a directory entry and the low three select
one of eight roots. Each page initializes a leaf on its first insertion.
Lookup and insertion take bounded work and preserve the original hash and
match order. Continue to query the required storage size and alignment
from the library used at runtime. Run `make compact-context-test` to test
this configuration separately. See the [timing comparison](bench/COMPARISON.md).

The output uses the existing v1 frame and RAW/plain-block grammar, without
entropy coding, BCJ, streaming state, or dictionaries shared between inputs.
FAST continues to ignore `format_v2`. The reuse API is intended to preserve
the corresponding one-shot encoder's bytes, not merely produce another
decodable representation. Its size and alignment queries are not fixed ABI
constants; existing public structures and entry points remain unchanged.

Each page of length `n >= 4` reserves `n - 3` consecutive positive
16-bit position codes before parsing. Zero denotes an empty root.
Subtracting the page base turns older positions negative, so lookup
discards them before reading any input. A full map clear occurs on the
first reservation and before the range would wrap. This allows 16 pages
of 4 KiB between clears, four of 16 KiB or one of 64 KiB. Account for
these periodic costs when measuring tail latency. Inputs under four
bytes have no positions. The full 18-bit hash and match order are unchanged.
Workspace also contains metadata, an input-bounded power-of-two chain, and
token scratch. Neither this API nor
the scalar gate is a freestanding kernel library: the shared translation
units retain libc and excluded codec paths. The existing C implementation
also uses native-endian loads/stores for fields specified as little-endian;
big-endian correctness has not been established.

---

## Build targets

- `make amalg` — single-file `build/vaptvupt.{c,h}` for drop-in embedding.
- `make` — the `vaptvupt` CLI and the static library pieces, `-Wall -Wextra -Werror`.
- `make clean && make SIMD=0` — no codec SIMD intrinsics or runtime dispatch.
  Compiler-generated vector operations and system libc implementations are
  separate concerns; this switch alone is not a general-register-only build.
- `make scalar-test` — general-register-only core objects on x86-64/AArch64,
  linked to userspace libraries and exercised by eleven suites. It retains
  stack-usage diagnostics but does not approve a kernel stack budget.
- `make test` — full suite (C suites, reference decoders, differential fuzzer,
  negative corpus, ratio gate, OOM sweep). It also checks current C output in
  Python/JavaScript, including checksum-on/off x86/AArch64 BCJ frames. Allow
  >= 850 s. Every Python subcommand propagates failures, including CLI contract
  checks for malformed options and failed output writes.
- `make verify` — CBMC proofs + Frama-C/Eva analyses of the BCJ filters and the
  decoder's length reader and block-header codec (needs `cbmc`, optionally
  `frama-c-base` + `z3`).

If you vendor `src/` directly instead of the amalgamation, run
`make amalg-verify` in CI: it rebuilds the amalgamation and fails if it
has drifted from `src/`, so a security fix in `src/` cannot silently miss the
embedded copy.

The v2.65.10 length-reader change has an updated formal harness, but CBMC was
unavailable during this release validation. Its historical proof does not
certify the modified reader; regression and sanitizer tests cover the change
dynamically. No new full formal-tool rerun is claimed. The historical evidence
remains limited to its recorded implementations and bounds in `FORMAL_AUDIT.md`
and `verification/README.md`.

---

## Linux kernel readiness

The standalone position helper in `include/vv_page.h` offers
`GPL-2.0-only OR Apache-2.0`. [COPYING.page](COPYING.page) specifies the
additional rights offered for the five historical files. The initial
import already contained those files. Verify pre-import contributions
before distributing a kernel port. Neither the combined library nor
the userspace tests establish eligibility of a complete backend. See the
[kernel licensing rules](https://docs.kernel.org/process/license-rules.html).

The implementation still depends on libc and dynamic allocation. Heap and
stack limits need explicit design and measurement: the legacy ANS context
encoder alone retains a 128 KiB local normalization array. There is no Kbuild/
Kconfig integration, KUnit coverage, or validated cross-architecture,
endianness, and worst-case memory budget. SIMD/FP register use has kernel
context restrictions beyond compiling without intrinsics; consult the
[floating-point API](https://docs.kernel.org/core-api/floating-point.html).
The scalar gate is a userspace portability check, not a kernel build.

The default caller-owned FAST context measures 537,800 bytes for a 4 KiB
input limit and 722,361 bytes for 64 KiB. In the inspected Linux v7.3-rc1 zram
implementation, CPU-hotplug callbacks create a runtime context when each CPU is
brought online. All possible CPUs can therefore acquire one for each compressor
instance, but contexts are not preallocated merely because a CPU is possible.
Before allocator overhead or zram's own buffers, the worst case of one 4 KiB-
profile context per online CPU would consume about 4.10 MiB for 8 CPUs, 32.82
MiB for 64, or 131.30 MiB for 256. At 64 CPUs the compact 4 KiB profile
would use about 8.83 MiB before allocator overhead. The default
64 KiB-profile figures are about 5.51,
44.09, and 176.36 MiB. These projections are arithmetic from the queried
userspace sizes, not measured kernel allocation results, and they make workspace
reduction an upstream gate rather than a later tuning item.

Any future proposal needs a concrete subsystem use case and realistic
measurements against the existing codecs, including page-memory cost,
compression/decompression latency, incompressible data, and failure handling.
Synthetic cache-warm userspace throughput does not establish a zram or
filesystem benefit. A human must review the work, certify the DCO with their
own sign-off, and retain `Assisted-by` attribution for AI assistance; an agent
cannot certify on their behalf. Submission is a reviewable patch series to
the relevant maintainers, not a direct push to the mainline tree. Follow
[AI coding assistants](https://docs.kernel.org/process/coding-assistants.html)
and [submitting patches](https://docs.kernel.org/process/submitting-patches.html).

---

## Threat model (state this to your users)

- A compressed frame (extension `.zupt`) provides **no confidentiality and no
  authentication on its own.** The XXH64 footer is an integrity check against
  accidental corruption, not a MAC: it does not detect deliberate forgery.
- For tamper-resistance the host **must** wrap the compressed bytes in an AEAD
  (AES-256-GCM, XChaCha20-Poly1305) or an authenticated PQ construction. When
  it does, the codec's checksum is redundant and can be skipped (points 2-3).
- The codec's **safe-decompression contract** is that a malformed or
  adversarial frame returns a clean error with bounded resource use, without an
  out-of-bounds access, use-after-free, or unbounded hang. Evidence is empirical
  for the full decoder (differential fuzzing, ASan/UBSan corrupt-input sweeps,
  and DoS reproducers) and bounded/formal for the selected helpers listed in
  `FORMAL_AUDIT.md`; it is not an unbounded proof of the entire decoder.
- The incoming-frame decode path is the primary at-risk consumer in a backup
  pipeline; keep it behind the AEAD and treat decode errors as rejects.
