#!/bin/bash
# Exercise the same process boundaries as the simulator runner with a failing QR scan.
set -euo pipefail
cd "$(dirname "$0")"
base=$(mktemp -d)
place=$base
trap 'rm -rf "$base"' EXIT
walk() (
    if [[ $1 == scan ]]; then
        touch "$place/scan"
        exit 1
    fi
    if [[ $1 != pictures ]]; then [[ -e "$place/pictures" ]]; fi
    touch "$place/$1"
)
source schedule.sh
for lanes in all groups; do
    status=0
    if [[ $lanes == all ]]; then run_matrix all; else run_matrix pictures; run_matrix small; run_matrix large; fi
    [[ $status == 1 ]]
    for test in pictures scan phone small-night small-ultra large-night large-ultra; do
        [[ -f "$place/$test" ]]
    done
    place="$place/next"
    mkdir "$place"
done
