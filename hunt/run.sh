#!/bin/sh
# Builds once, then measures, one after the other. Pretend data goes to a temporary folder and is deleted after each test,
# also logs of 2 GB. After a test that was cut off, look for what it left there: TMPDIR says where.
set -eu
cd "$(dirname "$0")/.."
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_INCREMENTAL=true
run() { cargo test --release --locked -p nova-host --features nova-host/pretend --test all "$@"; }
run --no-run
for t in ${*:-b_grok d_programs a_logs e_usage f_spent g_round h_files i_long_rest}; do
  run -- "rest_cost::$t" --ignored --nocapture --test-threads=1
done
