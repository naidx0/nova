#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${OUT:?Set OUT to an empty absolute directory}"
export CARGO_PROFILE_DEV_DEBUG=0
xcodebuild -version | tee "$OUT/machine.txt"
xcrun simctl list devices available | grep -E "^--|iPhone" >> "$OUT/machine.txt"
bash phone/Tests/check.sh
bash phone/check-ios.sh
cargo test --locked -p nova-road --features relay-test --example phone
cargo test --locked -p nova-phone --test walk
cargo build --locked -p nova-road --features relay-test --example phone
command -v xcodegen >/dev/null || brew install xcodegen
tmp=$(mktemp -d)
target/debug/examples/phone > "$tmp/control" &
host=$!
cleanup() {
  if [[ -n "${film:-}" ]]; then
    kill -INT "$film" 2>/dev/null || true
    wait "$film" || true
  fi
  kill "$host" 2>/dev/null || true
  if [[ -d "$tmp/walk.xcresult" ]]; then
    xcrun xcresulttool export attachments --path "$tmp/walk.xcresult" --output-path "$tmp/images" || return
    python3 - "$tmp/images" "$OUT" <<'PY'
from pathlib import Path
import json, shutil, sys
source, out = map(Path,sys.argv[1:])
for case in json.loads((source/'manifest.json').read_text()):
    for item in case['attachments']:
        for name in ['01 Pair','02 Sessions','03 Message','04 Reply']:
            if item['suggestedHumanReadableName'].startswith(name):
                shutil.copyfile(source/item['exportedFileName'],out/(name.replace(' ','-')+'.png'))
PY
  fi
}
trap cleanup EXIT
for _ in {1..200}; do
  [[ -s "$tmp/control" ]] && break
  kill -0 "$host"
  sleep .2
done
read -r NOVA_FIXTURE < "$tmp/control"
export NOVA_FIXTURE
[[ $NOVA_FIXTURE == http://127.0.0.1:* ]]
cd phone
# Put only the ephemeral loopback address in the generated scheme.
xcodegen generate --spec project.yml
grep -Fq "$NOVA_FIXTURE" Nova.xcodeproj/xcshareddata/xcschemes/Nova.xcscheme || { echo "Missing loopback fixture in test scheme"; exit 1; }
udid=$(xcrun simctl list devices available -j | python3 -c '
import json,sys
devices=json.load(sys.stdin)["devices"]
print(next(d["udid"] for key in sorted(devices, reverse=True) if "iOS-26-" in key
           for d in devices[key] if d["name"]=="iPhone 17 Pro Max"))')
xcrun simctl bootstatus "$udid" -b
build=(xcodebuild -project Nova.xcodeproj -scheme Nova -destination "platform=iOS Simulator,id=$udid" -derivedDataPath "$tmp/Derived" -parallel-testing-enabled NO)
"${build[@]}" build-for-testing
xcrun simctl io "$udid" recordVideo --codec=h264 "$OUT/walk.mp4" &
film=$!
"${build[@]}" test-without-building -resultBundlePath "$tmp/walk.xcresult"
trap - EXIT
cleanup
for file in 01-Pair.png 02-Sessions.png 03-Message.png 04-Reply.png walk.mp4; do
  [[ -s "$OUT/$file" ]] || { echo "Missing $file"; exit 1; }
  [[ $(wc -c < "$OUT/$file") -le 41943040 ]] || { echo "$file is too large to publish"; exit 1; }
done
echo "The simulator paired, typed a message and saw the reply. The host counted one turn over the private relay." > "$OUT/summary.md"
