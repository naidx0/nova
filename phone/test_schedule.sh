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
    [[ -e "$place/scan" ]]
    touch "$place/$1"
)
source schedule.sh
for lanes in 1 2; do
    status=0
    run_matrix "$lanes"
    [[ $status == 1 ]]
    for test in scan phone small-night small-ultra large-night large-ultra; do
        [[ -f "$place/$test" ]]
    done
    place="$place/next"
    mkdir "$place"
done
