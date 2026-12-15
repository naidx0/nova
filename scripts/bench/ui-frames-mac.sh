#!/bin/bash
# Measure a visible turn through the isolated Electron capture.
set -eu
cd "$1" || exit 2
test -f desktop/test/capture.mjs || exit 3
NOVA_FRAME_PROBE=1 node scripts/desktop-check.mjs
