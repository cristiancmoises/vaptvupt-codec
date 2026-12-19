#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Compare the Rust encoder with vv_compress byte for byte in every mode.

Seeded inputs (the corpus of tests/rust_decoder_parity.py plus block, page
and hash-boundary sizes and executable headers) are compressed with every
window size and with the checksum, chain-depth, acceleration, rep-match and
BCJ options. Each case runs at vv_compress_bound capacity, at the exact
frame length, one byte short of it and at the 43/44-byte minimum; both
encoders must return the same frame (length and XXH64) or the same error.

Environment: CC, RUSTC, SIMD (0 or 1), VV_PARITY_SEED.
"""
import os
import platform
import random
import shlex
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path

from rust_decoder_parity import inputs

ROOT = Path(__file__).resolve().parents[1]
SOURCES = ["vv_encoder.c", "vv_decoder.c", "vv_simd.c", "vv_xxh64.c", "vv_huffman.c",
           "vv_ans.c", "vv_bcj.c", "vaptvupt_api.c"]
# Streaming (s=chunk size, n=1 reset and repeat, z/y new mode and format at
# the reset) and multi-frame (t=frame size) encoding, on STREAM_INPUTS.
STREAM_CONFIGS = [
    "s=1048576", "s=100000", "s=300001,c=0", "s=4096,w=12", "s=65536,w=10",
    "s=1048576,m=1", "s=100000,m=1", "s=300001,m=1,v=1", "s=77777,m=1,w=20,k=1",
    "s=262144,m=2", "s=100000,m=2,v=1", "s=500000,m=1,d=8,a=4,r=1",
    "s=1048576,n=1", "s=300001,m=1,n=1", "s=100000,m=1,n=1,z=0",
    "s=100000,n=1,z=1,y=1", "s=300001,m=1,v=1,n=1,y=0", "s=131072,m=2,n=1,z=1",
    "s=4096,f=x",
    "t=1048576", "t=1", "t=1500000,m=1", "t=0,m=1,f=auto", "t=2000000,m=2,c=0",
]
# Streams reject BCJ filters; these configurations must fail on both sides.
EXPECTED_ERRORS = {"s=4096,f=x"}
STREAM_INPUTS = ["empty", "byte", "short", "text", "source", "x86", "uniform32", "long",
                 "big-text", "text1048577", "far-repeat"]
CONFIGS = [
    "m=0", "c=0", "w=10", "w=12", "w=16", "w=17", "w=20", "w=24",
    "d=1", "d=8", "d=300", "a=1", "a=7", "a=64", "a=100", "r=1",
    "f=x", "f=a", "f=auto", "w=20,d=16,a=1,r=1,c=0", "w=24,f=auto,a=3",
    # Balanced: adaptive window and format, explicit windows, format v2,
    # the v2.46.5 compat flag and the parser options.
    "m=1", "m=1,c=0", "m=1,w=10", "m=1,w=17", "m=1,w=24", "m=1,v=1", "m=1,k=1",
    "m=1,v=1,k=1,w=20", "m=1,d=4,a=8", "m=1,r=1", "m=1,f=auto", "m=1,d=64,v=1",
    # Extreme: the optimal parser, its window scaling and the lazy parser
    # of format v2.
    "m=2", "m=2,c=0", "m=2,w=10", "m=2,w=17", "m=2,v=1", "m=2,k=1", "m=2,d=16",
    "m=2,r=1", "m=2,f=auto",
]


def build(tmp):
    cc = shlex.split(os.environ.get("CC", "cc"))
    rustc = shlex.split(os.environ.get("RUSTC", "rustc"))
    cflags = ["-std=c11", "-O2", "-I", str(ROOT / "include"), "-D_POSIX_C_SOURCE=199309L"]
    if os.environ.get("SIMD", "1") == "0":
        cflags.append("-DVV_DISABLE_SIMD=1")
    elif platform.machine() == "x86_64":
        cflags.append("-mavx2")
    oracle = tmp / "oracle"
    subprocess.run([*cc, *cflags, ROOT / "tests/rust_encoder_oracle.c",
                    *[ROOT / "src" / n for n in SOURCES], "-o", oracle], check=True)
    rflags = [*rustc, "--edition=2021", "-Dwarnings", "-O", "-L", str(tmp)]
    libs = {}
    for name, deps in (("xxh64", []), ("decoder", ["xxh64"]), ("encoder", ["decoder", "xxh64"])):
        out = tmp / f"libvaptvupt_{name}.rlib"
        externs = [a for d in deps for a in ("--extern", f"vaptvupt_{d}={libs[d]}")]
        subprocess.run([*rflags, "--crate-name", f"vaptvupt_{name}", "--crate-type=rlib",
                        *externs, ROOT / f"rust/{name}/src/lib.rs", "-o", out], check=True)
        libs[name] = out
    check = tmp / "check"
    externs = [a for d in ("xxh64", "encoder") for a in ("--extern", f"vaptvupt_{d}={libs[d]}")]
    subprocess.run([*rflags, *externs, ROOT / "tests/rust_encoder_check.rs", "-o", check],
                   check=True)
    return oracle, check


def corpus(rng):
    data = inputs(rng)
    text = data["text"]
    for n in (1, 2, 3, 4, 5, 6, 7, 8, 15, 16, 17, 4095, 4096, 4097,
              65535, 65536, 65537, (1 << 20) - 1, 1 << 20, (1 << 20) + 1):
        data[f"text{n}"] = (text * (n // len(text) + 1))[:n]
    data["long"] = (data["source"] + data["noise"]) * 12  # several 1 MiB blocks
    data["late-match"] = data["noise"][:65000] * 3  # matches only after 64 KiB
    data["far-repeat"] = data["mixed"][:70000] * 2  # the window trial picks 1 MiB
    data["big-text"] = (text * 80)[:3_300_000]  # balanced widens the window to 256 KiB
    # Weak SEQ blocks whose literal-only fallback would exceed 65535 literals.
    data["uniform32"] = bytes(rng.randrange(32) for _ in range(1 << 20))
    elf = bytearray(64)
    elf[:4] = b"\x7fELF"
    elf[5] = 1
    data["elf-x86"] = bytes(elf[:18]) + b"\x3e\x00" + bytes(elf[20:]) + data["x86"]
    data["elf-arm64-be"] = (b"\x7fELF\x02\x02" + bytes(12) + b"\x00\xb7" + bytes(44)
                            + data["arm64"])
    pe = bytearray(0x48)
    pe[:2] = b"MZ"
    pe[0x3C] = 0x40
    pe[0x40:0x46] = b"PE\0\0\x64\xaa"
    data["pe-arm64"] = bytes(pe) + data["arm64"]
    data["macho-x86"] = (0xFEEDFACF).to_bytes(4, "little") + (0x01000007).to_bytes(4, "little") \
        + data["x86"]
    return data


def run(binary, cases):
    text = "".join(f"{spec} {cap} {path}\n" for spec, cap, path in cases)
    out = subprocess.run([binary], input=text, check=True, capture_output=True, text=True)
    return out.stdout.splitlines()


def main():
    rng = random.Random(int(os.environ.get("VV_PARITY_SEED", "20261219")))
    with tempfile.TemporaryDirectory(prefix="vv-rust-encoder-") as directory:
        tmp = Path(directory)
        oracle, check = build(tmp)
        base = []
        for name, data in corpus(rng).items():
            path = tmp / f"{name}.bin"
            path.write_bytes(data)
            bound = len(data) + len(data) // 255 + 256 + 28
            # Extreme is slow; large inputs get only its default options.
            base += [(spec, bound, path) for spec in CONFIGS
                     if not (spec.startswith("m=2,") and len(data) > 1_500_000)]
        for name in STREAM_INPUTS:
            path = tmp / f"{name}.bin"
            size = path.stat().st_size
            base += [(spec, 6 * size + 4096, path) for spec in STREAM_CONFIGS]
        # Single-byte chunks on small inputs only.
        base += [("s=1", 6 * 17 + 4096, tmp / "short.bin"), ("s=1,m=1", 6 * 17 + 4096,
                 tmp / "short.bin")]
        first = run(oracle, base)
        cases = list(base)
        for (spec, _, path), line in zip(base, first):
            if spec in EXPECTED_ERRORS:
                continue
            if not line.startswith("OK"):
                print(f"C oracle failed at bound capacity: {spec} {path.name}: {line}",
                      file=sys.stderr)
                return 1
            n = int(line.split()[1])
            cases += [(spec, n, path), (spec, n - 1, path)]
        for spec in CONFIGS[:2]:
            cases += [(spec, cap, tmp / "short.bin") for cap in (43, 44)]
        c_lines = run(oracle, cases)
        r_lines = run(check, cases)
        tally = Counter()
        failures = []
        for (spec, cap, path), c, r in zip(cases, c_lines, r_lines):
            if c != r:
                failures.append(f"{spec} capacity {cap} {path.name}: C {c!r}, Rust {r!r}")
            tally[c.split()[0] if c.startswith("OK") else c] += 1
        for key in sorted(tally):
            print(f"{tally[key]:7d}  identical {key}")
        if failures:
            print(f"FAIL: {len(failures)} mismatches", file=sys.stderr)
            for line in failures[:40]:
                print("  " + line, file=sys.stderr)
            return 1
        print(f"PASS: Rust and C encoders agree on {len(cases)} cases")
        return 0


if __name__ == "__main__":
    sys.exit(main())
