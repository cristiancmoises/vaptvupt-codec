# SPDX-License-Identifier: Apache-2.0
"""Compare the installed-style CLI entry points against the scalar C build."""

import re
import subprocess
import sys
import tempfile
from pathlib import Path


def run(binary, *args, cwd):
    return subprocess.run(
        (binary, *args), cwd=cwd, capture_output=True, timeout=60, check=False
    )


def without_speed(stderr):
    return re.sub(rb"\d+\.\d+ MB/s", b"<speed> MB/s", stderr)


def compare(c_cli, rust_cli, *args, cwd, status=0):
    reference = run(c_cli, *args, cwd=cwd)
    candidate = run(rust_cli, *args, cwd=cwd)
    if (
        reference.returncode != status
        or candidate.returncode != status
        or reference.stdout != candidate.stdout
        or without_speed(reference.stderr) != without_speed(candidate.stderr)
    ):
        raise AssertionError((args, reference, candidate))


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def test(c_cli, rust_cli, cwd, *, c_frontend=False):
    text = b"sequential frames and text encoding\n" * 450
    # Cross the 4 MiB independent-frame boundary with a nonempty tail.
    multi = b"0123456789ab" * ((4 << 20) // 12 + 5)
    fixtures = {
        "empty": b"",
        "ação": text,
        "bin": bytes(range(256)) * 12,
        "multi": multi,
    }
    options = [
        ("empty", ()),
        ("ação", ("-m", "fast", "--no-rep", "-A", "3")),
        ("ação", ("-m", "balanced", "--format-v2", "-D", "16", "-w", "15")),
        ("ação", ("-m", "extreme")),
        ("bin", ("--fast", "--bcj")),
        ("bin", ("--filter", "arm64")),
        ("bin", ("--auto-filter",)),
        ("multi", ("-T", "0")),
        ("multi", ("-T", "2")),
    ]
    for name, contents in fixtures.items():
        (cwd / name).write_bytes(contents)
    for name, flags in options:
        args = ("-c", *flags, "-o", "frame.zupt", name)
        reference = run(c_cli, *args, cwd=cwd)
        require(reference.returncode == 0, reference)
        frame = (cwd / "frame.zupt").read_bytes()
        compare(c_cli, rust_cli, *args, cwd=cwd)
        require((cwd / "frame.zupt").read_bytes() == frame, (name, flags))
        for binary in (c_cli, rust_cli):
            result = run(binary, "-d", "-o", "restored", "frame.zupt", cwd=cwd)
            require(result.returncode == 0, result)
            require((cwd / "restored").read_bytes() == fixtures[name], (name, flags))
        compare(c_cli, rust_cli, "-t", "frame.zupt", cwd=cwd)

    for binary in (c_cli, rust_cli):
        result = run(binary, "-c", "ação", cwd=cwd)
        require(result.returncode == 0, result)
        frame = (cwd / "ação.zupt").read_bytes()
        for suffix, output in ((".zupt", "default"), (".vv", "default"), (".data", "default.data.orig")):
            source = "default" + suffix
            (cwd / source).write_bytes(frame)
            result = run(binary, "-d", source, cwd=cwd)
            require(result.returncode == 0, result)
            require((cwd / output).read_bytes() == text, (binary, suffix))

        result = run(binary, "-h", cwd=cwd)
        require(result.returncode == 0 and b"Usage:" in result.stderr, result)
        result = run(binary, "-b", "ação", cwd=cwd)
        require(result.returncode == 0 and result.stderr.count("✓".encode()) == 3, result)

    for args in [
        ("-c", "-D", "4097", "ação"),
        ("-c", "--accel", "+2", "ação"),
        ("-c", "-w", "9", "ação"),
        ("-c", "-T", "2147483648", "ação"),
        ("-c", "-m", "typo", "ação"),
        ("-c", "--filter", "typo", "ação"),
        ("-c", "--bcj", "--bcj-arm64", "ação"),
        ("-c", "ação", "bin"),
        ("-c", "-f", "ação"),
        ("-c", "ação", "-o"),
    ]:
        compare(c_cli, rust_cli, *args, cwd=cwd, status=1)

    (cwd / "bad.zupt").write_bytes(frame[:-1])
    compare(c_cli, rust_cli, "-t", "bad.zupt", cwd=cwd, status=1)
    require(not (cwd / "unwritten").exists(), "unexpected output before decode")
    compare(c_cli, rust_cli, "-d", "-o", "unwritten", "bad.zupt", cwd=cwd, status=1)
    require(not (cwd / "unwritten").exists(), "truncated input left an output file")

    damaged = bytearray(frame)
    damaged[-12] ^= 1  # Change the footer's checksum, leaving the magic intact.
    (cwd / "bad.zupt").write_bytes(damaged)
    compare(c_cli, rust_cli, "-t", "bad.zupt", cwd=cwd, status=1)
    compare(c_cli, rust_cli, "-t", "--fast", "bad.zupt", cwd=cwd)

    # A streaming frame may leave its content-size hint at zero.
    unknown_size = bytearray(frame)
    unknown_size[8:16] = bytes(8)
    (cwd / "stream.zupt").write_bytes(unknown_size)
    if c_frontend:
        # The C frontend sizes its buffer from the content-size hint. Keep
        # its existing behavior when only the linked library is replaced.
        reference = run(c_cli, "-d", "-o", "stream", "stream.zupt", cwd=cwd)
        compare(
            c_cli, rust_cli, "-d", "-o", "stream", "stream.zupt",
            cwd=cwd, status=reference.returncode,
        )
    else:
        result = run(rust_cli, "-d", "-o", "stream", "stream.zupt", cwd=cwd)
        require(result.returncode == 0, result)
        require((cwd / "stream").read_bytes() == text, "streaming frame output")

    print(f"Rust CLI parity passed ({len(options)} encoding configurations)")


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4) or (len(sys.argv) == 4 and sys.argv[3] != "--c-frontend"):
        sys.exit(f"Usage: {sys.argv[0]} C_CLI RUST_CLI [--c-frontend]")
    with tempfile.TemporaryDirectory(prefix="vaptvupt-cli-parity-") as directory:
        test(
            Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve(), Path(directory),
            c_frontend=len(sys.argv) == 4,
        )
