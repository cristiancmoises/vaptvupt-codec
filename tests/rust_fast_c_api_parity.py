# SPDX-License-Identifier: Apache-2.0
"""Run existing allocation checks with C references and the Rust FAST API."""

import os
import re
import shlex
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CORE = [
    "vv_encoder.c",
    "vv_decoder.c",
    "vv_simd.c",
    "vv_xxh64.c",
    "vv_huffman.c",
    "vv_ans.c",
    "vv_bcj.c",
    "vaptvupt_api.c",
]


def main():
    cc = shlex.split(os.environ.get("CC", "cc"))
    archive = Path(os.environ["RUST_C_API_ARCHIVE"]).resolve()
    nm = subprocess.run(
        ["nm", "-g", "--defined-only", archive],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    exports = sorted(
        {
            f[2]
            for f in (line.split() for line in nm.splitlines())
            if len(f) == 3 and f[1] == "T" and re.match(r"vv[zah]?_", f[2])
        }
    )
    # Namespace every C symbol also exported by Rust. The unchanged test
    # calls the reference encoder/decoder in C and the candidate FAST API.
    namespace = [f"-D{name}=reference_{name}" for name in exports]
    reference = [
        f"-D{name}=reference_{name}"
        for name in ("vv_compress", "vv_decompress", "vv_compress_bound")
    ]
    flags = [
        "-std=c11",
        "-O2",
        "-Wall",
        "-Wextra",
        "-Werror",
        "-Wno-unused-parameter",
        "-D_POSIX_C_SOURCE=199309L",
        "-DVV_DISABLE_SIMD=1",
        "-I",
        str(ROOT / "include"),
    ]
    with tempfile.TemporaryDirectory(prefix="vv-rust-fast-api-") as directory:
        tmp = Path(directory)
        objects = []
        for name in CORE:
            obj = tmp / (name + ".o")
            subprocess.run(
                [*cc, *flags, *namespace, "-c", ROOT / "src" / name, "-o", obj],
                check=True,
            )
            objects.append(obj)
        test = tmp / "test.o"
        subprocess.run(
            [
                *cc,
                *flags,
                *reference,
                "-DVV_TEST_ALLOC_WRAP",
                "-c",
                ROOT / "tests/test_fast_workspace.c",
                "-o",
                test,
            ],
            check=True,
        )
        binary = tmp / "check"
        subprocess.run(
            [
                *cc,
                test,
                *objects,
                archive,
                "-ldl",
                "-lpthread",
                "-lm",
                "-Wl,--wrap=malloc,--wrap=calloc,--wrap=realloc,--wrap=free",
                "-o",
                binary,
            ],
            check=True,
        )
        subprocess.run([binary], check=True)


if __name__ == "__main__":
    main()
