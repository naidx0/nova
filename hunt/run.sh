#!/bin/sh
# Builds once, then measures. Pretend data goes to a temporary folder and is deleted after each test, also logs of 2 GB.
# After a test that was cut off by `timeout`, look for what it left there: TMPDIR says where.
set -eu
cd "$(dirname "$0")/.."
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
run() { cargo test --release --locked -p nova-host --features nova-host/pretend --test all "$@"; }
run --no-run
for t in b_grok c_rest d_programs a_logs; do
  run -- "rest_cost::$t" --ignored --nocapture --test-threads=1
done
