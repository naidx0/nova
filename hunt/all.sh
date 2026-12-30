#!/bin/bash
# The built tests one after another, never two at once: hunt/all.sh "<env> <test>" ...
cd "$(dirname "$0")/../window"
exe=$(grep -oE 'target/release/[^)]*nova_window[^)]*' target/hunt-build.log | tail -1)
for one in "$@"; do
  echo "### $one"; set -- $one
  env "${@:1:$#-1}" timeout "${HUNT_LIMIT:-60}" "$exe" --ignored --nocapture --test-threads=1 "${@: -1}" 2>&1 | grep -vE "^running|^$|filtered out" | cut -c1-330
done
