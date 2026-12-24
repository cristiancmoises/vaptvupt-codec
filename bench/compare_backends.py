#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Measure the Rust and C codec backends through the same C programs.

  compare_backends.py run --out results.json FILE... [--cpu N] [--pages N]
  compare_backends.py markdown results.json

`run` links bench/bench_backends.c once with the C sources (release flags,
AVX2 for the SIMD files on x86-64) and once with the Rust C ABI, measures
every FILE in every mode, and, when pkg-config finds LZ4 and Zstd, runs
bench/bench_page_profile.c for both backends on 4 KiB pages. `markdown`
renders the tables used in README.md from the JSON, so no number is typed
by hand.
"""

import argparse
import csv
import datetime
import json
import os
import platform
import shlex
import shutil
import statistics
import subprocess
import sys
import tempfile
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
MODES = ("fast", "balanced", "extreme")
FLAGS = ["-O3", "-flto", "-std=c11", "-Iinclude", "-D_POSIX_C_SOURCE=200809L"]
PAGE_CODECS = (
    "vv-context-c0",
    "lz4-extstate",
    "zstd-context-1-c0",
    "zstd-context-3-c0",
    "zstd-context-9-c0",
)


def sh(cmd, **kw):
    return subprocess.run(cmd, cwd=ROOT, check=True, **kw)


def output(cmd):
    try:
        return (
            subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True, check=True)
            .stdout.strip()
            .splitlines()[0]
        )
    except (OSError, subprocess.CalledProcessError, IndexError):
        return "unavailable"


def c_objects(cc, tmp):
    objs = []
    for name in CORE:
        extra = (
            ["-mavx2"]
            if platform.machine() == "x86_64" and name in ("vv_simd", "vv_decoder")
            else []
        )
        obj = tmp / f"{name}.o"
        sh([*cc, *FLAGS, *extra, "-c", f"src/{name}.c", "-o", str(obj)])
        objs.append(str(obj))
    return objs


def build(args, tmp):
    cc = shlex.split(os.environ.get("CC", "cc"))
    make = os.environ.get("MAKE", "make")
    sh([make, "rust-c-api"], stdout=subprocess.DEVNULL)
    archive = str(ROOT / "build/rust/libvaptvupt_c_api.a")
    libs = ["-ldl", "-lpthread", "-lm"]
    backends = {"C": c_objects(cc, tmp), "Rust": [archive, *libs]}
    tools = {}
    for name, link in backends.items():
        out = tmp / f"throughput-{name}"
        sh([*cc, *FLAGS, "bench/bench_backends.c", *link, "-o", str(out)])
        tools[name] = {"throughput": out}
    pc = shutil.which("pkg-config") and subprocess.run(
        ["pkg-config", "--cflags", "--libs", "liblz4", "libzstd"],
        capture_output=True,
        text=True,
        check=False,
    )
    if pc and pc.returncode == 0:
        deps = shlex.split(pc.stdout)
        rpaths = [f"-Wl,-rpath,{d[2:]}" for d in deps if d.startswith("-L")]
        for name, link in backends.items():
            out = tmp / f"pages-{name}"
            sh(
                [
                    *cc,
                    *FLAGS,
                    "bench/bench_page_profile.c",
                    *link,
                    *deps,
                    *rpaths,
                    "-o",
                    str(out),
                ]
            )
            tools[name]["pages"] = out
    return cc, tools


def cpu_model():
    try:
        with open("/proc/cpuinfo") as info:
            return next(
                l.split(":", 1)[1].strip() for l in info if l.startswith("model name")
            )
    except (OSError, StopIteration):
        return platform.processor()


def pinned(cpu, cmd):
    return ["taskset", "-c", str(cpu), *cmd] if cpu is not None else cmd


def page_rows(binary, cpu, pages):
    rows = {}
    for codec in PAGE_CODECS:
        result = subprocess.run(
            pinned(
                cpu,
                [
                    str(binary),
                    "--size",
                    "4096",
                    "--pages",
                    str(pages),
                    "--codec",
                    codec,
                    "--samples",
                    "101",
                ],
            ),
            cwd=ROOT,
            capture_output=True,
            text=True,
            check=True,
        )
        data = [
            r
            for r in csv.DictReader(
                l for l in result.stdout.splitlines() if not l.startswith("#")
            )
        ]
        for fixture in ("text", "records", "random"):
            mine = [
                r for r in data if r["fixture"] == fixture and r["status"] == "PASS"
            ]
            size = [float(r["compressed_bytes"]) for r in mine if r["phase"] == "size"]

            def speed(phase, mine=mine):
                ns = statistics.median(
                    float(r["ns_per_call"]) for r in mine if r["phase"] == phase
                )
                return 4096 / ns * 1e9 / 1048576

            rows[f"{codec}/{fixture}"] = {
                "codec": codec,
                "fixture": fixture,
                "mean_bytes": statistics.mean(size),
                "encode_mib_s": speed("encode_batch"),
                "decode_mib_s": speed("decode_batch"),
            }
    return rows


def run(args):
    with tempfile.TemporaryDirectory(prefix="vv-backends-") as directory:
        tmp = Path(directory)
        cc, tools = build(args, tmp)
        results = {"throughput": [], "pages": {}}
        for path in args.files:
            for mode in MODES:
                for name, tool in tools.items():
                    line = subprocess.run(
                        pinned(
                            args.cpu,
                            [
                                str(tool["throughput"]),
                                str(path),
                                mode,
                                str(args.min_ms),
                            ],
                        ),
                        cwd=ROOT,
                        capture_output=True,
                        text=True,
                        check=True,
                    )
                    row = json.loads(line.stdout)
                    row["backend"] = name
                    results["throughput"].append(row)
                    print(json.dumps(row), file=sys.stderr)
        for name, tool in tools.items():
            if "pages" in tool:
                results["pages"][name] = page_rows(tool["pages"], args.cpu, args.pages)
        # A copy outside Git (for example an extracted release) passes --commit.
        commit = args.commit or output(["git", "rev-parse", "HEAD"])
        dirty = args.commit is None and bool(
            subprocess.run(
                ["git", "status", "--porcelain", "--untracked-files=no"],
                cwd=ROOT,
                capture_output=True,
                text=True,
                check=False,
            ).stdout.strip()
        )
        results["conditions"] = {
            "date": datetime.datetime.now(datetime.timezone.utc).date().isoformat(),
            "commit": commit,
            "worktree_modified": dirty,
            "cpu": cpu_model(),
            "pinned_cpu": args.cpu,
            "kernel": platform.release(),
            "cc": output([*cc, "--version"]),
            "rustc": output(["rustc", "--version"]),
            "c_flags": "-O3 -flto, -mavx2 for vv_simd.c and vv_decoder.c",
            "rust_flags": "rustc -O, staticlib through the C ABI",
            "throughput_method": f"best of 5 batches of at least {args.min_ms} ms; one frame "
            "per file; default options except mode (XXH64 on)",
            "pages_method": f"bench_page_profile.c, 4 KiB pages, --pages {args.pages}, "
            "median of batches; checksums off; LZ4 raw blocks",
        }
        args.out.write_text(json.dumps(results, indent=1) + "\n")


def markdown(args):
    data = json.loads(args.json.read_text())
    cond = data["conditions"]
    print(
        f"Measured {cond['date']} at commit `{cond['commit'][:7]}` on {cond['cpu']} "
        f"(CPU {cond['pinned_cpu']}), Linux {cond['kernel']}; {cond['cc']}; {cond['rustc']}. "
        f"C: {cond['c_flags']}. Rust: {cond['rust_flags']}. {cond['throughput_method']}.\n"
    )
    print(
        "| File | Mode | Ratio | Rust encode MiB/s | C encode MiB/s | Rust decode MiB/s "
        "| C decode MiB/s |"
    )
    print("|---|---|---:|---:|---:|---:|---:|")
    rows = data["throughput"]
    for row in rows:
        if row["backend"] != "Rust":
            continue
        c = next(
            r
            for r in rows
            if r["backend"] == "C"
            and r["file"] == row["file"]
            and r["mode"] == row["mode"]
        )
        print(
            f"| {row['file']} | {row['mode']} | {row['bytes'] / row['compressed']:.3f} | "
            f"{row['encode_mib_s']:.1f} | {c['encode_mib_s']:.1f} | "
            f"{row['decode_mib_s']:.1f} | {c['decode_mib_s']:.1f} |"
        )
    if data.get("pages"):
        print(f"\n{cond['pages_method']}.\n")
        print(
            "| Codec | Backend | Fixture | Mean bytes | Encode MiB/s | Decode MiB/s |"
        )
        print("|---|---|---|---:|---:|---:|")
        names = {
            "vv-context-c0": "VaptVupt FAST context",
            "lz4-extstate": "LZ4",
            "zstd-context-1-c0": "Zstd level 1",
            "zstd-context-3-c0": "Zstd level 3",
            "zstd-context-9-c0": "Zstd level 9",
        }
        for fixture in ("text", "records", "random"):
            for codec in PAGE_CODECS:
                backends = ("Rust", "C") if codec.startswith("vv") else ("Rust",)
                for backend in backends:
                    r = data["pages"][backend][f"{codec}/{fixture}"]
                    label = backend if codec.startswith("vv") else "—"
                    print(
                        f"| {names[codec]} | {label} | {fixture} | {r['mean_bytes']:.1f} | "
                        f"{r['encode_mib_s']:.1f} | {r['decode_mib_s']:.1f} |"
                    )


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    sub = parser.add_subparsers(dest="cmd", required=True)
    r = sub.add_parser("run")
    r.add_argument("files", nargs="+", type=Path)
    r.add_argument("--out", type=Path, required=True)
    r.add_argument("--cpu", type=int)
    r.add_argument("--pages", type=int, default=8)
    r.add_argument("--min-ms", type=int, default=500)
    r.add_argument("--commit", help="source commit when ROOT is not a Git checkout")
    m = sub.add_parser("markdown")
    m.add_argument("json", type=Path)
    args = parser.parse_args()
    run(args) if args.cmd == "run" else markdown(args)


if __name__ == "__main__":
    main()
