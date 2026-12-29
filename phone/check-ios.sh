#!/bin/bash
# Compile the engine for the simulator before linking it into the app.
set -euo pipefail
cd "$(dirname "$0")/.."
xcodebuild -version
xcrun simctl list devices available
xcrun simctl list runtimes
uname -m
which xcodegen cargo rustup ffmpeg || true
swift --version
df -h .
export CARGO_PROFILE_DEV_DEBUG=0
rustup target add aarch64-apple-ios-sim
cargo build --locked --target aarch64-apple-ios-sim -p nova-road --lib
xcrun swiftc -typecheck -module-name Nova -enable-testing phone/Tests/AccessTests.swift phone/App/Invitation.swift
