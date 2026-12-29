#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${OUT:?Set OUT to an empty absolute directory}"
export CARGO_PROFILE_DEV_DEBUG=0
xcodebuild -version | tee "$OUT/machine.txt"
xcrun simctl list devices available | grep -E "^--|iPhone" >> "$OUT/machine.txt"
bash phone/Tests/check.sh
rustup target add aarch64-apple-ios-sim
cargo build --locked --target aarch64-apple-ios-sim -p nova-phone --lib
cargo test --locked -p nova-road --features relay-test --example phone
cargo test --locked -p nova-phone --test walk
echo "Built the simulator library and passed the host walks. Simulator UI pending." > "$OUT/summary.md"
