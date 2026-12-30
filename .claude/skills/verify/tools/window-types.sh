#!/bin/bash
# The types of Nova's window and of its tests, for Windows (win) or a Mac (mac), looked at on Linux. Nothing is linked and
# no test runs. The first time takes long, after that some minutes in place of the 40 of a machine at GitHub.
#   window-types.sh [win|mac]     in the worktree that is meant. Ends with "exit N <head> <system>"
set -u
W=$(git rev-parse --show-toplevel); here=$(cd "$(dirname "$0")" && pwd); cc=$here/no-compiler
case "${1:-win}" in mac) T=aarch64-apple-darwin ;; win) T=x86_64-pc-windows-msvc ;; *) sed -n 2,4p "$0"; exit 2 ;; esac
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$W/window/target} CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 GIT_LFS_SKIP_SMUDGE=1
u=${T//-/_}; export "CC_$u=$cc" "CXX_$u=$cc" "AR_$u=$cc"
cd "$W/window" && rustup target add "$T" 2> /dev/null; cargo check --locked --tests --target "$T" --message-format short
done=$?; echo "exit $done $(git rev-parse --short HEAD) $T"; exit $done
