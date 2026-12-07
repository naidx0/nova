#!/bin/bash
# Build a release on this Mac, the same archives release.yml would attach (GitHub Actions cannot run for this repo):
#
#   sh scripts/release-local.sh              build seqd, the app and seq-node in release, then pack
#   sh scripts/release-local.sh --no-build   pack binaries already built (or the SEQ_RELEASE_* paths below)
#   sh scripts/install-local.sh              then install Nova.app from dist-release/ and see which Nova macOS opens
#
# Writes under dist-release/ (or SEQ_RELEASE_OUT), each with a .sha256 beside it:
#   sequence-<triple>.tar.gz      seqd and the app binary, as release.yml packs them
#   Nova-<triple>.zip     Nova.app (unsigned, seqd inside), what scripts/install.sh installs
#   seq-node-<triple>.tar.gz      the windowless server, what scripts/install-node.sh installs
#   install.sh, install-node.sh   the one-line installers, served beside the archives
# The app binary's size is reported (scripts/check-footprint.mjs --app; report only since Nov 24 2026). Nothing here signs,
# tags, uploads or publishes: that is a person's call (docs/SIGNING.md).
set -eu
# The archives carry the files only: no Mac extended attributes (GNU tar on Debian and Ubuntu warns on every one).
export COPYFILE_DISABLE=1
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
BUILD=1
[ "${1:-}" = "--no-build" ] && BUILD=0
case "$(uname -s)/$(uname -m)" in
  Darwin/arm64) TRIPLE=aarch64-apple-darwin ;;
  Darwin/x86_64) TRIPLE=x86_64-apple-darwin ;;
  *) echo "release-local.sh builds the macOS release; this is $(uname -s)/$(uname -m)" >&2; exit 2 ;;
esac
SEQD=${SEQ_RELEASE_SEQD:-$ROOT/target/release/seqd}
APP=${SEQ_RELEASE_APP:-$ROOT/native/target/release/sequence}
NODE=${SEQ_RELEASE_NODE:-$ROOT/target/release/seq-node}
OUT=${SEQ_RELEASE_OUT:-$ROOT/dist-release}
# Pillow writes the app icon; the shared dev venv (scripts/setup-dev.sh) has it.
PY=${SEQ_RELEASE_PYTHON:-}
if [ -z "$PY" ]; then
  for p in "$HOME/.cache/sequence-dev-venv/bin/python3" python3; do
    if "$p" -c 'import PIL' 2>/dev/null; then PY=$p; break; fi
  done
fi
[ -n "$PY" ] || { echo "no Python with Pillow (run sh scripts/setup-dev.sh)" >&2; exit 1; }

if [ "$BUILD" = 1 ]; then
  export MACOSX_DEPLOYMENT_TARGET=12.0
  # `sequence --version` names the commit it was built from (scripts/install-local.sh prints it); -dirty: tracked edits too.
  NOVA_BUILD_COMMIT="$(git rev-parse --short=12 HEAD)$(git diff --quiet HEAD -- 2>/dev/null || echo -dirty)"
  export NOVA_BUILD_COMMIT
  # Shipped binaries carry no build paths (release.yml does the same): the checkout, cargo home and toolchain become nova, cargo, rust.
  export RUSTFLAGS="--remap-path-prefix=$ROOT=nova --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo --remap-path-prefix=$(rustc --print sysroot)=rust"
  node scripts/verify.mjs slot -- sh -c '
    cargo build --locked --release -p sequence-daemon &&
    cargo build --locked --release -p seq-shell --features peers --bin seq-node &&
    cargo build --locked --release --manifest-path native/Cargo.toml -p sequence'
fi
for f in "$SEQD" "$APP" "$NODE"; do [ -f "$f" ] || { echo "missing $f (build it, or drop --no-build)" >&2; exit 1; }; done
node scripts/test-switch-check.mjs "$SEQD" "$APP" "$NODE"
node scripts/check-footprint.mjs --app "$APP"

rm -rf "$OUT" && mkdir -p "$OUT"
work=$(mktemp -d "${TMPDIR:-/tmp}/release-local.XXXXXX")
trap 'rm -rf "$work"' EXIT
sum() { (cd "$OUT" && shasum -a 256 "$1" > "$1.sha256"); }

mkdir -p "$work/sequence-$TRIPLE" "$work/seq-node-$TRIPLE"
cp "$SEQD" "$APP" "$work/sequence-$TRIPLE/"
tar --no-xattrs --no-mac-metadata -czf "$OUT/sequence-$TRIPLE.tar.gz" -C "$work" "sequence-$TRIPLE"
sum "sequence-$TRIPLE.tar.gz"

cp "$NODE" "$work/seq-node-$TRIPLE/seq-node"
tar --no-xattrs --no-mac-metadata -czf "$OUT/seq-node-$TRIPLE.tar.gz" -C "$work" "seq-node-$TRIPLE"
sum "seq-node-$TRIPLE.tar.gz"

"$PY" native/tools/bundle_macos.py --binary "$APP" --seqd "$SEQD" --out "$work/app" >/dev/null
ditto -c -k --keepParent "$work/app/Nova.app" "$OUT/Nova-$TRIPLE.zip"
sum "Nova-$TRIPLE.zip"

cp scripts/install-node.sh "$OUT/"
[ -f scripts/install.sh ] && cp scripts/install.sh "$OUT/"
cat > "$OUT/README.txt" <<'TXT'
Nova, built locally (unsigned). Needs a Mac with Apple silicon.

Install on this Mac, from this folder:
  SEQ_BASE_URL="file://$PWD" sh install.sh

Share it on your network: serve this folder, then on the other Mac run the line it prints.
  python3 -m http.server 8000
  curl -fsSL http://<this-mac's-address>:8000/install.sh | SEQ_BASE_URL=http://<this-mac's-address>:8000 sh

A Linux server (when the seq-node-*-linux-musl archives are here):
  curl -fsSL http://<address>:8000/install-node.sh | SEQ_NODE_BASE_URL=http://<address>:8000 sh

Every archive has a .sha256 beside it; the installers check it before unpacking.
TXT
(cd "$OUT" && ls -l)
