# VaptVupt

**[Português (Brasil)](README.pt-BR.md)**

An LZ + tANS compression codec in Rust, with a C11 reference implementation and
the same C ABI. No third-party runtime dependencies, an open
wire format with [Python](reference/vv_decoder.py) and
[JavaScript](reference/vv_decoder.js) decoders that reproduce current/default
encoder output byte-exactly, and a test suite that gates every release on
byte-identical output and sanitizer-clean corrupt-input handling. The C decoder
remains canonical for the full legacy H/A/I/C entropy surface; Python retains
limited A-tag coverage, while JavaScript intentionally omits legacy tags.

**Current source: 3.0.0** (branch `v260-master`).
**Latest tagged release and downloads: [v2.65.14](https://git.securityops.com.br/cristiancmoises/vaptvupt-codec/releases/tag/v2.65.14).**

Copyright 2026 Cristian Cezar Moisés. The first-party codec
library, CLI, tests, and documentation are licensed under Apache-2.0. The
XXH64-derived implementation retains its BSD-2-Clause notice; see `NOTICE`.

## What's new in 3.0.0

The codec now runs in Rust. `make` builds the Rust CLI, and
`libvaptvupt_c_api.a` provides every C function declared in `include/`, so
C programs relink without source changes. Output is byte-identical to the
C codec, the wire format is unchanged, and the C sources stay as the test
oracle (`make vaptvupt-c`). See the
[3.0.0 changelog](CHANGELOG.md#v300--rust-codec-with-the-c-abi) for the port,
its parity gates and measured speed relative to C.

## What's new in 2.65.14

The Huffman size estimator now handles the zero- and one-symbol cases before
building its merge tree. This resolves a strict GCC 13 build warning without
changing the estimator's merge order or the tested output bytes. The Rust CI
also checks decoding against frames from the 2.65.13 C CLI. See the
[2.65.14 changelog](CHANGELOG.md#v26514--reusable-fast-page-maps-and-rust-readers) for scope and limits.

FAST reuses its position map across independent pages and bounds the
one-shot map and chain to 640 KiB for inputs up to 64 KiB. Short output
buffers, oversized frames and partial thread startup have new regression
tests. See [integration limits](INTEGRATION.md), [page measurements](bench/COMPARISON.md)
and the [verification scope](FORMAL_AUDIT.md).

Rust applications can [decode plain-token FAST pages](rust/plain-tokens)
and [compute the XXH64 frame checksum](rust/xxh64) without allocating
memory. For streaming input, call `Xxh64::new(0)`, `update` for each chunk,
and `digest` to read the checksum. The development tree adds a
[Rust frame decoder](rust/decoder) that reads current output of every mode,
in one call or from streamed chunks, and a [Rust encoder](rust/encoder) whose
output is identical to the C encoder's in every mode, in one call or as a stream. Both are stages of the Rust port
planned for 3.0.0. Run `make rust-checksum-test rust-tokens-test
rust-decoder-test rust-decoder-parity rust-encoder-test rust-encoder-parity`
to check the Rust components and `make test` for the C codec and reference tools.

The December 13 optimized Clang run passed all 40 checks in the three C
test programs `test_sprint6`, `test_sprint7` and `test_sprint16`.

The new [page helper](include/vv_page.h) is available under GPL-2.0-only
or Apache-2.0. [COPYING.page](COPYING.page) explains the scope of the
additional permission. [Kernel integration](INTEGRATION.md#linux-kernel-readiness)
still requires provenance review and a tested backend.

### Reused contexts on 4 KiB text (2.65.14 development, 2026-12-18)

| Codec | Mean bytes | Encode MB/s | Decode MB/s |
|---|---:|---:|---:|
| VaptVupt FAST | 1419.0 | 214.8 | 2416.5 |
| LZ4 | 1664.1 | 775.7 | 3501.8 |
| Zstd level 1 | 828.5 | 222.6 | 747.5 |
| Zstd level 3 | 781.9 | 267.5 | 1002.2 |
| Zstd level 9 | 699.6 | 28.7 | 1057.1 |

On December 12, FAST took 26.8% less time per encode than 2.65.13 in
this synthetic test. LZ4 encoded fastest and Zstd level 9 produced the
smallest frames, but encoded at 28.7 MB/s. These cohorts repeat eight
pages; with 64 distinct pages FAST decoded text at 1087.2 MB/s, still
ahead of the three Zstd levels. VaptVupt used the scalar build. All checksums were off. LZ4 used raw
blocks. See [all page sizes and test conditions](bench/COMPARISON.md).

An [optional smaller context](INTEGRATION.md#caller-owned-fast-contexts-development-api)
reduces storage for applications that keep many 4 KiB contexts in memory.
See the [memory and latency measurements](bench/COMPARISON.md).

### Released one-shot comparison (v2.65.13, measured 2026-09-30)

The retained `bench/bench_pages.c` harness measured synthetic 4 KiB text in a
process pinned to CPU 4 on an i7-13700HX, Linux 7.2.8, GCC 14.3.0 `-O3 -flto`.
VaptVupt used `VV_DISABLE_SIMD=1`; installed LZ4 1.10.0/Zstd 1.5.7 libraries
retain their own optimizations. These are medians of five calibrated batches,
not individual-call latency percentiles. Each API includes internal setup,
but excludes caller buffer allocation. VaptVupt includes framing/XXH64,
Zstd framing without checksum, and LZ4 raw blocks without framing/checksum.

| One-shot API | Compressed bytes | Ratio | Encode MB/s | Decode MB/s |
|---|---:|---:|---:|---:|
| VaptVupt FAST | 1,412 | 2.901 | 93.396 | 1,514.648 |
| VaptVupt balanced | 956 | 4.285 | 13.362 | 97.903 |
| LZ4 default | 1,652 | 2.479 | 529.302 | 2,325.752 |
| Zstd level 1 | 829 | 4.941 | 138.498 | 447.251 |
| Zstd level 3 | 778 | 5.265 | 166.446 | 569.085 |

The full 60-profile run covers text, records, random and repeating data at
4/16/64 KiB. It does not establish replacement of LZ4/Zstd. Separate five-pair
2.65.12/2.65.13 comparisons reduced extreme encoding latency by 56.27% on
64-byte varying words and 22.84% on 4 KiB varying words; balanced improved
6.72% and 2.65%, respectively. All corresponding bytes match. Controls above
the 4 KiB cutoff include a 1.03% balanced random-input loss at 4097 bytes.
See [measurement details](bench/COMPARISON.md) for all cases and noisy earlier runs.

### Historical bounded context profile (measured 2026-09-06)

Commit `a14e09f` was measured in-process on 64 independent synthetic 4 KiB
text pages, pinned to CPU 4. VaptVupt was built without intrinsics or compiler
auto-vectorization; LZ4 1.10.0 and Zstd 1.5.7 retained their installed
userspace builds. The table includes each format's framing and reports p50
individual-call latency plus batch throughput. It is a userspace measurement,
not a kernel, zram, or general-register-only result.

| API | Ratio | Encode p50 (µs) | Decode p50 (µs) | Encode MB/s | Decode MB/s |
|---|---:|---:|---:|---:|---:|
| VaptVupt FAST caller context, no checksum | 2.868 | 62.536 | 9.206 | 65.7 | 486.2 |
| LZ4 extState | 2.454 | 12.636 | 2.851 | 339.6 | 1495.0 |
| Zstd context, level 1, no checksum | 4.927 | 42.057 | 13.337 | 99.4 | 320.1 |

This profile does not support a claim that VaptVupt supersedes LZ4 or Zstd:
LZ4 is faster here, while Zstd has the stronger ratio. The complete 216-profile
CSV/JSON evidence covers 4/16/64 KiB and six synthetic fixtures; LZO-RLE and
kernel runtime testing were not available. Reproduction details and caveats
are in [bench/COMPARISON.md](bench/COMPARISON.md).

The `9adffc7` to `0e44ff8` caller-context comparison changed the bounded
matcher to 16-bit positions. Queried workspace fell from 1,070,264 to 537,800
bytes at 4 KiB, from 1,131,752 to 574,712 at 16 KiB, and from 1,377,705 to
722,361 at 64 KiB. Three alternating pairs preserved 2,304 frames byte-for-byte.
The stronger non-bypassed batch observations were −12.69% latency on 16 KiB
records and −36.53% on 16 KiB random pages; 4 KiB text was unstable and is
not treated as a repeatable speedup.

A final six-pair `fa86b27` to `a14e09f` comparison covered 216 paired profile
observations and again preserved all 2,304 frames. Dense root clearing at
exactly 4 KiB reduced caller-context encode batch latency by 31.71% for random,
16.22% for records, and 39.13% for repeating pages. Text improved only 1.07%
and split three pairs each way, so it remains a small, noisy observation. The
complete-binary comparison also found a 2.36% decode batch loss for 64 KiB
records in all six pairs and a 12.24% 4 KiB text decode-p95 loss in five; these
trade-offs are retained rather than hidden behind the favorable encode results.

Paired encoder-only measurements against v2.65.10 found 2.7× fast encoding on
1 KiB text and +10.7% on 4 KiB text; larger-input controls were within ±0.4%.
In the ordinary one-shot path, the shortened chain requests 240 KiB less memory
for 4 KiB input with the default window, while that path's 32-bit primary hash
map still requests 1 MiB. This is separate from the caller-owned context above,
whose 16-bit primary map occupies 512 KiB. Measured valid compressed outputs
were byte-identical. Full methodology and controls are in
[bench/COMPARISON.md](bench/COMPARISON.md).

The preceding v2.65.10 release avoided allocating unused secondary hash4 tables:
512 KiB less requested memory at the default window, up to 64.25 MiB at the
largest window. Paired internal encoding measurements against v2.65.9 found
+32.3% throughput on 1 KiB fast text, +19.7% on 4 KiB fast text, and
+17.2%/+39.6% on 1 MiB random data in fast/balanced mode. Large text was
approximately unchanged, and all measured compressed sizes and hashes matched.
These are in-process microbenchmarks; methodology and allocation-versus-RSS
limits are in [bench/COMPARISON.md](bench/COMPARISON.md).

### Historical v2.65.10 deterministic generated-v1 suite (measured 2026-09-06)

These subprocess measurements used v2.65.10 from clean commit `9d9433d` on
2026-09-06, on an Intel Core i7-13700HX, Linux 7.2.3,
gcc 14.3, pinned to core 2. Each cell is the median of 7 measured runs after
1 warm-up; zstd 1.5.6 ran single-threaded and lz4 is 1.10. Every decode was
verified against the generated input by SHA-256. Cells are
`ratio @ encode/decode MB/s`; ratio = raw / compressed.
These are historical v2.65.10 timings, not measurements of v2.65.13.

| file | vv-fast | vv-balanced | lz4-1 | zstd-1 | zstd-3 |
|---|---|---|---|---|---|
| text.txt | 3.707 @141.3/397.5 | 7.055 @62.3/346.3 | 2.907 @280.6/381.4 | 5.768 @202.5/346.2 | 6.198 @185.6/356.1 |
| records.jsonl | 3.142 @138.8/419.6 | 5.707 @53.8/353.6 | 3.505 @285.5/432.4 | 7.071 @216.8/344.5 | 6.521 @187.6/339.2 |
| records.bin | 1.347 @79.8/414.5 | 2.016 @18.6/249.5 | 1.371 @255.4/414.2 | 1.934 @191.9/348.5 | 2.183 @126.5/308.9 |
| random.bin | 1.000 @383.3/443.8 | 1.000 @265.5/437.3 | 1.000 @397.3/385.8 | 1.000 @323.3/357.2 | 1.000 @280.3/343.9 |

These four deterministic fixtures show workload-dependent trade-offs, not a
universal ordering. On this run `vv-balanced` has the best text ratio and a
small decode lead over zstd-1/3 on generated JSON, but zstd compresses both
text families much faster and has the better JSON ratio. Record-binary results
split by level, while all codecs store the random fixture effectively raw.
`vv-fast` beats lz4-1 on text ratio but not on JSON or record-binary ratio, and lz4
compresses those fixtures substantially faster. Measure the intended workload.
On random input, fast encoding reaches 383.3 MB/s versus lz4-1's 397.3 MB/s;
all five tools produce approximately raw-sized output.

The suite is generated without external corpus files and requires the full
vv-fast/vv-balanced/lz4-1/zstd-1/zstd-3 matrix. JSON records host/tool
provenance; CSV records fixture hashes and measurements. The run fails on a
command error, missing required codec, or SHA-256 decode mismatch. Reproduce
with an lz4 1.10 binary first on `PATH`:

```sh
PATH=/path/to/lz4-1.10/bin:$PATH taskset -c 2 \
  python3 bench/competitive.py --generated-suite --vv ./vaptvupt \
  --runs 7 --warmups 1 --csv generated-v1.csv --json generated-v1.json
```

Full data and methodology are in
[bench/COMPARISON.md](bench/COMPARISON.md).

### Historical 11-file corpus excerpt (measured 2026-07; output revalidated 2026-09)

Single-core AVX2 x86-64, gcc 13 `-O3 -flto`, zstd 1.5.6 `--single-thread`,
lz4 1.10.0. CLI subprocess timing, best of 3, 11-file mixed corpus
(logs/JSON/CSV/XML/markdown/source/ELF/float-records/struct-records plus
random and pure-repetition controls). This compact summary and the full table
in [bench/COMPARISON.md](bench/COMPARISON.md) are distinct July timing runs in
the same stated benchmark family: ratios agree, while throughput cells retain
each run's own measurements. The comparison guide carries the full corpus and
detailed methodology.
Cells are `ratio @ encode/decode MB/s`; ratio = raw / compressed, higher is
better.

| file | vv-balanced | vv-extreme | zstd-3 | zstd-9 | lz4-1 |
|---|---|---|---|---|---|
| access.log | 6.322 @46/375 | 8.045 @2/459 | 6.496 @241/329 | 8.238 @58/551 | 4.070 @195/209 |
| data.json | **5.435 @68/552** | **6.078 @2/484** | 5.241 @150/603 | 5.801 @62/674 | 2.889 @329/216 |
| table.csv | **3.210 @26/320** | 3.728 @1/290 | 3.189 @117/292 | 3.811 @35/318 | 2.053 @242/366 |
| catalog.xml | 11.195 @51/382 | **13.559 @2/505** | 11.897 @205/228 | 12.563 @63/452 | — |
| text.md | 2.772 @29/297 | 2.812 @5/204 | 2.872 @40/199 | 3.146 @26/195 | — |
| sensors.bin (float records) | **1.398 @13/237** | — | 1.176 @119/134 | — | — |
| structs.bin (24-B records) | **1.719 @13/314** | — | 1.595 @86/250 | 1.600 @41/268 | — |

Where each side wins:

- `balanced` beats zstd-3 on ratio for JSON, CSV, and record-style binary
  (sensors 1.398 vs 1.176, +19%; structs 1.719 vs 1.595, +8%; structs even
  beats zstd-9's 1.600) and roughly ties it on logs.
- zstd-3 still wins xml/text/source ratio by 2–6%, and remains 1.5–4×
  faster at *compressing* text-family input.
- zstd-19 still wins maximum ratio on record binary (sensors 1.469,
  structs 1.902) at single-digit MB/s; `balanced` gets most of the way
  there at about twice that speed.
- `extreme` beats zstd-3 broadly and now takes xml and json from zstd-9
  on this corpus (xml 13.559 vs 12.563, json 6.078 vs 5.801); zstd-9
  keeps text/source/logs and zstd-19 keeps the maximum-ratio tier.
- `fast` beats lz4-1 on ratio on 7 of the 11 corpus files (e.g. access.log
  4.355 @44/103 vs 4.070 @195/209), and loses on xml and pure repetition —
  while lz4 remains several times faster at compressing.
- Decode leans VaptVupt's way at the default level: `balanced` decodes
  faster than zstd-3 in this run on logs (375 vs 329 MB/s), CSV (320 vs
  292), text (297 vs 199), and records (314 vs 250); on JSON the two are
  close and zstd-3 edges it (552 vs 603).
- Incompressible input encodes at 125–185 MB/s across modes in this run
  (was ~31 before v2.61.0's default skip acceleration and early-RAW bail);
  zstd-1 does 201, lz4-1 433 on the same 1 MiB random file.

This historical table retains the v2.65.0/v2.65.6 11-file corpus measurement
because the same 11 files reproduced their recorded compressed sizes on
v2.65.9. The 2026-09 release validation rechecked output sizes and correctness; its
throughput cells remain tied to the stated 2026-07 benchmark host and are not
fresh v2.65.9 timings. It complements rather than overrides the generated-v1
suite above.

Recent releases, newest first:

- **v2.65.14** — reuse the FAST position map across independent pages and
  bound the one-shot map and chain to 640 KiB. Add allocation-free Rust XXH64
  and a Rust reader for independent v1 FAST plain-token blocks, checked
  against frames from the 2.65.13 and 2.65.14 C CLIs. The frame layout is
  unchanged.
- **v2.65.13** — bound small balanced/extreme match chains and avoid clearing
  unreachable roots, including extreme's first-block prepass. Add allocator
  failure/limit and exact streaming-byte-parity coverage. The tested frame
  bytes and existing interfaces remain unchanged.
- **v2.65.12** — relicense first-party work under Apache-2.0, preserve the
  XXH64-derived BSD-2-Clause notice, and distribute new source releases as
  signed-tag `.zupt` packages. Codec behavior and the wire format are unchanged.
- **v2.65.11** — fast one-shot inputs up to 4 KiB initialize only reachable
  hash buckets and use a smaller match chain, preserving the 18-bit hash
  mapping. Fast mode keeps plain-token minimum matches at four even when
  `format_v2` is requested. New single/four-stream Huffman and ANS literal
  workspace helpers let callers supply table storage; S/T blocks reuse their
  existing 48 KiB sequence-table arena for those literals. Single/four-stream
  ANS literal decoding now builds tables directly, removing its 4 KiB spread
  scratch. This does not make whole-frame decoding allocation-free.
  The caller-owned FAST context uses compact positions, resets independent
  page history without allocation, and has exact 4 KiB reset tuning. Footer,
  checksum, decoder-span and AVX2-prefetch pointer invariants are hardened.
  `SIMD=0` disables codec intrinsics and dispatch; `make scalar-test` checks a
  general-register-only core in userspace. `bench/bench_pages.c` compares
  one-shot/context APIs on deterministic 4/16/64 KiB fixtures, with framing,
  checksum, retained-memory and measured losses disclosed.
- **v2.65.10** — avoids unused hash4 allocations and fixes corrupt streaming
  output after changing `format_v2` through `vv_cstream_reset`. Token decoding
  requires the length-extension terminator and enforces the frame's declared
  window. Completed streaming decodes keep reporting cumulative `written`.
  Huffman coding fixes a bit-writer shift/overflow defect and rejects truncated
  bitstreams; literal ANS decoding validates frequency totals before building
  tables. The CLI rejects malformed numeric options and unknown modes, and
  reports output flush/close failures. `make test` now propagates every Python
  subcommand failure. Valid wire layout is unchanged. The updated length-reader
  formal harness has not been rerun with CBMC; see the verification scope below.
- **v2.65.9** — builds sequence tANS decode tables directly, removing 4 KiB
  of per-block sequence-table scratch (52 KiB to 48 KiB). Paired pinned
  in-process decode measurements improved +0.40% on text and +1.21% on JSON
  (about +0.80%
  geometric mean): modest, workload-dependent gains with identical wire
  output. Streaming decode now applies the x86 or ARM64 BCJ inverse exactly
  once at frame completion, after checksum validation or after the final
  checksumless block. The release also rejects invalid one-shot API mode enums
  and simultaneous architecture filters with `VV_ERR_PARAM`; the streaming
  encoder rejects invalid modes and BCJ options rather than silently ignoring
  filters it cannot apply. It corrects `-A 0` help and adds the deterministic
  generated-v1 benchmark matrix. A rare
  unrepresentable SEQ candidate (a >65,535-byte literal run before a later
  match) now falls back losslessly instead of emitting an undecodable frame;
  `test_seq_v2` covers the direct case and end-to-end reproducer (21/21). The
  Python and JavaScript references now handle trailing LL-only entries with a
  C-equivalent bound and perform exact x86/AArch64 BCJ inverses. The private
  one-shot BCJ input copy is explicitly scrubbed before it is freed.
- **v2.65.8** — decoder security and API hardening: closes an AVX2
  truncated-offset read after extended literals, rejects NULL streaming
  chunks, enforces stable streaming output buffers, and refreshes the
  release-facing comparison metadata.
- **v2.65.7** — security and streaming performance: repaired the SEQ
  safe-zone bound for a combined maximum literal/match sequence, validates
  the declared 10..24 window, restores streaming `accel=0` auto behavior,
  and removes quadratic streaming-decode buffer shifts. The test and CI
  gates now propagate sanitizer, OOM, and fuzz failures.

- **v2.65.6** — documentation refresh: regenerated the head-to-head
  measurement, corrected stale release-artifact version numbers, and
  brought the "recent releases" summary current (docs only; no code
  change, output byte-identical).
- **v2.65.5** — test infrastructure: a guard in `make test` forces the
  default HUFFMAN4 literal format and requires both the Python and
  JavaScript reference decoders to decode it byte-exactly.
- **v2.65.4** — fixed the broken single-file amalgamation build (it
  omitted the BCJ source added in v2.60.x) and completed both reference
  decoders with HUFFMAN4 (`lit_fmt=4`) support, so they now decode
  default output byte-exactly.
- **v2.65.2 / v2.65.3** — extreme-mode encode ~2x faster (byte-identical
  collector speedups); capped a per-block virtual allocation in the
  extreme prepass (memory hygiene for overcommit-strict systems).
- **v2.63.0-v2.65.0** — the extreme-mode optimal parser gained
  repeat-offset pricing, entropy-aware literal pricing, and
  residual-literal pricing from a greedy prepass. Net effect vs
  v2.62.0: xml -13%, json -7%, csv -2%; extreme now takes **xml and
  json from zstd-9** on this corpus, and the pure-repetition quirk is
  gone. (v2.65.1 evaluated offset-code pricing and shipped it off by
  default -- a measured negative result, documented so it is not
  re-tried blind.)
- **v2.61.0-v2.62.0** — the encoder speed/ratio program: default-on
  skip acceleration (incompressible input 31 -> 200+ MB/s), fast-mode
  decode +55%, Huffman4 decode refill hoist (+13-15% balanced decode),
  per-block allocation consolidation, and two latent-corruption fixes
  (zero-match SEQ blocks, a Path A/B scratch overlap).

`extreme` still targets ratio, not speed (~2 MB/s on its optimal-parse
path since v2.65.2's collector speedups; was ~1).

### v2.52-era Silesia measurement

Earlier numbers on the Silesia corpus, measured on a single-core Intel Xeon
@ 2.80 GHz (gcc 13, AVX2) against gzip 1.12, zstd 1.5.5, lz4 1.9.4, xz 5.4.5
(kept for continuity; see [bench/COMPARISON.md](bench/COMPARISON.md)):

| file | gzip-9 | zstd-3 | zstd-19 | xz-9 | vv-extreme |
|---|---|---|---|---|---|
| xml | 8.071 | 8.363 | 11.751 | 11.793 | 9.647 |
| reymont | 3.640 | 3.413 | 4.918 | 5.031 | 3.863 |
| dickens | 2.646 | 2.778 | 3.576 | — | 2.992 |
| libc.so (x86, `--bcj`) | 2.230 | 2.150 | 2.556 | 2.759 | 2.251 |

- On text and structured text, `extreme` beats gzip-9, zstd-1, zstd-3, and
  every lz4 level. It does not beat zstd-19 or xz-9, which target maximum
  ratio at much lower encode speed.
- On x86 machine code, the opt-in `--bcj` filter raises `extreme` past
  gzip-9 (2.251 vs 2.230 on libc); without it, vv trails gzip-9 on binary.
- On AArch64 machine code, the opt-in `--bcj-arm64` filter (BL + ADRP) adds
  +2.4–4.6%; it narrows the gap to gzip-9 but does not close it.
- `--auto-filter` picks the right filter from the file's ELF/PE/Mach-O header,
  so the binary-ratio wins above need no manual architecture flag.
- zstd-19 and xz-9 win on binary ratio overall; vv does not target that tier.

Throughput, dickens, in-process best-of-7 (MB/s, v2.52-era — predates the
v2.61.0 encoder speed work):

| codec | ratio | encode | decode |
|---|---|---|---|
| lz4-1 | 1.585 | 247 | 669 |
| zstd-1 | 2.391 | 130 | 469 |
| zstd-3 | 2.778 | 92 | 346 |
| vv-fast | 1.992 | 64 | 588 |
| vv-balanced | 2.647 | 10 | 410 |
| vv-extreme | 2.992 | 0.3 | 470 |

Decode is competitive: `extreme` decode is on par with zstd-1 while
compressing better. Encode remains the weaker axis — `balanced` is typically
1.5–4× slower than zstd-3 on text because it walks a depth-24 match chain to
buy the ratio above — but since v2.61.0 it is no longer pathological on
incompressible or record-style input (see the head-to-head table above).

## Build

```sh
make            # Rust CLI (./vaptvupt)
make vaptvupt-c # C11 reference oracle (./vaptvupt-c, -O3 -flto)
make test       # full suite: test-c + rust-test (see Testing)
make install    # installs ./vaptvupt, libvaptvupt_c_api.a, and include/*.h (PREFIX/DESTDIR)
```

Requires `rustc` (1.80+) for the default Rust CLI and a C11 compiler (gcc/clang)
for the C oracle and C test suite. The default x86-64 C decoder uses AVX2;
use a clean `SIMD=0` build for targets without it. Build variants:

```sh
make ENABLE_THREADS=1   # multi-threaded encode
make pgo                # profile-guided build (needs a corpus in /tmp/silesia)
make clean && make SIMD=0  # codec SIMD intrinsics/dispatch disabled
make scalar-test          # general-register-only core, userspace tests
```

Debian/Ubuntu: `apt install build-essential`. Arch: `pacman -S base-devel`.
Fedora: `dnf install gcc make`. The build uses only the C standard library.

## Release package

The [v2.65.14 release](https://git.securityops.com.br/cristiancmoises/vaptvupt-codec/releases/tag/v2.65.14) provides two unencrypted Zupt archives:

- `vaptvupt-codec-2.65.14-source.zupt`: source from the signed Git tag.
- `vaptvupt-codec-2.65.14-linux-x86_64.zupt`: static scalar Linux x86-64 CLI.

Verify `SHA256SUMS.asc` against the published release key after checking its
fingerprint independently, then check the downloaded archive against its
entry in `SHA256SUMS`. No Windows, BSD, or ARM binary is supplied in this
release. Existing `.tar.gz` assets from older releases remain unchanged.

With Zupt 5.2.9 or later, inspect, verify, and extract a package as follows:

```sh
zupt list vaptvupt-codec-2.65.14-source.zupt
zupt test vaptvupt-codec-2.65.14-source.zupt
zupt extract -o ./vaptvupt-codec-2.65.14 \
  vaptvupt-codec-2.65.14-source.zupt
```

For maintainers, maximum compression is selected explicitly:

```sh
zupt compress --vv -l 9 vaptvupt-codec-2.65.14-source.zupt \
  vaptvupt-codec-2.65.14/
```

The release archive is not encrypted. Verify its `SHA256SUMS` entry and the
signed Git tag before building. The package is a Zupt archive container, not a
single raw `.zupt` codec frame produced by the `vaptvupt` CLI.

## Use

CLI:

```sh
vaptvupt -c -m extreme -o file.zupt file     # compress (modes: fast, balanced, extreme)
vaptvupt -d -o file.out file.zupt           # decompress
vaptvupt -c -m balanced -w 24 -o big.zupt big # larger window (long-range data)
vaptvupt -c -m extreme --bcj -o code.zupt prog # x86 BCJ filter (machine code)
vaptvupt -c -m extreme --bcj-arm64 -o a.zupt a  # AArch64 BCJ filter (BL + ADRP)
vaptvupt -c -m extreme --auto-filter -o o.zupt f # detect ELF/PE/Mach-O, pick the filter
```

`-w N` sets the window log (10-24 = 1 KiB-16 MiB, 0 = auto). `--bcj`
(`--filter x86`) and `--bcj-arm64` (`--filter arm64`) apply the reversible
x86 and AArch64 branch filters; they are mutually exclusive. `--auto-filter`
(`--filter auto`) sniffs the input's executable header and selects the
matching filter automatically, or none if unrecognised. `--fast` skips the
XXH64 footer. All of `-w`, `--bcj`, `--bcj-arm64`, and `--auto-filter` are
opt-in and do not change default output.

Compressed files use the `.zupt` extension by default (`vaptvupt -c file`
writes `file.zupt`; `vaptvupt -d file.zupt` writes `file`). The on-disk frame
format is unchanged, so legacy `.vv` files still decode and `vaptvupt`
recognises a frame by its header regardless of the filename.

`-D N` / `--depth N` overrides the match-finder chain depth (1..4096; 0 keeps
the per-mode default of fast=4, balanced=24, extreme=256), trading encode
speed for ratio along a smooth monotonic curve. It is opt-in and decodable by
any decoder; `-D 0` is byte-identical to the mode default. Measured on dickens
(balanced):

| `-D` | ratio | encode MB/s |
|---|---|---|
| 4 | 2.520 | 15.1 |
| 8 | 2.574 | 13.3 |
| 16 | 2.625 | 11.0 |
| 24 (default) | 2.647 | 9.6 |
| 48 | 2.665 | 7.7 |
| 128 | 2.670 | 5.4 |

Returns diminish past `-D 48`. Note the honest limit (v2.60-era numbers,
before the v2.61.0 speed work): encode speed is bound by per-position
overhead, not chain depth — `-m fast -D 1` reached ~79 MB/s (vs zstd-1 at
~130 and lz4 at ~247). v2.61.0 narrows but does not close that gap on
compressible text. Decode is competitive (vv-extreme ≈ zstd-1). See
`bench/COMPARISON.md`.

`-A N` / `--accel N` (0..64) controls lz4-style position-skip acceleration:
after a run of consecutive no-match positions the parser advances by more
than one byte, skipping the hash/insert work on unmatchable regions.
**Since v2.61.0 the default `0` means auto**: fast mode uses ramp factor 2,
balanced/extreme use 1 with the stride capped at 8; the ramp resets on every
match, so compressible regions are parsed exactly as before. An explicit
`-A` value is honored unchanged. The encoder also stores a block raw
immediately when 128 KB pass without a single match (early-RAW bail),
instead of finishing a doomed parse. Output remains decodable by any
decoder. On incompressible or already-compressed input the speedup is large
(~31 → 120–190+ MB/s); on compressible input the auto setting's ratio cost
is negligible-to-zero (the ratio gate holds at ±0 bytes). Measured before
the new default, in fast mode (`-A 0` here is the old hard-off):

| input | `-A 0` (old off) | `-A 8` | `-A 32` |
|---|---|---|---|
| random 8 MiB | 1.000 @ 60 MB/s | 1.000 @ 547 MB/s | 1.000 @ 569 MB/s |
| gzip'd text | 1.000 @ 53 MB/s | 1.000 @ 500 MB/s | 1.000 @ 516 MB/s |
| dickens (text) | 1.992 @ 69 MB/s | 1.988 @ 68 MB/s | 1.930 @ 72 MB/s |

A larger explicit value (e.g. `-A 8`+) remains useful with `-m fast` on
mixed/already-compressed data where maximum skip throughput matters.

Format v2 is now adaptive: since v2.61.0, balanced and extreme auto-enable
`--format-v2` (min_match=3, `'T'` entropy blocks) when the input is detected
as binary — measured +19% ratio on float-record data and +8% on struct
records. Output produced this way requires a v2.33.0+ decoder; library users
who must stay readable by older decoders can set
`vv_options_t::compat_v246_5_decoder`, which suppresses the auto-enable (and
lit_fmt=4). Explicit `--format-v2` forces min_match=3 for balanced/extreme
input. Fast mode ignores this option and keeps min_match=4, as required by
its plain-token format.

`--no-rep` disables rep-match probing in the parser. In fast mode (which has no
entropy stage, so a rep match's short-offset code is not actually cheaper) the
greedy rep preference can block better chain matches. The effect is **strongly
data-dependent and specialized**: it helps data with many short repeated
structures (logs, JSON, CSV, delimited records), and hurts most general text
and binary. It is opt-in (default keeps rep enabled, byte-identical). Measured
in fast mode:

| input | rep (default) | `--no-rep` | Δ ratio |
|---|---|---|---|
| recs.ndjson | 4.851 | 5.027 | **+3.5%** |
| data.csv | 1.997 | 2.055 | **+2.8%** |
| app.log | 3.306 | 3.360 | **+1.6%** |
| samba | 3.117 | 3.142 | +0.8% |
| xml | 5.254 | 5.210 | −0.85% |
| mozilla | 2.114 | 2.098 | −0.76% |
| nci | 6.660 | 6.611 | −0.74% |
| ooffice | 1.598 | 1.593 | −0.31% |
| dickens | 1.992 | 1.992 | ~0% |

On the full Silesia corpus `--no-rep` is **net-negative** (7 of 12 files
regress), so it is not a general improvement and not a default candidate — it is
a targeted knob for log/JSON/CSV-style workloads with heavy short-repeat
structure. Speed is also data-dependent (dickens +8%, samba +4%, but
recs.ndjson −8%, where rep was cheaply skipping chain walks). On
balanced/extreme, which entropy-code (making rep offsets genuinely cheaper), rep
stays beneficial; `--no-rep` is intended for `-m fast` on structured data only.

Library (one-shot):

```c
#include "vaptvupt.h"

vv_options_t opt;
vv_default_options(&opt);            /* balanced, checksum on */
opt.mode = VV_MODE_EXTREME;

int64_t n = vv_compress(src, src_len, dst, dst_cap, &opt);
if (n < 0) { /* negative is an error code */ }

int64_t m = vv_decompress(dst, (size_t)n, out, out_cap);
```

`vv_compress_bound(src_len)` gives a safe destination capacity. Streaming
(`vv_cstream_*`), multi-threaded (`vv_compress_mt`), and context-reuse APIs
are declared in `include/vaptvupt.h`.

For lower-level literal decoding, `include/vv_huffman.h` and
`include/vv_ans.h` expose `*_decode_with_workspace` and
`*_decode4_with_workspace`, with size/alignment queries. The caller owns the
exclusive, non-overlapping workspace. These helpers avoid their own table
allocation; the complete frame decoder still allocates memory. See
[INTEGRATION.md](INTEGRATION.md#literal-decoder-workspaces).

## Wire format

The format is specified in [FORMAT.md](FORMAT.md): a 16-byte frame header
(magic, version, flags, mode hint, window log, content size), one or more
blocks (raw, RLE, token, or entropy-coded), and an optional XXH64 footer.
Reference decoders that reproduce current/default C encoder output byte-exactly
are implemented in [Python](reference/vv_decoder.py) and
[JavaScript](reference/vv_decoder.js); the differential fuzzer cross-checks C
against Python on every `make test`. The C decoder remains canonical for the
complete legacy entropy surface.

Header `flags`: bit0 = XXH64 footer present, bit1 = reserved (must be zero),
bit2 = x86 BCJ filter applied, bit3 = AArch64 BCJ filter applied. Offsets are
2 bytes for window log <= 16, 3 bytes for <= 24 (the 16 MiB maximum). The two
BCJ bits are mutually exclusive in valid encoder output. The C one-shot,
streaming, and frame-info paths reject a frame that sets both. Decoders validate
a present checksum before applying the selected inverse once; without a
checksum they apply it once after the final block.

## Testing

The Sprint 6 and Sprint 16 suites retain absolute decode-speed gates of
500 MB/s and 100 MB/s on their respective fixtures. They also check decoded
lengths and bytes. Measure speed with an optimized build; sanitizer overhead
and shared CPU contention can fail these gates. Preserve such failures and
report correctness checks and optimized timing results separately.

To build without codec SIMD intrinsics or runtime dispatch, use
`make clean && make SIMD=0`. `make scalar-test` separately compiles the core
with general-register-only flags on x86-64/AArch64 and runs eleven userspace
suites. Neither command is a kernel build or a kernel stack-budget approval;
the ordinary scalar build may still use compiler-generated vector operations
or the system C library's implementations.

On Linux, `make small-alloc-test mt-failure-test` checks allocation limits,
temporary buffer cleanup and worker startup failures. To compare trusted
builds, run `python3 tests/version_parity.py /path/to/2.65.13/vaptvupt ./vaptvupt`.
The test compares 201 frame pairs and runs both decoders on each output.

`make test` runs:

- 26 C test binaries (roundtrip, Huffman, tANS, streaming, edge cases, adversarial
  safe-zone, DoS reproducers, BCJ filter, and more).
- The Python reference decoder against current C output, plus the JavaScript
  reference decoder when a working `node` runtime is available. Current S/T,
  HUFFMAN4, and x86/AArch64 BCJ output are covered byte-exactly. The C decoder
  remains canonical for legacy H/A/I/C; Python retains limited A-tag support,
  while JavaScript intentionally omits those legacy tags.
- A differential fuzzer (5200 cases, fixed seed) cross-checking C and Python.
- A reference-decoder guard that forces default-format (HUFFMAN4)
  blocks and requires both the Python and JavaScript references to
  decode them byte-exactly when Node is available (added v2.65.5; fails if the
  format is not exercised).
- The negative corpus (malformed frames must be rejected, not crash).
- An OOM-robustness sweep that fails each allocation point reached by its
  baseline compress/decompress fixture in turn and asserts a clean error or
  success. AddressSanitizer detected no leak or use-after-free on the swept
  paths. The harness first verifies that the randomized baseline frame
  roundtrips before injecting any failure.
- The ratio gate (every fixture within +/- 0 bytes of the committed
  baseline) and an informational decode-speed gate.
- The competitive harness self-test and the `-w` CLI test. Release validation
  separately runs the full generated-v1 matrix, verifies every decode by
  SHA-256, and emits reproducibility metadata.
- CLI contract regressions for malformed options and failed output writes;
  every Python subcommand in `make test` propagates its failure to the target.
- Literal-workspace size/alignment, malformed-stream and wrapper-equivalence
  checks; Linux allocation interposition verifies allocation-free helpers and
  the S/T arena reuse. Small fast frames and fast+`format_v2` roundtrip tests
  guard the page setup and plain-token match-length fix.
- Stream format-reset equivalence with fresh contexts, length-extension
  terminators, declared-window limits, cumulative completion output, Huffman
  truncated streams and bit-writer bounds, and ANS frequency normalization.
- Direct-vs-legacy tANS decode-table equivalence and whole/split streaming BCJ
  roundtrips for x86 and ARM64 with checksums both enabled and disabled.
- Exact decoder endpoints for truncated headers, blocks and footers; oversized
  compressed/decompressed lengths; multiframe boundaries; streaming-capacity
  retry; and both AVX2 prefetch phases.
- `test_seq_v2` 21/21, including rejection and lossless fallback for an
  oversize nonterminal literal run; both reference decoders consume trailing
  LL-only entries with C-equivalent bounds, reject dual-BCJ headers, and invert
  x86/AArch64 BCJ output with checksums on and off.

Corrupt-input handling is checked under AddressSanitizer and
UndefinedBehaviorSanitizer; releases that touch the decoder run a
corrupt-input sweep (12,000+ cases) clean under both. The v2.61.1 release
was additionally validated with the full 22-suite run under
`-fsanitize=address,undefined -fno-sanitize-recover=all` and an
ASan+UBSan+LeakSanitizer roundtrip sweep (11 corpus files × 3 modes,
byte-exact, no leaks). The build is `-Wall -Wextra -Werror`.

Historical formal evidence uses CBMC (`make verify`, or
`sh verification/verify.sh`): for all inputs up to a bounded size, the x86 and
AArch64 BCJ filters are proven memory-safe and lossless
(`inverse(forward(x)) == x`); the executable-header detector is proven
memory-safe on arbitrary/truncated input; the decoder's variable-length
integer reader (`read_ext_len`) is proven never to read past the input end;
and the block-header pack/unpack is proven a lossless round trip with
in-range accessors for any header. A second tier of Frama-C/Eva
abstract-interpretation analyses (run with `frama-c-base`) independently
confirms the historical `read_ext_len` and block-header accessors raise no
runtime error for any input. v2.65.10 changes `read_ext_len` to reject missing
terminators and updates its harness, but CBMC was unavailable for this release
validation. The earlier proof does not establish the changed implementation;
current evidence for that change is regression testing and sanitizers. See
[verification/README.md](verification/README.md).

## Repository layout

```
src/        codec (encoder, decoder, tANS, Huffman, BCJ, xxh64, API, CLI)
include/    public header (vaptvupt.h) and internal headers
reference/  Python and JavaScript decoders for current/default encoder output
tests/      C suites + Python fuzzer/gate/CLI tests + OOM-robustness sweep
bench/      CLI and one-shot API benchmarks, plus COMPARISON.md
verification/ CBMC formal-verification harnesses for the BCJ filters
```

## Documentation

- [FORMAT.md](FORMAT.md) - wire-format specification.
- [bench/COMPARISON.md](bench/COMPARISON.md) - measured ratio/throughput vs
  gzip, zstd, lz4, xz, plus the `--bcj` and `-w` results.
- [SECURITY.md](SECURITY.md) - threat model and what the codec does and does
  not protect against.
- [CHANGELOG.md](CHANGELOG.md) - per-release history.
- [DEPLOY.md](DEPLOY.md) - release procedure.

## License

Copyright 2026 Cristian Cezar Moisés.

The first-party source and documentation are licensed under the Apache License,
Version 2.0. See [LICENSE](LICENSE). `src/vv_xxh64.c` is derived from xxHash and
remains under BSD-2-Clause; its attribution and terms are preserved in
[NOTICE](NOTICE). Files with a different SPDX identifier remain under the
license stated in that file. See [COPYING.page](COPYING.page) for the
additional GPL-2.0-only option for specified contributions.
