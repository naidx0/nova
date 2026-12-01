#!/bin/sh
# sccache before 0.20 hashes these target-local cargo variables, so two cold target dirs never share one compile.
unset CARGO_TARGET_DIR CARGO_BUILD_TARGET_DIR CARGO_BUILD_BUILD_DIR CARGO_BUILD_JOBS
# sccache refuses an incremental compile (exit 1). Cargo makes only workspace members incremental, and those never hit
# the cache anyway (their source paths differ per worktree), so they go straight to rustc; dependencies stay cached.
for a in "$@"; do
  case "$a" in incremental=*) exec "$@" ;; esac
done
# sccache also refuses to start while CARGO_INCREMENTAL is set; rustc never reads it (cargo turned it into the flag).
unset CARGO_INCREMENTAL
exec sccache "$@"
