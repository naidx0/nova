#!/bin/sh
# Add the Linux servers' seq-node to a local release, built in Docker on this Mac (GitHub Actions cannot run here):
#
#   sh scripts/release-linux-node.sh            both CPUs into dist-release/ (or SEQ_RELEASE_OUT)
#   sh scripts/release-linux-node.sh aarch64    one CPU (aarch64 or x86_64)
#
# Each is the static musl build scripts/test-install-node.sh proves on Alpine, Debian, Ubuntu and Fedora, packed as
# seq-node-<triple>.tar.gz with a .sha256 beside it: what install-node.sh downloads. x86_64 is cross-built with zig
# (cargo-zigbuild) in the same arm64 container: emulating amd64 crashed the C compiler. Needs Docker (colima with
# 12 GiB: the link needs more than 6).
set -eu
# The archives carry the files only: no Mac extended attributes (GNU tar on Debian and Ubuntu warns on every one).
export COPYFILE_DISABLE=1
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
OUT=${SEQ_RELEASE_OUT:-$ROOT/dist-release}
mkdir -p "$OUT"
cpus=${1:-"aarch64 x86_64"}
for cpu in $cpus; do
  case "$cpu" in
    aarch64) build="cargo build" ;;
    x86_64) build="cargo zigbuild" ;;
    *) echo "unknown CPU $cpu (aarch64 or x86_64)" >&2; exit 2 ;;
  esac
  triple=$cpu-unknown-linux-musl
  # Under the repository: Docker on a Mac shares the home folder only.
  work="$ROOT/target/release-linux-node/$triple"
  rm -rf "$work" && mkdir -p "$work/seq-node-$triple"
  echo "== seq-node for $triple"
  docker run --rm --platform linux/arm64 -v "$ROOT:/src:ro" -v "seqnode-target-$cpu:/target" \
    -v seqnode-cargo:/usr/local/cargo/registry -v "$work:/out" -e CARGO_TARGET_DIR=/target \
    -e CFLAGS_aarch64_unknown_linux_musl=-mno-outline-atomics -w /src rust:1.100-alpine sh -euc "
      apk add -q musl-dev build-base perl pkgconf linux-headers cmake zig
      if [ $cpu = x86_64 ]; then rustup target add $triple >/dev/null; cargo install -q --locked cargo-zigbuild; fi
      $build -q --locked --release --target $triple -p seq-shell --features peers,static-node --bin seq-node
      cp /target/$triple/release/seq-node /out/seq-node-$triple/"
  # A shipped binary never has seq-vault's test switch (scripts/test-switch-check.mjs).
  node scripts/test-switch-check.mjs "$work/seq-node-$triple/seq-node"
  tar --no-xattrs --no-mac-metadata -czf "$OUT/seq-node-$triple.tar.gz" -C "$work" "seq-node-$triple"
  (cd "$OUT" && shasum -a 256 "seq-node-$triple.tar.gz" > "seq-node-$triple.tar.gz.sha256")
  rm -rf "$work"
done
[ -f "$OUT/install-node.sh" ] || cp scripts/install-node.sh "$OUT/"
(cd "$OUT" && ls -l seq-node-*-linux-musl.tar.gz)
