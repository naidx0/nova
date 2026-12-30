#!/bin/bash
# hunt/run.sh hunt::hunt_talk [hunt::hunt_list ...]: builds, then runs each. HUNT_SIZES, HUNT_KIND, HUNT_SETTLED go through.
cd "$(dirname "$0")/../window" && mkdir -p target
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_INCREMENTAL=true
cargo test --release --no-run --message-format short > target/hunt-build.log 2>&1 || { grep error target/hunt-build.log | cut -c1-260 | sort -u; exit 1; }
exe=$(grep -oE 'target/release/[^)]*nova_window[^)]*' target/hunt-build.log | tail -1)
for t in "$@"; do timeout ${HUNT_LIMIT:-120} "$exe" --ignored --nocapture --test-threads=1 "$t" 2>&1 | tee "target/run-${t//:/_}.log"; done
