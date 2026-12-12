#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Compile the host implementations and compare their one-shot XXH64 outputs."""
import os
import shlex
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def main():
    cc = shlex.split(os.environ.get("CC", "cc"))
    rustc = shlex.split(os.environ.get("RUSTC", "rustc"))
    source = ROOT / "rust/xxh64/src/lib.rs"
    with tempfile.TemporaryDirectory(prefix="vv-xxh64-") as directory:
        tmp = Path(directory)
        oracle = tmp / "c-oracle"
        subprocess.run([*cc, "-std=c11", "-O2", "-I", ROOT / "include",
                        ROOT / "tests/rust_xxh64_oracle.c", ROOT / "src/vv_xxh64.c",
                        "-o", oracle], check=True)
        vectors = tmp / "vectors"
        with vectors.open("xb") as output:
            subprocess.run([oracle], check=True, stdout=output)
        for level in (0, 3):
            flags = [*rustc, "--edition=2021", "-Dwarnings", "-C", f"opt-level={level}"]
            lib = tmp / f"libvaptvupt_xxh64_{level}.rlib"
            unit = tmp / f"unit-{level}"
            parity = tmp / f"parity-{level}"
            subprocess.run([*flags, "--test", source, "-o", unit], check=True)
            subprocess.run([unit], check=True)
            subprocess.run([*flags, "--crate-name", "vaptvupt_xxh64", "--crate-type=rlib",
                            source, "-o", lib], check=True)
            subprocess.run([*flags, ROOT / "tests/rust_xxh64_parity.rs",
                            "--extern", f"vaptvupt_xxh64={lib}", "-o", parity], check=True)
            with vectors.open("rb") as expected:
                subprocess.run([parity], check=True, stdin=expected)


if __name__ == "__main__":
    main()
