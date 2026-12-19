#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Compare the Rust frame decoder with vv_decompress_flags on C CLI frames.

Seeded inputs are compressed by the C CLI across modes, windows, threads and
both BCJ filters. Valid frames must decode to the same bytes in both decoders;
truncated, extended and bit-flipped frames must be accepted or rejected alike,
with identical output when accepted. The report lists the ENTROPY tags and
SEQ literal formats present in the valid frames.
tests/rust_decoder_relit.c re-codes SEQ literals in each of the five formats
with the C coders, so every format is decoded even when the encoder's size
race never selects it, and tests/rust_decoder_legacy.c converts FAST frames'
COMPRESSED blocks into the legacy 'H', 'A', 'I' and 'C' tags.
Every case without --skip-checksum is also fed to the streaming decoders in
the chunk patterns of STREAM_SPECS; their status, call-by-call progress and
behaviour after the last call must match.

Environment: CC, RUSTC, VV_BIN (default ./vaptvupt), SIMD (0 or 1),
VV_PARITY_FLIPS (byte flips per frame, default 24), VV_PARITY_SEED, VV_PARITY_KEEP (directory
that receives the files of mismatching cases).
"""
import os
import platform
import random
import shlex
import shutil
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CORE = ["vv_encoder.c", "vv_xxh64.c", "vv_huffman.c", "vv_ans.c", "vv_bcj.c", "vaptvupt_api.c"]
# Chunk-size cycles for the streaming decoders: single bytes, sizes that
# straddle headers and blocks, 64 KiB, and the whole frame at once.
STREAM_SPECS = ["1", "5,1,4093", "65536", "1073741824"]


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
    relit, legacy = tmp / "relit", tmp / "legacy"
    for tool, source in ((relit, "relit"), (legacy, "legacy")):
        subprocess.run([*cc, *cflags, ROOT / f"tests/rust_decoder_{source}.c",
                        *[ROOT / "src" / n for n in CORE], *objects, "-o", tool], check=True)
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
    return oracle, check, relit, legacy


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
    # Few distinct, skewed literals favour tANS over Huffman literal coding.
    skewed = bytes(rng.choice(b"aaaaaaaaaaaaaaaaaaab") for _ in range(120000))
    return {
        "skewed": skewed,
        "geometric": bytes(rng.choices(range(64), weights=[0.9 ** i for i in range(64)], k=150000)),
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
    if name in ("text", "source"):
        configs.append(["-m", "balanced", "--format-v2"])
    if name == "x86":
        configs += [["-m", "fast", "--bcj"], ["-m", "balanced", "--bcj"]]
    if name == "arm64":
        configs += [["-m", "fast", "--bcj-arm64"], ["-m", "balanced", "--bcj-arm64"]]
    return configs


def entropy_formats(frame):
    """Yield (tag, lit_fmt) for each ENTROPY block of every frame in `frame`."""
    pos = 0
    while pos + 16 <= len(frame):
        flags, pos = frame[pos + 5], pos + 16
        while pos + 4 <= len(frame):
            packed = int.from_bytes(frame[pos:pos + 4], "little")
            kind, size, pos = packed & 3, (packed >> 3) & 0x1FFFFF, pos + 4
            if kind == 0:
                pos += size
            elif kind == 2:
                pos += 1
            else:
                csz = int.from_bytes(frame[pos:pos + 3], "little")
                body = frame[pos + 3:pos + 3 + csz]
                if kind == 3 and body:
                    tag = chr(body[0])
                    yield tag, body[5] if tag in "ST" and len(body) > 5 else None
                pos += 3 + csz
            if packed & 4:
                break
        pos += 12 if flags & 1 else 0


def run(binary, capacity, files, extra=()):
    lines = []
    for i in range(0, len(files), 400):
        out = subprocess.run([binary, str(capacity), *extra, *files[i:i + 400]],
                             check=True, capture_output=True, text=True).stdout.split("\n")
        lines += out[:-1]
    return lines


def main():
    rng = random.Random(int(os.environ.get("VV_PARITY_SEED", "20261218")))
    flips = int(os.environ.get("VV_PARITY_FLIPS", "24"))
    vv = os.environ.get("VV_BIN", str(ROOT / "vaptvupt"))
    with tempfile.TemporaryDirectory(prefix="vv-rust-decoder-") as directory:
        tmp = Path(directory)
        oracle, check, relit, legacy = build(tmp)
        groups = {}  # (capacity, skip) -> [(path, kind, expected length or None)]
        coverage = Counter()
        formats = Counter()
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
                formats.update(entropy_formats(frame))
                rewritten = []
                if any(True for _ in entropy_formats(frame)):
                    # Re-code SEQ literals in every format; content is unchanged.
                    for fmt in range(5):
                        path = tmp / f"f{count}.lit{fmt}"
                        done = subprocess.run([relit, str(fmt), frame_path, path], check=True,
                                              capture_output=True, text=True).stdout
                        if int(done) > 0:
                            rewritten.append((path, f"lit{fmt}"))
                            formats.update(entropy_formats(path.read_bytes()))
                if config[1] == "fast":
                    # Convert COMPRESSED blocks to the legacy ENTROPY tags.
                    for tag in "HAIC":
                        path = tmp / f"f{count}.tag{tag}"
                        done = subprocess.run([legacy, tag, frame_path, path], check=True,
                                              capture_output=True, text=True).stdout
                        if int(done) > 0:
                            rewritten.append((path, f"tag{tag}"))
                            formats.update(entropy_formats(path.read_bytes()))
                label = f"{name} {' '.join(config)}"
                cap = len(data) + 64
                groups.setdefault((cap, False), []).append((frame_path, "valid " + label, len(data)))
                groups.setdefault((cap, True), []).append((frame_path, "skip-checksum " + label, len(data)))
                for path, how in rewritten:
                    groups.setdefault((cap, False), []).append((path, f"valid {label} {how}", len(data)))
                    body = bytearray(path.read_bytes())
                    for k in range(max(1, flips // 3)):
                        mutated = bytearray(body)
                        pos = rng.randrange(len(mutated))
                        mutated[pos] ^= 1 << rng.randrange(8)
                        mpath = path.with_suffix(path.suffix + f".m{k}")
                        mpath.write_bytes(bytes(mutated))
                        groups.setdefault((2 * len(data) + 4096, False), []).append(
                            (mpath, f"mutated {label} {how}", None))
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
        failed_paths = []
        tally = Counter()
        runs = []
        for (capacity, skip), cases in groups.items():
            runs.append((capacity, cases, ["--skip-checksum"] if skip else [], ""))
            if not skip:
                runs += [(capacity, cases, ["--stream", spec], f"stream {spec} ")
                         for spec in STREAM_SPECS]
        for capacity, cases, extra, prefix in runs:
            files = [str(p) for p, _, _ in cases]
            c_lines = run(oracle, capacity, files, extra)
            r_lines = run(check, capacity, files, extra)
            for (path, kind, expected), c, r in zip(cases, c_lines, r_lines):
                category = prefix + kind.split()[0]
                kind = prefix + kind
                if category.endswith(("valid", "skip-checksum")):
                    if not c.startswith("OK") or int(c.split()[1]) != expected:
                        failures.append(f"C oracle failed on {kind}: {c}")
                        continue
                    if not prefix:
                        coverage[kind.split()[1]] += 1
                # Rejections may differ only in the error code (AVX2 C quirk).
                if c.split()[0] != r.split()[0] or (not c.startswith("ERR") and c != r):
                    failures.append(f"{kind} ({path.name}, capacity {capacity}): C {c!r}, Rust {r!r}")
                    failed_paths.append(path)
                elif c != r:
                    tally[f"{category}: both rejected, C {c.split()[1]} Rust {r.split()[1]}"] += 1
                else:
                    tally[f"{category}: identical {c.split()[0]}"] += 1
        for key in sorted(tally):
            print(f"{tally[key]:7d}  {key}")
        print("decoded valid frames by input:", dict(sorted(coverage.items())))
        print("ENTROPY blocks by (tag, lit_fmt):",
              dict(sorted(formats.items(), key=lambda kv: (kv[0][0], kv[0][1] or 0))))
        keep = os.environ.get("VV_PARITY_KEEP")
        if failures and keep:
            Path(keep).mkdir(parents=True, exist_ok=True)
            for path in failed_paths:
                shutil.copy(path, Path(keep) / path.name)
        if failures:
            print(f"FAIL: {len(failures)} mismatches", file=sys.stderr)
            for line in failures[:40]:
                print("  " + line, file=sys.stderr)
            return 1
        print(f"PASS: Rust and C decoders agree on {sum(tally.values())} cases from {count} frames")
        return 0


if __name__ == "__main__":
    sys.exit(main())
