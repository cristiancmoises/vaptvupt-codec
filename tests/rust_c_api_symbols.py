# SPDX-License-Identifier: Apache-2.0
"""Check that the Rust archive defines every external function in include/."""

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
# One statement holding a declaration: return type, name, parameters.
PROTOTYPE = re.compile(
    r"\s*([A-Za-z_][\w\s\*]*?)\b(vv[zah]?_\w+)\s*\([^()]*\)\s*", re.DOTALL
)


# Entry points still served only by C. Shrink this list as they are ported.
PENDING = {
    "vva_decode",
    "vva_decode4",
    "vva_decode4_with_workspace",
    "vva_decode_ctx",
    "vva_decode_sequences",
    "vva_decode_sequences_limited",
    "vva_decode_sequences_v2",
    "vva_decode_sequences_v2_limited",
    "vva_decode_with_workspace",
    "vva_decode_workspace_alignment",
    "vva_decode_workspace_size",
    "vva_encode_ctx",
    "vvh_decode",
    "vvh_decode4",
    "vvh_decode4_with_workspace",
    "vvh_decode_with_workspace",
    "vvh_decode_workspace_alignment",
    "vvh_decode_workspace_size",
}


def declared():
    names = set()
    for header in sorted((ROOT / "include").glob("*.h")):
        text = header.read_text()
        text = re.sub(r"/\*.*?\*/|//[^\n]*", " ", text, flags=re.DOTALL)
        text = re.sub(r"^\s*#[^\n]*(\\\n[^\n]*)*", " ", text, flags=re.MULTILINE)
        # Inline definitions end at '{' and are skipped as static below.
        for statement in re.split(r"[;{}]", text):
            match = PROTOTYPE.fullmatch(statement)
            if match and not re.search(r"\b(static|typedef|return)\b", match.group(1)):
                names.add(match.group(2))
    return names


def main():
    archive = sys.argv[1]
    nm = subprocess.run(
        ["nm", "-g", "--defined-only", archive],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    defined = {
        f[2]
        for f in (l.split() for l in nm.splitlines())
        if len(f) == 3 and f[1] == "T"
    }
    wanted = declared()
    missing = sorted(wanted - defined - PENDING)
    stale = sorted(PENDING & defined)
    if missing or stale:
        if missing:
            print("Rust C ABI is missing:", " ".join(missing))
        if stale:
            print("Ported, remove from PENDING:", " ".join(stale))
        return 1
    done = len(wanted - PENDING)
    print(f"Rust C ABI defines {done} of {len(wanted)} declared functions;")
    print(f"pending: {len(PENDING & wanted)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
