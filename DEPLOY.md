# VaptVupt Codec — Release Procedure

Current published release: v3.0.0. Copyright 2026 Cristian Cezar Moisés. First-party
work is Apache-2.0; the XXH64-derived file remains BSD-2-Clause. See `LICENSE`
and `NOTICE`.

The [published v3.0.0 release](https://git.securityops.com.br/cristiancmoises/vaptvupt-codec/releases/tag/v3.0.0) has a signed tag, the
source archive, a signed SHA-256 manifest and the release public key; it ships
no binary. v2.65.14 also has a static Linux x86-64 C CLI. Updating documentation does not require
rebuilding those assets or moving the tag.

New release packages use `.zupt`. Existing `.tar.gz` assets from older
releases remain published and must not be deleted, replaced, or retagged.

## 1. Validate the release commit

Start from a clean worktree and run the complete release gate:

```sh
git diff --check
make clean
make
make check-debug
make test
make amalg
make amalg-verify
make scalar-test
```

For a new release, set `version` to the intended version without the leading
`v` and set `tag="v${version}"`. Confirm the version markers match. Older numbers in
`CHANGELOG.md` and explicitly historical benchmark sections must remain.

## 2. Sign the commit and tag

The maintainer's configured, valid OpenPGP key must sign both objects. Do not
add a DCO `Signed-off-by` trailer unless the maintainer is deliberately making
that certification.

```sh
git commit -S -m "release: VaptVupt Codec ${version}"
git verify-commit HEAD
git tag -s -a "$tag" -m "VaptVupt Codec $tag"
git verify-tag "$tag"
```

## 3. Build and verify the `.zupt` package

Export the signed tag into a fresh staging directory. The release archive is
unencrypted and uses Zupt's VaptVupt backend at level 9, its maximum compression
setting:

```sh
release_tmp=$(mktemp -d)
git archive --format=tar --prefix="vaptvupt-codec-${version}/" "$tag" |
  tar -xf - -C "$release_tmp"
zupt compress --vv -l 9 vaptvupt-codec-${version}-source.zupt \
  "$release_tmp/vaptvupt-codec-${version}"
zupt test vaptvupt-codec-${version}-source.zupt
zupt list vaptvupt-codec-${version}-source.zupt
sha256sum vaptvupt-codec-${version}-source.zupt > SHA256SUMS
```

Extract into another empty directory, compare its paths and SHA-256 hashes with
the tagged tree, then run the release gate from the extracted source. Zupt v1.6
normalizes extracted regular files to mode `0600` and therefore does not
preserve Git executable bits; release validation must exercise scripts through
their declared interpreter or restore executable bits where direct execution
is required. The archive must not contain `.git`, build output, credentials,
prompt text, private reports, or unrelated files.

Users extract the package with:

```sh
zupt test vaptvupt-codec-${version}-source.zupt
zupt extract -o ./vaptvupt-codec-${version} \
  vaptvupt-codec-${version}-source.zupt
```

This package is a Zupt archive container, not a single raw VaptVupt frame.

### Linux x86-64 CLI

The CLI is built from the Rust crates. Build it statically from the
extracted, validated source; the target fails if the result is dynamically
linked and then runs the CLI contract against it:

```sh
guix shell glibc:static gcc-toolchain -- make static-cli
python3 tests/rust_cli_parity.py ./vaptvupt-c ./vaptvupt-static
```

Any toolchain with a static C library works; outside Guix, pass the same
`make static-cli`. Package `vaptvupt-static` as `vaptvupt` in a `.zupt`
archive, and record its SHA-256 in `SHA256SUMS`. The C reference CLI
(`make vaptvupt-c`) is a test oracle, not a release asset.

Licensing differs from the 2.65.x binaries, which linked musl (MIT)
statically. A static glibc build embeds LGPL-2.1-or-later code and needs
glibc's license text and a source offer in the archive; a build for
`x86_64-unknown-linux-musl` keeps the earlier terms. Either way, include
the Rust standard library's MIT and Apache-2.0 notices and the GCC runtime
library exception that apply to the linked runtime.

## 4. Publish without rewriting history

For a new release, push the signed tag explicitly and fast-forward the
release branch on the intended forges. Never use `--force` or `--mirror`.
Verify that each peeled tag resolves to the signed release commit. A branch
may later carry documentation fixes; do not move the published tag.

Publish the release with the verified source archive, `SHA256SUMS`, and its
detached signature. Include a binary archive only for a platform actually
built and tested for that release. If included, the release public key and
benchmark evidence do not substitute for verifying the asset signatures.

Forge-generated source snapshots may still appear in the interface; they are
not manually uploaded package assets. Release notes must identify the signed
tag, archive SHA-256, Apache-2.0/BSD-2-Clause licensing split, and the exact
Zupt extraction command. Download every uploaded asset again and verify its
size and SHA-256 before declaring publication complete.

## 5. Smoke test

```sh
printf '%s\n' "In Code We Trust" > sample.txt
./vaptvupt -c -m extreme -o sample.zupt sample.txt
./vaptvupt -d -o sample.out sample.zupt
cmp sample.txt sample.out
```
