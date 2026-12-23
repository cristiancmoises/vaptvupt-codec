#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Compare the Rust entropy coders with the C coders byte for byte.

Literal coders (vva_encode, vva_encode4, vvh_encode, vvh_encode4) run on
seeded byte strings with skewed, uniform, single-symbol and Fibonacci
(depth-limited Huffman) distributions at sizes around their thresholds.
The sequence coders ('S' and 'T', both offset widths, with and without the
4-stream Huffman compat flag) run on token streams taken from C FAST frames
and on hand-built edge cases: oversize literal runs, extensions that end
the stream, truncated offsets and zero offsets. Every case runs at a
generous capacity, at the exact output length and one byte short; both
sides must return the same bytes or both fail.

Environment: CC, RUSTC, SIMD (0 or 1), VV_PARITY_SEED, and RUST_C_API_ARCHIVE
to also run the C oracle linked against the Rust C ABI.
"""
import os
import random
import shlex
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path

from rust_encoder_parity import build as build_encoders
from rust_encoder_parity import corpus, run

ROOT = Path(__file__).resolve().parents[1]
SOURCES = ["vv_xxh64.c", "vv_huffman.c", "vv_ans.c", "vv_decoder.c", "vv_simd.c", "vv_bcj.c"]


def build(tmp):
    oracle, _ = build_encoders(tmp)
    cc = shlex.split(os.environ.get("CC", "cc"))
    rustc = shlex.split(os.environ.get("RUSTC", "rustc"))
    cflags = ["-std=c11", "-O2", "-I", str(ROOT / "include"), "-D_POSIX_C_SOURCE=199309L"]
    if os.environ.get("SIMD", "1") == "0":
        cflags.append("-DVV_DISABLE_SIMD=1")
    entropy = tmp / "entropy_oracle"
    subprocess.run([*cc, *cflags, ROOT / "tests/rust_entropy_oracle.c",
                    *[ROOT / "src" / n for n in SOURCES], "-o", entropy], check=True)
    check = tmp / "entropy_check"
    externs = [a for d in ("xxh64", "encoder")
               for a in ("--extern", f"vaptvupt_{d}={tmp / f'libvaptvupt_{d}.rlib'}")]
    subprocess.run([*rustc, "--edition=2021", "-Dwarnings", "-O", "-L", str(tmp), *externs,
                    ROOT / "tests/rust_entropy_check.rs", "-o", check], check=True)
    # With RUST_C_API_ARCHIVE, the same C oracle also runs on the Rust C ABI.
    archive = os.environ.get("RUST_C_API_ARCHIVE")
    abi = None
    if archive:
        abi = tmp / "entropy_rust_abi"
        subprocess.run([*cc, *cflags, ROOT / "tests/rust_entropy_oracle.c", archive,
                        "-ldl", "-lpthread", "-lm", "-o", abi], check=True)
    return oracle, entropy, check, abi


def literal_inputs(rng, data):
    fib = [1, 1]
    while len(fib) < 24:
        fib.append(fib[-1] + fib[-2])
    fibonacci = bytearray()
    for sym, count in enumerate(fib):
        fibonacci += bytes([sym]) * count
    rng.shuffle(fibonacci)
    out = {"fibonacci": bytes(fibonacci), "fib-small": bytes(fibonacci[:5000])}
    for n in (1, 2, 3, 30, 100, 1000, 1023, 1024, 1025, 4095, 4096, 4097, 20000):
        out[f"text{n}"] = data["text"][:n]
        out[f"noise{n}"] = data["noise"][:n]
        out[f"skewed{n}"] = data["skewed"][:n]
    out["single"] = b"z" * 5000
    out["two"] = bytes(rng.choice(b"ab") for _ in range(3000))
    out["geometric"] = data["geometric"][:150000]
    out["source"] = data["source"][:300000]
    out["uniform64"] = bytes(rng.randrange(64) for _ in range(50000))
    out["uniform200"] = bytes(rng.randrange(200) for _ in range(50000))
    return out


def blocks(frame):
    """Yield (window_log, tokens) for each COMPRESSED block of a frame."""
    wl, pos = frame[7], 16
    while pos + 4 <= len(frame):
        packed = int.from_bytes(frame[pos:pos + 4], "little")
        kind, size, pos = packed & 3, (packed >> 3) & 0x1FFFFF, pos + 4
        if kind == 0:
            pos += size
        elif kind == 2:
            pos += 1
        else:
            csz = int.from_bytes(frame[pos:pos + 3], "little")
            if kind == 1:
                yield wl, frame[pos + 3:pos + 3 + csz]
            pos += 3 + csz
        if packed & 4:
            break


def ext_bytes(n):
    """Byte-sum extension for a length field of 15 plus n."""
    return b"\xff" * (n // 255) + bytes([n % 255])


def crafted_tokens():
    big = 70000  # above the 65535 literal-length limit
    return {
        "long-tail": b"\xf0" + ext_bytes(big - 15) + b"q" * big,
        "long-then-match": b"\xf0" + ext_bytes(big - 15) + b"q" * big + bytes([0x00, 1, 0]),
        "ext-at-end": bytes([0x1F, 97, 1, 0, 0xFF]),
        "short-offset": bytes([0x10, 9, 1]),
        "zero-offset": bytes([0x10, 9, 0, 0, 0x2F, 1, 2, 1, 0, 40, 0x00]),
        "reps": bytes([0x10, 1, 3, 0, 0x10, 2, 5, 0, 0x10, 3, 3, 0, 0x10, 4, 5, 0, 0x10, 5, 9, 0]),
    }


def main():
    rng = random.Random(int(os.environ.get("VV_PARITY_SEED", "20261219")))
    with tempfile.TemporaryDirectory(prefix="vv-rust-entropy-") as directory:
        tmp = Path(directory)
        encoder, oracle, check, abi = build(tmp)
        data = corpus(rng)
        base = []
        for name, blob in literal_inputs(rng, data).items():
            path = tmp / f"lit-{name}.bin"
            path.write_bytes(blob)
            cap = 12288 + (len(blob) * 15 + 7) // 8 + 16
            base += [(kind, cap, path) for kind in ("A", "I", "C", "H", "H4")]

        # Token streams from C FAST frames, 2- and 3-byte offsets.
        jobs = []
        for name in ("text", "source", "mixed", "skewed", "long", "zeros", "pattern", "short",
                     "text4097", "text65537", "text1048577", "late-match", "arm64"):
            src = tmp / f"in-{name}.bin"
            src.write_bytes(data[name])
            for k, spec in enumerate(("w=16", "w=20", "w=16,d=32", "w=24,r=1,a=64")):
                jobs.append((spec, len(data[name]) * 2 + 4096, src, tmp / f"{name}-{k}.vv"))
        lines = subprocess.run([encoder], input="".join(f"{a} {b} {c} {d}\n" for a, b, c, d in jobs),
                               check=True, capture_output=True, text=True).stdout.splitlines()
        token_files = []
        for (_, _, _, frame), line in zip(jobs, lines):
            assert line.startswith("OK"), line
            for k, (wl, tokens) in enumerate(blocks(frame.read_bytes())):
                path = frame.with_suffix(f".tok{k}")
                path.write_bytes(tokens)
                token_files.append((3 if wl > 16 else 2, path))
        for name, tokens in crafted_tokens().items():
            path = tmp / f"crafted-{name}.tok"
            path.write_bytes(tokens)
            token_files += [(2, path), (3, path)]
        for off, path in token_files:
            cap = 2 * (12288 + (path.stat().st_size * 15 + 7) // 8 + 16)
            for tag in "ST":
                base += [(f"{tag}:{off}:{compat}", cap, path) for compat in (0, 1)]

        first = run(oracle, base)
        cases = list(base)
        for (kind, _, path), line in zip(base, first):
            if line.startswith("OK"):
                n = int(line.split()[1])
                cases += [(kind, n, path), (kind, max(n - 1, 0), path)]
        cases += [(k, cap, tmp / "lit-text4096.bin") for k in ("H4", "A", "C")
                  for cap in (0, 2, 199, 200, 600, 700)]
        c_lines = run(oracle, cases)
        r_lines = run(check, cases)
        a_lines = run(abi, cases) if abi else r_lines
        tally = Counter()
        failures = []
        for (kind, cap, path), c, r, a in zip(cases, c_lines, r_lines, a_lines):
            if c != r:
                failures.append(f"{kind} capacity {cap} {path.name}: C {c!r}, Rust {r!r}")
            if c != a:
                failures.append(f"{kind} capacity {cap} {path.name}: C {c!r}, C ABI {a!r}")
            tally[f"{kind.split(':')[0]} {c.split()[0]}"] += 1
        for key in sorted(tally):
            print(f"{tally[key]:7d}  identical {key}")
        if failures:
            print(f"FAIL: {len(failures)} mismatches", file=sys.stderr)
            for line in failures[:40]:
                print("  " + line, file=sys.stderr)
            return 1
        via = " and through the Rust C ABI" if abi else ""
        print(f"PASS: Rust and C entropy coders agree on {len(cases)} cases{via}")
        return 0


if __name__ == "__main__":
    sys.exit(main())
