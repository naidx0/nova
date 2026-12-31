#!/usr/bin/env bash
# The tests of the kit's crate that draws, in its maker's code without our changes, at the version that the window takes.
#   cd window/vendor/stencil-gfx && ../../../tools/cloud/own.sh <a new folder> <words of cargo nextest run>
# Ours names its dependencies itself, theirs is a part of a workspace: so it is their code with our Cargo.toml.
set -euo pipefail
own="$1"; shift
rev="$(sed -n 's/^stencil-kit = .*rev = "\([0-9a-f]*\)".*/\1/p' ../../Cargo.toml)"
git init -q "$own"
# As it lies there: one commit whole, and no line ends of Windows.
git -C "$own" fetch -q --depth 1 https://github.com/stencil-hq/tern "$rev"
git -C "$own" -c core.autocrlf=false checkout -q FETCH_HEAD -- lib/gfx
cp Cargo.toml "$own/lib/gfx/Cargo.toml"
cp ../../Cargo.lock ../../rust-toolchain.toml "$own/lib/gfx/"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cd "$own/lib/gfx"
echo "the maker's own code at $rev"
# That they do not run at all is a fault here and turns the job red. A red test of theirs is what one wanted to know.
cargo nextest run --no-run "$@"
cargo nextest run --no-fail-fast --status-level all --final-status-level fail "$@" || echo "red in the maker's own code"
