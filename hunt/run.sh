#!/bin/bash
# Builds and runs the wire measurements, from the top of the repository, five seeds each. Times are on Tokio's own clock,
# bytes are counted below QUIC. `hunt/REPORT.md` says which line of it is which number.
hunt/build.sh || exit 1
at=$(ls -t target/release/build/nova-road/*/out/simulated-* | grep -v '\.d$' | head -1)
r() { "$at" --ignored --exact "company::wire::$1" --nocapture --test-threads 1; }
r sizes
r more::here
for seed in 71 72 73 74 75; do
    export WIRE_SEED=$seed
    WIRE_LINES=good,loss,slow,bad WIRE_LETTERS=120,4000 WIRE_PANES=0/1,1/1,1/10,4/10,1/50 r more::prints
    WIRE_LINES=good,loss,slow,bad WIRE_SIZES=2000 WIRE_WAYS=base,lane,window,lane-4m,bbr,bbr-lane r more::replies
    WIRE_LINES=good,loss,slow,bad WIRE_SIZES=20000 WIRE_WAYS=base,lane,window,bbr-lane r more::replies
    WIRE_LINES=good,loss,slow,bad WIRE_AHEAD=1,4 WIRE_WAYS=base,1m,bbr r more::files
    WIRE_LINES=good,loss,slow WIRE_AHEAD=8 WIRE_WAYS=lane-p16,lane-p16-w16,lane-256k-p16,bbr-lane-p16 r more::files
    WIRE_LINES=good,loss,slow,bad r works
    WIRE_FIRST=1 WIRE_SIZES=2000 WIRE_LINES=good,loss,slow,bad WIRE_WAYS=base,deflate,window,bbr r accounts
    WIRE_LINES=good WIRE_BUSY=0,5,20 WIRE_EVERY=5000,15000 r more::seconds
    r more::boths
done
WIRE_SEED=71 WIRE_SIZES=100,2000,20000 WIRE_LINES=good,slow r accounts
