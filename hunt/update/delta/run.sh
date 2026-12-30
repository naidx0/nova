#!/bin/sh
# delta/run.sh <folder with 0.0.7 0.0.8 0.0.9, each with Nova.exe and Nova-mac.zip> <scratch folder>
set -eu
cd "$(dirname "$0")"; rel=$1; room=$2; bin=${CARGO_TARGET_DIR:-target}/release/hunt-delta
for v in 0.0.7 0.0.8 0.0.9; do
  rm -rf "$room/win-$v" "$room/mac-$v"; mkdir -p "$room/win-$v" "$room/mac-$v"
  ln "$rel/$v/Nova.exe" "$room/win-$v/Nova.exe" 2>/dev/null || cp "$rel/$v/Nova.exe" "$room/win-$v/"
  (cd "$room/mac-$v" && unzip -q "$rel/$v/Nova-mac.zip")
done
for pair in "0.0.8 0.0.9" "0.0.7 0.0.8" "0.0.7 0.0.9"; do
  set -- $pair
  for system in win mac; do
    echo "$system $1 to $2"
    "$bin" make "$room/$system-$1" "$room/$system-$2" "$room/patch"
    n=0; while [ $n -lt 5 ]; do
      rm -rf "$room/out"; "$bin" use "$room/$system-$1" "$room/patch" "$room/out"; n=$((n+1))
    done
    diff -r "$room/out" "$room/$system-$2" && echo "every file is the same"
  done
done
"$bin" blocks "$rel/0.0.8/Nova.exe" "$rel/0.0.9/Nova.exe"
