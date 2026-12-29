#!/bin/bash
# Produce a static XCFramework for both Apple silicon simulators and phones.
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_PROFILE_DEV_DEBUG=0 IPHONEOS_DEPLOYMENT_TARGET=26.0
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
args=()
for arch in aarch64-apple-ios-sim aarch64-apple-ios; do
  cargo build --locked --lib -p nova-phone --target "$arch"
  args+=(-library "$PWD/target/$arch/debug/libnova_phone.a" -headers "$PWD/crates/nova-phone/include")
done
tmp=$(mktemp -d)
xcodebuild -create-xcframework "${args[@]}" -output "$tmp/NovaCore.xcframework"
if [[ -d phone/NovaCore.xcframework ]]; then mv phone/NovaCore.xcframework "$tmp/previous"; fi
mv "$tmp/NovaCore.xcframework" phone/
