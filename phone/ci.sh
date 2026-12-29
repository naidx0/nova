#!/bin/bash
# What a free Mac has. From here on this script builds the app, walks through it and puts what it saw into $OUT.
set -eu
xcodebuild -version | tee "$OUT/machine.txt"
xcrun simctl list devices available | grep -E "^--|iPhone" >> "$OUT/machine.txt"
echo "The machine answers. There is no app here yet." > "$OUT/summary.md"
