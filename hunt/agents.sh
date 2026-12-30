#!/bin/bash
# From the root of the repository. All measurements of the area "agents", or one: hunt/agents.sh hunt_agents::cat
# Same settings as the other hunters, so builds are quick and numbers can be compared.
export CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_PROFILE_RELEASE_INCREMENTAL=true
# nova-agents alone does not build its tests (uuid without v4): it needs nova-host beside it.
exec cargo test --release --locked -p nova-agents -p nova-host --features nova-host/pretend --lib --test all -- \
    --ignored --nocapture --test-threads=1 "${1:-hunt}"
