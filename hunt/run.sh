#!/bin/bash
# Builds and runs the wire measurements. From the top of the repository. Times are on Tokio's own clock, bytes below QUIC.
export CARGO_TERM_COLOR=never CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
cargo test --release -p nova-road --test simulated --no-run || exit 1
r() { cargo test --release -p nova-road --test simulated -- --ignored --exact "company::wire::$1" --nocapture --test-threads 1; }
r sizes
WIRE_LINES=good,loss,bad r works
WIRE_SIZES=100,2000,20000 WIRE_LINES=good,loss,bad r accounts
# The ceilings: a larger send window, each frame deflated alone, both, and BBR.
WIRE_FIRST=1 WIRE_SIZES=2000,20000 WIRE_LINES=good,far,loss,slow,bad WIRE_WAYS=base,window,deflate,both,bbr,bbrdeflate r accounts
