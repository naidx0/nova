#!/bin/bash
# Builds the measuring code as the hunt did. Prints only errors and where the program is.
export CARGO_TERM_COLOR=never CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_INCREMENTAL=true
cargo test --release --locked -p nova-road --test simulated --no-run 2>&1 | grep -E "^error|Executable|Finished" -A14
exit "${PIPESTATUS[0]}"
