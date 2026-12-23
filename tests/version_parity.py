# SPDX-License-Identifier: Apache-2.0
"""Compare two trusted CLI builds and decode each frame with both versions."""

import argparse
import hashlib
import subprocess
import tempfile
from pathlib import Path


def check_build(binary: Path, expected: str) -> None:
    help_text = subprocess.run(
        [binary, "-h"], capture_output=True, check=True, timeout=10
    )
    prefix = f"VaptVupt {expected} ".encode()
    if not (help_text.stdout + help_text.stderr).startswith(prefix):
        raise ValueError(f"expected VaptVupt {expected} at {binary}")


def transform(binary: Path, source: Path, target: Path, *options: str) -> bytes:
    if target.exists():
        raise FileExistsError(target)
    subprocess.run(
        [binary, *options, "-o", target, source],
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        timeout=20,
    )
    return target.read_bytes()


def compare(old: Path, new: Path, rust_tokens=None) -> None:
    check_build(old, "2.65.13")
    check_build(new, "3.0.0")
    sizes = (0, 1, 4, 5, 255, 1024, 4095, 4096, 4097, 16384, 65535, 65536, 65537)
    inputs = {
        "random": hashlib.shake_256(b"vv-pages").digest(max(sizes)),
        "periodic": bytes(range(251)) * 262,
        "records": b"".join(
            b"page:resident;offset=" + index.to_bytes(4, "little") + b"\n"
            for index in range(2600)
        ),
    }
    profiles = (
        ("-m", "fast"),
        ("-m", "fast", "-w", "10", "-A", "1", "--no-rep", "--fast"),
        ("-m", "fast", "-w", "24", "-D", "7", "--format-v2"),
        ("-m", "balanced", "--format-v2"),
        ("-m", "extreme"),
    )
    # Unique four-byte windows keep the v1 matcher on its skip path.
    # The last stride can reach the RAW cutoff just past the input end.
    counter = b"".join(
        bytes((255, i % 64, i // 64 % 64, i // 4096)) for i in range(32769)
    )
    boundary = ("-m", "balanced", "-w", "16", "--no-rep")
    series = [
        ("raw-cutoff", counter, range(131068, 131074), (boundary,)),
        *((name, data, sizes, profiles) for name, data in inputs.items()),
    ]
    if rust_tokens is not None:
        # Both encoders must actually select one plain-token block here.
        # The original input is the byte oracle independently of either decoder.
        page_profile = ("-m", "fast", "-w", "16")
        for name, period in (("overlap", b"abc"), ("literal", bytes(range(251))),
                             ("long-distance", hashlib.shake_256(b"page-prefix").digest(1021))):
            page = (period * (65536 // len(period) + 1))[:65536]
            series.append(("rust-" + name, page, (4096, 16384, 65536),
                           (page_profile, (*page_profile, "--fast"))))
    cases = 0
    rust_cases = 0
    for label, data, lengths, modes in series:
        for size in lengths:
            original = data[:size]
            if len(original) != size:
                raise ValueError(f"short fixture {label} at {size}")
            for options in modes:
                with tempfile.TemporaryDirectory(prefix="vv-parity-") as directory:
                    root = Path(directory)
                    source = root / "input"
                    source.write_bytes(original)
                    frames = []
                    for writer, binary in enumerate((old, new)):
                        frame = root / f"{writer}.vv"
                        frames.append(transform(binary, source, frame, "-c", *options))
                        if label.startswith("rust-"):
                            subprocess.run([rust_tokens, frame, source], check=True, timeout=20)
                            rust_cases += 1
                        for reader, decoder in enumerate((old, new)):
                            target = root / f"decoded-{writer}-{reader}"
                            if transform(decoder, frame, target, "-d") != original:
                                raise RuntimeError(
                                    (label, size, options, writer, reader)
                                )
                    if not frames[0] or frames[0] != frames[1]:
                        raise RuntimeError(("frame mismatch", label, size, options))
                    cases += 1
    print(f"PASS: {cases} identical frame pairs, {cases * 4} decoder checks")
    if rust_tokens is not None:
        if rust_cases != 36:
            raise RuntimeError(f"expected 36 Rust decodes, ran {rust_cases}")
        print(f"PASS: {rust_cases} Rust token decodes from both C encoders")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("old", type=Path, help="trusted 2.65.13 CLI")
    parser.add_argument("new", type=Path, help="3.0.0 C reference CLI under test")
    parser.add_argument("--rust-tokens", type=Path, help="optional trusted Rust token test executable")
    arguments = parser.parse_args()
    compare(arguments.old.resolve(strict=True), arguments.new.resolve(strict=True),
            arguments.rust_tokens.resolve(strict=True) if arguments.rust_tokens else None)
