#!/bin/sh
# Runs what needs one on a real disk of 4 MB, no rights needed: on Linux in memory and seen by this run only, on a Mac an image.
set -e
cd "$(dirname "$0")/../../.."
cargo test -p nova-host --test all --no-run
all='
    for one in disk::a_full_disk_refuses_in_plain_words_and_loses_nothing disk::a_session_that_breaks_on_a_full_disk_says_so_once_there_is_room \
        library::what_is_made_while_the_disk_is_full_is_in_it_when_there_is_room; do
        rm -rf "$NOVA_SMALL_DISK"/*
        cargo test -p nova-host --test all $one -- --exact --ignored --nocapture || exit 1
    done'
if [ "$(uname)" = Darwin ]; then
    at=$(mktemp -d)
    hdiutil create -quiet -size 4m -fs HFS+ -volname nova-small "$at/disk.dmg"
    mkdir "$at/disk"
    hdiutil attach -quiet -nobrowse -mountpoint "$at/disk" "$at/disk.dmg"
    trap 'hdiutil detach -quiet -force "$at/disk"; rm -f "$at/disk.dmg"' EXIT
    df -k "$at/disk"
    NOVA_SMALL_DISK="$at/disk" sh -c "$all"
    exit
fi
export NOVA_SMALL_DISK=/tmp/nova-small
exec unshare -Urm sh -c "mkdir -p /tmp/nova-small && mount -t tmpfs -o size=4m none /tmp/nova-small && df -k /tmp/nova-small && { $all
}"
