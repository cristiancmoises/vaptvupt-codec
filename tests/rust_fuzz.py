# SPDX-License-Identifier: Apache-2.0
"""Coverage-guided differential fuzzing of the Rust C ABI against C.

Builds the Rust C adapter with SanitizerCoverage, debug assertions and
overflow checks, compiles the C codec with ASan/UBSan and every Rust-exported
symbol renamed to c_<name>, links tests/fuzz/fuzz_rust_differential.c, seeds
a corpus with C-encoded frames, and runs libFuzzer.

Usage: rust_fuzz.py BUILD_DIR SECONDS [libFuzzer args...]
Needs clang/libFuzzer whose LLVM is compatible with rustc's, and rustc.
"""

import os
import re
import shlex
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CORE = [
    "vv_encoder",
    "vv_decoder",
    "vv_simd",
    "vv_xxh64",
    "vv_huffman",
    "vv_ans",
    "vv_bcj",
    "vaptvupt_api",
]
SANCOV = [
    "-C",
    "passes=sancov-module",
    "-C",
    "llvm-args=-sanitizer-coverage-level=4",
    "-C",
    "llvm-args=-sanitizer-coverage-inline-8bit-counters",
    "-C",
    "llvm-args=-sanitizer-coverage-pc-table",
    "-C",
    "llvm-args=-sanitizer-coverage-trace-compares",
    "-C",
    "debug-assertions",
    "-C",
    "overflow-checks",
]


def run(cmd, **kw):
    subprocess.run(cmd, check=True, cwd=ROOT, **kw)


def main():
    build = Path(sys.argv[1]).resolve()
    seconds = int(sys.argv[2])
    extra = sys.argv[3:]
    build.mkdir(parents=True, exist_ok=True)
    cc = shlex.split(os.environ.get("CC", "clang"))
    rustc = shlex.join(["rustc", *SANCOV])
    make = os.environ.get("MAKE", "make")
    run(
        [
            make,
            f"RUSTC={rustc}",
            f"RUST_BUILD={build}/rust",
            f"{build}/rust/libvaptvupt_c_api.a",
        ],
        stdout=subprocess.DEVNULL,
    )
    archive = build / "rust/libvaptvupt_c_api.a"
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
    rename = [f"-D{name}=c_{name}" for name in exports]
    flags = [
        "-O1",
        "-g",
        "-std=c11",
        "-Iinclude",
        "-D_POSIX_C_SOURCE=199309L",
        "-DVV_DISABLE_SIMD=1",
        "-fsanitize=address,undefined",
        "-fno-sanitize-recover=all",
    ]
    objects = []
    for name in CORE:
        obj = build / f"c_{name}.o"
        run(
            [
                *cc,
                *flags,
                "-fsanitize=fuzzer-no-link",
                *rename,
                "-c",
                f"src/{name}.c",
                "-o",
                str(obj),
            ]
        )
        objects.append(str(obj))
    binary = build / "fuzz_rust_differential"
    run(
        [
            *cc,
            *flags,
            "-fsanitize=fuzzer",
            "tests/fuzz/fuzz_rust_differential.c",
            *objects,
            str(archive),
            "-ldl",
            "-lpthread",
            "-lm",
            "-o",
            str(binary),
        ]
    )

    # Seed with C-encoded frames (decode path) and their inputs (encode path).
    corpus = build / "corpus"
    corpus.mkdir(exist_ok=True)
    cli = build / "vaptvupt-c"
    # The seed CLI only needs to be correct; build it with the default C compiler.
    run(
        [make, "SIMD=0", f"CC={os.environ.get('SEED_CC', 'gcc')}", "vaptvupt-c"],
        stdout=subprocess.DEVNULL,
    )
    (ROOT / "vaptvupt-c").replace(cli)
    samples = {
        "text": (ROOT / "README.md").read_bytes()[:3000],
        "code": (ROOT / "src/vv_bcj.c").read_bytes()[:3500],
        "runs": bytes(range(64)) * 40,
        "zero": bytes(2000),
    }
    for name, data in samples.items():
        src = build / f"{name}.in"
        src.write_bytes(data)
        for knobs, args in (
            (0, ["-m", "fast"]),
            (1, ["-m", "balanced"]),
            (2, ["-m", "extreme", "--format-v2"]),
        ):
            frame = build / f"{name}.{knobs}.vv"
            run(
                [str(cli), "-c", *args, "-o", str(frame), str(src)],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            (corpus / f"dec-{name}-{knobs}").write_bytes(b"\x00" + frame.read_bytes())
            (corpus / f"enc-{name}-{knobs}").write_bytes(bytes([1, knobs | 4]) + data)

    log = build / "fuzz.log"
    with log.open("wb") as out:
        result = subprocess.run(
            [
                str(binary),
                f"-max_total_time={seconds}",
                "-max_len=8192",
                "-print_final_stats=1",
                *extra,
                str(corpus),
            ],
            stdout=out,
            stderr=subprocess.STDOUT,
            cwd=build,
            check=False,
        )
    text = log.read_text(errors="replace")
    stats = [line for line in text.splitlines() if line.startswith(("stat::", "Done"))]
    print("\n".join(stats))
    print(f"libFuzzer exit {result.returncode}; log {log}")
    return result.returncode


if __name__ == "__main__":
    sys.exit(main())
