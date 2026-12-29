#!/bin/bash
# The adapter needs Swift and the standard library. Exercise the wire contract even without Xcode.
set -eu
cd "$(dirname "$0")/.."
place="$(mktemp -d)"
trap 'rm -rf "$place"' EXIT
mkdir -p "$place/Sources/Nova" "$place/Tests/NovaTests"
if [ -d App/Desk ]; then cp App/Desk/*.swift App/Invitation.swift "$place/Sources/Nova/"; fi
cp Shared/SessionCounts.swift "$place/Sources/Nova/"
cp Tests/*Tests.swift "$place/Tests/NovaTests/"
cat > "$place/Package.swift" <<'SWIFT'
// swift-tools-version: 6.0
import PackageDescription

let package = Package(name: "Nova", platforms: [.macOS(.v14)], targets: [
    .target(name: "Nova"),
    .testTarget(name: "NovaTests", dependencies: ["Nova"])
])
SWIFT
swift test --package-path "$place"
