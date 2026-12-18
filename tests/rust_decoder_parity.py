#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Compare the Rust frame decoder with vv_decompress_flags on C CLI frames.

Seeded inputs are compressed by the C CLI across modes, windows, threads and
both BCJ filters. Valid frames must decode to the same bytes in both decoders;
truncated, extended and bit-flipped frames must be accepted or rejected alike,
with identical output when accepted. Frames with entropy blocks the Rust
stage does not decode yet are counted, not compared.

Environment: CC, RUSTC, VV_BIN (default ./vaptvupt), SIMD (0 or 1),
VV_PARITY_FLIPS (byte flips per frame, default 24).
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

ROOT = Path(__file__).resolve().parents[1]
CORE = ["vv_encoder.c", "vv_xxh64.c", "vv_huffman.c", "vv_ans.c", "vv_bcj.c", "vaptvupt_api.c"]


def build(tmp):
    cc = shlex.split(os.environ.get("CC", "cc"))
    rustc = shlex.split(os.environ.get("RUSTC", "rustc"))
    cflags = ["-std=c11", "-O2", "-I", str(ROOT / "include"), "-D_POSIX_C_SOURCE=199309L"]
    vector = []
    if os.environ.get("SIMD", "1") == "0":
        cflags.append("-DVV_DISABLE_SIMD=1")
    elif platform.machine() == "x86_64":
        vector = ["-mavx2"]
    objects = []
    for name in ("vv_decoder.c", "vv_simd.c"):
        obj = tmp / (name + ".o")
        subprocess.run([*cc, *cflags, *vector, "-c", ROOT / "src" / name, "-o", obj], check=True)
        objects.append(obj)
    oracle = tmp / "oracle"
    subprocess.run([*cc, *cflags, ROOT / "tests/rust_decoder_oracle.c",
                    *[ROOT / "src" / n for n in CORE], *objects, "-o", oracle], check=True)
    rflags = [*rustc, "--edition=2021", "-Dwarnings", "-O", "-L", str(tmp)]
    subprocess.run([*rflags, "--crate-name", "vaptvupt_xxh64", "--crate-type=rlib",
                    ROOT / "rust/xxh64/src/lib.rs", "-o", tmp / "libvaptvupt_xxh64.rlib"], check=True)
    subprocess.run([*rflags, "--crate-name", "vaptvupt_decoder", "--crate-type=rlib",
                    "--extern", f"vaptvupt_xxh64={tmp / 'libvaptvupt_xxh64.rlib'}",
                    ROOT / "rust/decoder/src/lib.rs", "-o", tmp / "libvaptvupt_decoder.rlib"], check=True)
    check = tmp / "check"
    subprocess.run([*rflags, "--extern", f"vaptvupt_xxh64={tmp / 'libvaptvupt_xxh64.rlib'}",
                    "--extern", f"vaptvupt_decoder={tmp / 'libvaptvupt_decoder.rlib'}",
                    ROOT / "tests/rust_decoder_check.rs", "-o", check], check=True)
    return oracle, check


def inputs(rng):
    words = b"lorem ipsum dolor sit amet codec frame block token match window literal".split()
    text = b" ".join(rng.choice(words) for _ in range(40000))
    source = b"".join((ROOT / "src" / n).read_bytes() for n in ("vv_decoder.c", "vv_bcj.c", "main.c"))
    noise = bytes(rng.getrandbits(8) for _ in range(70000))
    mixed = b"".join(noise[i:i + 997] + b"\0" * (i % 4000) + text[i:i + 3000]
                     for i in range(0, 60000, 5000))
    x86 = bytearray(noise[:65536])
    for i in range(0, len(x86) - 5, 13):
        x86[i] = 0xE8
        x86[i + 4] = 0x00 if i % 2 else 0xFF
    arm = bytearray()
    for i in range(16384):
        word = (0x94000000 | (i * 7 & 0x3FFFFFF)) if i % 3 == 0 else rng.getrandbits(32)
        arm += word.to_bytes(4, "little")
    return {
        "empty": b"", "byte": b"Q", "short": b"In Code We Trust\n", "text": text,
        "source": source, "noise": noise, "mixed": mixed, "zeros": b"\0" * (1 << 21) + b"tail",
        "pattern": b"abcab" * 300000, "x86": bytes(x86), "arm64": bytes(arm),
    }


def configurations(name, size):
    modes = ["fast", "balanced"] + (["extreme"] if size <= 300000 else [])
    configs = [["-m", m] for m in modes]
    if size > 4096:
        configs += [["-m", "fast", "-w", "20"], ["-m", "balanced", "-w", "24"], ["-m", "fast", "-w", "10"]]
    if size > 1 << 20:
        configs.append(["-m", "fast", "-T", "4"])
    if name == "x86":
        configs += [["-m", "fast", "--bcj"], ["-m", "balanced", "--bcj"]]
    if name == "arm64":
        configs += [["-m", "fast", "--bcj-arm64"], ["-m", "balanced", "--bcj-arm64"]]
    return configs


def run(binary, capacity, files, extra=()):
    lines = []
    for i in range(0, len(files), 400):
        out = subprocess.run([binary, str(capacity), *extra, *files[i:i + 400]],
                             check=True, capture_output=True, text=True).stdout.split("\n")
        lines += out[:-1]
    return lines


def main():
    rng = random.Random(20261218)
    flips = int(os.environ.get("VV_PARITY_FLIPS", "24"))
    vv = os.environ.get("VV_BIN", str(ROOT / "vaptvupt"))
    with tempfile.TemporaryDirectory(prefix="vv-rust-decoder-") as directory:
        tmp = Path(directory)
        oracle, check = build(tmp)
        groups = {}  # (capacity, skip) -> [(path, kind, expected length or None)]
        coverage = Counter()
        count = 0
        for name, data in inputs(rng).items():
            raw = tmp / f"{name}.bin"
            raw.write_bytes(data)
            for config in configurations(name, len(data)):
                count += 1
                frame_path = tmp / f"f{count}.vv"
                subprocess.run([vv, "-c", *config, "-o", frame_path, raw], check=True,
                               capture_output=True)
                frame = frame_path.read_bytes()
                label = f"{name} {' '.join(config)}"
                cap = len(data) + 64
                groups.setdefault((cap, False), []).append((frame_path, "valid " + label, len(data)))
                groups.setdefault((cap, True), []).append((frame_path, "skip-checksum " + label, len(data)))
                if data:
                    groups.setdefault((len(data) - 1, False), []).append(
                        (frame_path, "short-output " + label, None))
                variants = [frame[:n] for n in {0, 1, 15, 16, 17, 20, len(frame) // 2, len(frame) - 1}
                            if n < len(frame)]
                variants.append(frame + b"\0")
                variants.append(frame + frame)
                for _ in range(flips):
                    pos = rng.randrange(len(frame))
                    mutated = bytearray(frame)
                    mutated[pos] ^= 1 << rng.randrange(8)
                    variants.append(bytes(mutated))
                for j, variant in enumerate(variants):
                    path = tmp / f"f{count}.m{j}"
                    path.write_bytes(variant)
                    groups.setdefault((2 * len(data) + 4096, False), []).append(
                        (path, "mutated " + label, None))
        failures = []
        tally = Counter()
        for (capacity, skip), cases in groups.items():
            files = [str(p) for p, _, _ in cases]
            extra = ["--skip-checksum"] if skip else []
            c_lines = run(oracle, capacity, files, extra)
            r_lines = run(check, capacity, files, extra)
            for (path, kind, expected), c, r in zip(cases, c_lines, r_lines):
                category = kind.split()[0]
                if r.startswith("UNSUPPORTED"):
                    tally[f"{category}: unsupported tag {r.split()[1]}"] += 1
                    continue
                if kind.startswith(("valid", "skip-checksum")):
                    if not c.startswith("OK") or int(c.split()[1]) != expected:
                        failures.append(f"C oracle failed on {kind}: {c}")
                        continue
                    coverage[kind.split()[1]] += 1
                if c.split()[0] != r.split()[0] or (c.startswith("OK") and c != r):
                    failures.append(f"{kind} ({path.name}, capacity {capacity}): C {c!r}, Rust {r!r}")
                elif c != r:
                    tally[f"{category}: both rejected, C {c.split()[1]} Rust {r.split()[1]}"] += 1
                else:
                    tally[f"{category}: identical {c.split()[0]}"] += 1
        for key in sorted(tally):
            print(f"{tally[key]:7d}  {key}")
        print("decoded valid frames by input:", dict(sorted(coverage.items())))
        if failures:
            print(f"FAIL: {len(failures)} mismatches", file=sys.stderr)
            for line in failures[:40]:
                print("  " + line, file=sys.stderr)
            return 1
        print(f"PASS: Rust and C decoders agree on {sum(tally.values())} cases from {count} frames")
        return 0


if __name__ == "__main__":
    sys.exit(main())
