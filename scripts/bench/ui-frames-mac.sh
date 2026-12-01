#!/bin/bash
# ui-frames-mac.sh <worktree>: build the app with --features bench-ui and run --bench-ui on a throwaway, already-onboarded profile (a fresh one shows onboarding, which is not the app). Needs an unlocked screen.
cd "$1" || exit 2
EXE=$(~/dev/lanes/slot.sh 1 bash -c 'cargo build --release -p sequence --features bench-ui --manifest-path native/Cargo.toml --message-format=json 2>/dev/null | grep -o "\"executable\":\"[^\"]*/sequence\"" | tail -1 | cut -d\" -f4')
[ -x "$EXE" ] || { echo "no exe: $EXE"; exit 3; }
(caffeinate -d -t 70 >/dev/null 2>&1 &)
W=$(mktemp -d /tmp/bench-ui.XXXXXX); mkdir -p $W/profile/data $W/profile/crash $W/home; echo "{\"onboarded\":true}" > $W/profile/data/ui-settings.json
env -i HOME=$W/home PATH=/usr/bin:/bin ${NOVA_ANIM_TRACE:+NOVA_ANIM_TRACE=1} SEQUENCE_DEBUG_PROFILE=$W/profile SEQUENCE_DATA=$W/profile/data NOVA_CRASH_DIR=$W/profile/crash "$EXE" --bench-ui > $W/out.txt 2>&1 & P=$!
for i in $(seq 1 60); do kill -0 $P 2>/dev/null || break; sleep 1; done; kill $P 2>/dev/null
cat $W/out.txt | sed 's/total_frames=[0-9]* //'; rm -rf $W
