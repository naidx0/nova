#!/bin/sh
# The updater of every Nova that is out, from its own tag, against new lists: old/run.sh <scratch folder> [tag...]
set -eu
here=$(cd "$(dirname "$0")" && pwd); room=$1; shift
[ $# -gt 0 ] || set -- v0.0.1 v0.0.2 v0.0.3 v0.0.4 v0.0.5 v0.0.6 v0.0.7 v0.0.8 v0.0.9
cd "$here"
for tag; do
  to=$room/$tag; mkdir -p "$to/tree" "$to/try/src"
  git -C "$(git rev-parse --show-toplevel)" archive "$(git rev-parse "$tag^{commit}")" Cargo.toml Cargo.lock crates assets/fonts licenses | tar -x -C "$to/tree"
  cp "$here/old.rs" "$to/try/src/main.rs"
  cat > "$to/try/Cargo.toml" <<X
[package]
name = "old"
version = "0.0.0"
edition = "2024"
[workspace]
[dependencies]
nova-setup = { path = "../tree/crates/nova-setup" }
sha2 = "0.11"
flate2 = "1"
X
  cp "$here/../Cargo.lock" "$to/try/Cargo.lock"
  (cd "$to/try" && CARGO_TARGET_DIR=$room/target cargo build -q --release)
  rm -rf "$to/home"; mkdir "$to/home"
  echo "$tag ($(git rev-parse --short "$tag^{commit}"))"
  "$room/target/release/old" "$to/home"
done
