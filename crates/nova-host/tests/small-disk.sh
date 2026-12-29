#!/bin/sh
# Runs disk.rs on a real disk of 4 MB (in memory, seen by this run only, no rights needed). Linux.
set -e
cd "$(dirname "$0")/../../.."
cargo test -p nova-host --test all --no-run
exec unshare -Urm sh -c '
    mkdir -p /tmp/nova-small && mount -t tmpfs -o size=4m none /tmp/nova-small && df -k /tmp/nova-small
    for one in a_full_disk_refuses_in_plain_words_and_loses_nothing a_session_that_breaks_on_a_full_disk_says_so_once_there_is_room; do
        rm -rf /tmp/nova-small/*
        NOVA_SMALL_DISK=/tmp/nova-small cargo test -p nova-host --test all disk::$one -- --exact --ignored --nocapture || exit 1
    done'
