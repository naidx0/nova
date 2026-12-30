#!/bin/bash
# From anywhere: does the window with its tests compile on Linux? Errors only.
cd "$(dirname "$0")/../window" && mkdir -p target
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_INCREMENTAL=true
cargo check --release --tests --message-format short > target/hunt-check.log 2>&1
grep -E "error|Finished" target/hunt-check.log | cut -c1-260 | sort -u | head -80
