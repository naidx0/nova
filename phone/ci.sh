#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${OUT:?Set OUT to an empty absolute directory}"
export CARGO_PROFILE_DEV_DEBUG=0
began=$SECONDS
group=${NOVA_GROUP:-all}
record=${NOVA_FILM:-0}
bash phone/test_schedule.sh
python3 phone/tokens.py
xcodebuild -version | tee "$OUT/machine.txt"
xcrun simctl list devices available | grep -E "^--|iPhone" >> "$OUT/machine.txt"
(cd phone && python3 -B -m unittest test_metrics)
bash phone/Tests/check.sh
bash phone/check-ios.sh
cargo test --locked -p nova-road --features relay-test --example phone
cargo test --locked -p nova-phone --lib --test walk
cargo build --locked -p nova-road --features relay-test --example phone
command -v xcodegen >/dev/null || brew install xcodegen
root=$PWD
limit=41943040
failure() {
    printf '%s failed on %s during %s.\n' "$1" "$2" "$3" | tee -a "$OUT/summary.md" >&2
}
work=$(mktemp -d)
# Reuse products. Isolate every pairing, desktop, profile, result bundle and recording.
walk() (
    set -euo pipefail
    export NOVA_CASE=$1 NOVA_ULTRA=$3
    # Only the hosted unit tests import Nova with @testable. Keep their
    # products separate and reuse them for both sets of pictures.
    scheme=NovaWalk
    testable=NO
    if [[ $1 == pictures || $1 == pictures-night ]]; then
        scheme=Nova
        testable=YES
    fi
    lane=$work/$scheme
    tmp=$work/$1
    started_walk=$SECONDS
    unit_status=0
    evidence=$OUT
    if [[ $1 != phone ]]; then evidence=$OUT/$1; fi
    device=$2
    step="fixture startup"
    films=(walk.mp4)
    finished=0
    finish() {
        local result=$?
        if [[ $result != 0 ]]; then
            if [[ $step == PhoneWalk && -s "$tmp/walk.log" ]]; then
                # Only publish a file and line, never arbitrary application output.
                line=$(grep -Eo 'PhoneWalk[.]swift:[0-9]+' "$tmp/walk.log" | head -1 || true)
                stage=$(awk '/^NOVA_STEP [A-Za-z]+$/ {stage=$2} END {print stage}' "$tmp/walk.log")
                step="$step ${stage:-Launch}${line:+ ($line)}"
            fi
            failure "$NOVA_CASE" "$device" "$step"
        fi
        if [[ $finished == 0 ]]; then cleanup; fi
        printf '%s finished after %s s, elapsed %s s.\n' "$NOVA_CASE" "$((SECONDS-started_walk))" "$((SECONDS-began))" >> "$OUT/summary.md"
        exit "$result"
    }
    mkdir -p "$tmp" "$evidence"
    target/debug/examples/phone > "$tmp/control" &
    host=$!
    cleanup() {
        if [[ -n "${film:-}" ]]; then
            kill -INT "$film" 2>/dev/null || true
            wait "$film" || true
        fi
        kill "$host" 2>/dev/null || true
        if [[ -n "${udid:-}" ]]; then
            if [[ $NOVA_CASE == phone ]]; then
                container=$(xcrun simctl get_app_container "$udid" app.nova.phone data) || container=""
                if [[ -n $container ]]; then
                    for sample in frame-probe.json empty-0.json {empty,paired}-{1,2,3}.json; do
                        if [[ -s "$container/Documents/$sample" ]]; then
                            cp "$container/Documents/$sample" "$OUT/$sample"
                        fi
                    done
                fi
            elif [[ $NOVA_CASE == scan ]]; then
                container=$(xcrun simctl get_app_container "$udid" app.nova.phone data) || container=""
                if [[ -n $container && -s "$container/Documents/scroll.json" ]]; then
                    cp "$container/Documents/scroll.json" "$evidence/scroll.json"
                fi
            fi
            xcrun simctl shutdown "$udid" 2>/dev/null || true
            xcrun simctl delete "$udid"
        fi
        if [[ -d "$tmp/walk.xcresult" ]]; then
            step="screenshot export"
            xcrun xcresulttool export attachments --path "$tmp/walk.xcresult" --output-path "$tmp/images"
            python3 "$root/phone/evidence.py" "$tmp/images" "$evidence"
        fi
        if [[ -s "$tmp/walk.mp4" ]]; then
            step="film export"
            if [[ $(wc -c < "$tmp/walk.mp4") -gt $limit ]]; then
                step="film split"
                xcrun swift "$root/phone/Split.swift" "$tmp/walk.mp4" "$evidence" "$limit"
                films=(walk-1.mp4 walk-2.mp4)
            else
                cp "$tmp/walk.mp4" "$evidence/walk.mp4"
            fi
        fi
    }
    trap finish EXIT
    for _ in {1..200}; do
        [[ -s "$tmp/control" ]] && break
        kill -0 "$host"
        sleep .2
    done
    read -r NOVA_FIXTURE < "$tmp/control"
    export NOVA_FIXTURE
    [[ $NOVA_FIXTURE == http://127.0.0.1:* ]]
    if [[ ! -d $lane ]]; then
        mkdir -p "$lane"
        # App's vector marks point to the desktop artwork outside this lane.
        step="staging artwork"
        cp -RL phone/{App,Tests,Shared,Walk,Widget,project.yml} "$lane/"
        python3 phone/check-assets.py "$lane/App/Assets.xcassets"
        cp -R "$root/phone/NovaCore.xcframework" "$lane/NovaCore.xcframework"
    fi
    cd "$lane"
    step="project generation"
    xcodegen generate --spec project.yml
    grep -Fq "$NOVA_FIXTURE" "Nova.xcodeproj/xcshareddata/xcschemes/$scheme.xcscheme"
    # Each scenario gets a new device, including consecutive runs of the same size.
    step="simulator lookup"
    read -r model runtime < <(xcrun simctl list devices available -j | python3 -c '
import json,sys
devices=json.load(sys.stdin)["devices"]
print(*next((d["deviceTypeIdentifier"],key) for key in sorted(devices, reverse=True) if "iOS-26-" in key
            for d in devices[key] if d["name"]==sys.argv[1]))' "$2")
    step="simulator creation"
    udid=$(xcrun simctl create "Nova $1" "$model" "$runtime")
    step="simulator boot"
    xcrun simctl bootstatus "$udid" -b
    # Use the product optimizer in every walk. Only this temporary simulator
    # build has the fixture. A normal Release (or Debug) has no test entry point.
    build=(xcodebuild -project Nova.xcodeproj -scheme "$scheme" -configuration Release
           -destination "platform=iOS Simulator,id=$udid" -derivedDataPath "$lane/Derived"
           -parallel-testing-enabled NO ONLY_ACTIVE_ARCH=YES "ENABLE_TESTABILITY=$testable" 'OTHER_SWIFT_FLAGS=$(inherited) -D NOVA_WALK')
    step="build for testing"
    "${build[@]}" build-for-testing
    app="$lane/Derived/Build/Products/Release-iphonesimulator/Nova.app"
    if [[ $1 == pictures || $1 == phone ]]; then
        step="link diagnostics"
        bytes=$(wc -c < "$app/Nova")
        symbols=$(xcrun nm -gU "$app/Nova" | wc -l)
        printf '%s Release executable with testability %s, %d bytes, %d defined external symbols.\n' \
            "$scheme" "$testable" "$bytes" "$symbols" | tee -a "$OUT/summary.md" > "$evidence/linkage.txt"
        # Keep dependency names and section sizes, never a raw symbol dump.
        xcrun size -m "$app/Nova" | awk '/^Segment |__mod_init_func|__init_offsets/' >> "$evidence/linkage.txt"
        xcrun otool -L "$app/Nova" | awk 'NR > 1 {print $1}' >> "$evidence/linkage.txt"
    fi
    step="version check"
    for key in CFBundleVersion CFBundleShortVersionString; do
        main=$(plutil -extract "$key" raw "$app/Info.plist")
        widget=$(plutil -extract "$key" raw "$app/PlugIns/NovaWidget.appex/Info.plist")
        [[ -n $main && $main == "$widget" ]]
    done
    if [[ $1 == pictures ]]; then
        step="NovaTests"
        # Run once, preserving a failed unit result even if the walk succeeds.
        "${build[@]}" test-without-building -only-testing:NovaTests || {
            failure "$1" "$device" "$step"
            unit_status=1
        }
    elif [[ $scheme == NovaWalk && $1 != scan && $record == 1 ]]; then
        step="recording setup"
        started=$(python3 -c 'import time; print(time.time())')
        echo "$started" > "$tmp/started"
        xcrun simctl io "$udid" recordVideo --codec=h264 "$tmp/walk.mp4" &
        film=$!
    fi
    step="PhoneWalk"
    "${build[@]}" test-without-building -only-testing:PhoneWalk -resultBundlePath "$tmp/walk.xcresult" | tee "$tmp/walk.log"
    if [[ $1 == phone ]]; then
        step="frame probe retrieval"
        container=$(xcrun simctl get_app_container "$udid" app.nova.phone data)
        cp "$container/Documents/frame-probe.json" "$OUT/frame-probe.json"
        step="launch sample retrieval"
        for sample in empty-0.json {empty,paired}-{1,2,3}.json; do
            cp "$container/Documents/$sample" "$OUT/$sample"
        done
        step="frame probe validation"
        python3 - "$OUT/frame-probe.json" >> "$OUT/summary.md" <<'PYTHON'
import json, sys
report = json.load(open(sys.argv[1]))
print("Simulator display callbacks", report)
assert report["words"] == 10000 and report["liveUpdates"] > 1
assert report["stream"]["frames"] >= 2 and report["control"]["missed"] > 0
assert report["firstFrameMS"] > 0 and report["launchToFrameMS"] > 0
PYTHON
    fi
    finished=1
    step="simulator cleanup"
    cleanup
    files=(01-Pair.png 02-Sessions.png 20-Camera.png)
    if [[ $scheme == Nova ]]; then
        files+=(05-Stream.png 06-Permission.png 13-Inbox.png 15-Sessions.png 18-PairingLink.png 19-Computers.png 22-Usage.png 23-NewChat.png
                24-Report.png 25-ReportStart.png 26-Mail.png 27-InboxActions.png)
    elif [[ $1 == scan ]]; then
        files+=(28-Archive.png 29-Scrolled.png scroll.json)
    else
        files+=(03-Message.png 04-Reply.png 05-Stream.png 06-Permission.png 07-Steer.png 08-Stopped.png
                09-Offline.png 10-Reconnected.png 11-New.png 12-Home.png 13-Inbox.png 14-Cleared.png
                15-Sessions.png 16-Changes.png 18-PairingLink.png 19-Computers.png 22-Usage.png 23-NewChat.png)
        if [[ $record == 1 ]]; then files+=("${films[@]}"); fi
    fi
    if [[ $1 == phone ]]; then
        files+=(17-Logbook.png)
    fi
    for file in "${files[@]}"; do
        step="checking $file"
        [[ -s "$evidence/$file" ]] || { echo "Missing $file"; exit 1; }
        [[ $(wc -c < "$evidence/$file") -le $limit ]] || { echo "$file is too large to publish"; exit 1; }
    done
    if [[ $1 == scan ]]; then
        step="archive scroll validation"
        python3 "$root/phone/scroll_metrics.py" "$evidence/scroll.json" >> "$OUT/summary.md"
    fi
    if [[ ${films[0]} == walk-1.mp4 ]]; then
        printf '%s recording split into %s and %s.\n' "$1" "${films[0]}" "${films[1]}" >> "$OUT/summary.md"
    fi
    step=NovaTests
    if [[ $unit_status != 0 ]]; then exit "$unit_status"; fi
    appearance=Night
    if [[ $NOVA_ULTRA == 1 ]]; then appearance=Black; fi
    printf '%s passed on %s. %s, default text size.\n' "$1" "$2" "$appearance" >> "$OUT/summary.md"
)
status=0
source phone/schedule.sh
run_matrix "$group"
if [[ $group == large || $group == all ]]; then
    if [[ $record == 1 ]]; then
        xcrun swift "$root/phone/Slow.swift" "$work/phone/walk.mp4" "$OUT/slow.mp4" "$(cat "$work/phone/started")" "$work/phone/walk.log" || {
            failure phone "iPhone 17 Pro Max" "slow-motion export"
            status=1
        }
    fi
    python3 phone/metrics.py "$OUT" || {
        failure phone "iPhone 17 Pro Max" "performance checks"
        status=1
    }
fi
echo "Total ci.sh time $((SECONDS-began)) seconds." >> "$OUT/summary.md"
exit "$status"
