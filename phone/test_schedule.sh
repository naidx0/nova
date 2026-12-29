#!/bin/bash
# Check the individual CI jobs and the same walks in a single local run.
set -euo pipefail
cd "$(dirname "$0")"
base=$(mktemp -d)
trap 'rm -rf "$base"' EXIT
cat > "$base/pictures" <<'WALKS'
pictures|iPhone 17 Pro Max|1
pictures-night|iPhone 17 Pro Max|0
WALKS
cat > "$base/small" <<'WALKS'
scan|iPhone 17 Pro Max|0
small-black|iPhone 17e|1
WALKS
echo 'phone|iPhone 17 Pro Max|0' > "$base/large"
cat "$base"/{pictures,small,large} > "$base/all"

walk() (
    [[ $# == 3 ]]
    printf '%s|%s|%s\n' "$@" >> "$base/actual"
    # A failure must stop this walk without skipping any of the later ones.
    [[ $1 != "$failure" ]]
    touch "$base/$1.passed"
)
source schedule.sh
for group in all pictures small large; do
    IFS='|' read -r first _ < "$base/$group"
    for failure in "$first" none; do
        status=0
        > "$base/actual"
        rm -f "$base/$failure.passed"
        run_matrix "$group"
        diff -u "$base/$group" "$base/actual"
        if [[ $failure == none ]]; then
            [[ $status == 0 ]]
        else
            [[ $status == 1 && ! -f "$base/$failure.passed" ]]
        fi
    done
done
