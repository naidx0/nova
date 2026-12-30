#!/usr/bin/env bash
# Only for measuring. The same steps as warm.yml and cloud.yml, with the store in a file in place of GitHub's.
set -uo pipefail
WHAT="--workspace --exclude nova-windows --exclude nova-pages --exclude nova-chrome --lib --bins --tests"
S="$RUNNER_TEMP/store.tzst"; W="$GITHUB_WORKSPACE"
echo "CPU $(lscpu | sed -n 's/^Model name: *//p')"
wipe() { rm -rf ~/.cargo/registry ~/.cargo/git "$W/target"; }
new() { git ls-files -z | xargs -0 touch; }  # As after a checkout.
run() { # <name> [filter]
  local s=$(date +%s) f="$OUT/$(tr ' ,' '__' <<<"$1").txt" r
  cargo nextest run --locked --no-run $WHAT > "$f" 2>&1; r=$?
  echo "STATE $1: $(( $(date +%s) - s )) s to fetch and build, exit $r, crates of others built: $(grep -E '^ +Compiling' "$f" | grep -vc ' nova-'), of ours: $(grep -cE '^ +Compiling nova-' "$f"), fetched: $(grep -cE '^ +(Downloaded|Updating)' "$f")"
  if [ $r != 0 ]; then grep -E "^error" "$f" | sort | uniq -c | sort -rn | head -5; fi
  if [ -n "${2:-}" ]; then cargo nextest run --locked --no-fail-fast --status-level fail --final-status-level fail $WHAT -E "$2" 2>&1 | grep -E "Summary|FAIL" | head -5; fi
  return $r
}
keep() { rm -rf target/debug/build/nova-*; find target/debug/build -name '*.pdb' -delete; tar -C / -cf - "${HOME#/}/.cargo/registry/index" "${HOME#/}/.cargo/registry/cache" "${HOME#/}/.cargo/git" "${W#/}/target/debug/build" | zstd -T0 -3 -q -f -o "$S"; ls -la "$S"; }
read_() { local s=$(date +%s); zstd -d -q -c "$S" | tar -C / -xf -; echo "unpacked in $(( $(date +%s) - s )) s"; }
cd "$W"

wipe; new; run "empty" 'package(nova-model)'
wipe; cargo fetch --locked -q; cargo test --locked --no-run $WHAT > /dev/null 2>&1; keep
wipe; read_; new; run "right" 'package(nova-model)'

# As the other lane would find it: a store of next, and a lock and settings that differ.
git fetch -q --depth 1 origin 3cb57f03c7a6b97b8fc5aaff84541f9592baf3ee 2>/dev/null || git fetch -q --depth 1 origin naid/look-calm-window
git checkout -q FETCH_HEAD; git log -1 --format='the other lane: %h %s'
wipe; read_; new; run "from another version" 'package(nova-model)'
grep -E '^ +Compiling' "$OUT/from_another_version.txt" | grep -v ' nova-' | head -40
wipe; new; run "another version, empty" 'package(nova-model)'
git checkout -q "$GITHUB_SHA"

# Half of what cargo built is missing.
wipe; read_; find target/debug/build -type f | awk 'NR % 2' | tr '\n' '\0' | xargs -0 rm; new; run "every second file of the build missing" 'package(nova-model)'
# As if unpacking had stopped in the middle.
wipe; zstd -d -q -c "$S" | head -c $(( $(zstd -d -q -c "$S" | wc -c) / 2 )) | tar -C / -xf - 2>&1 | tail -2; du -sm ~/.cargo/registry ~/.cargo/git target 2>/dev/null; new; run "unpacked to the half" 'package(nova-model)'
exit 0
