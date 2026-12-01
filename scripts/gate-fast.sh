#!/bin/sh
# The fast gate for native UI work: build the app, then run only the tests of the modules the branch touched.
# Usage: sh scripts/gate-fast.sh [base]     (base defaults to origin/main)
# Exit 0 only when the build and every selected test run passed. The full native suite is not run here: it runs in the
# background after a merge.
set -u
base="${1:-origin/main}"
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root/native" || exit 64
export PATH="$HOME/.cargo/bin:$PATH"
start=$(date +%s)

changed=$( { git diff --name-only "$base"...HEAD; git diff --name-only HEAD; } | sort -u)
[ -z "$changed" ] && { echo "gate-fast: nothing changed against $base"; exit 0; }

# One line per test run: "<package> <kind> <filter>".
runs=$(printf '%s\n' "$changed" | awk -F/ '
  $1 != "native" { next }
  $2 == "kit" && $3 == "tests"      { sub(/\.rs$/, "", $4); print "nova-kit test " $4; next }
  $2 == "kit"                       { print "nova-kit lib -"; next }
  $2 == "shell"                     { print "nova-shell lib -"; print "nova-scenes lib sidebar"; next }
  $2 == "data"                      { print "nova-data lib -"; next }
  $2 == "app"                       { print "sequence bin -"; next }
  # The source scans read every scenes file, so any scenes change runs them (Nov 19: two of them caught what the
  # touched module tests did not).
  $2 == "scenes"                    { print "nova-scenes lib copy_rules"; print "nova-scenes test two_line_cards" }
  $2 == "scenes" && $3 == "tests"   { sub(/\.rs$/, "", $4); print "nova-scenes test " $4; next }
  $2 == "scenes" && $4 == "chat"    { print "nova-scenes lib chat::"; next }
  $2 == "scenes" && $4 == "pages" && NF >= 6 { print "nova-scenes lib pages::" $5 "::"; next }
  $2 == "scenes" && $4 == "pages"   { f = $5; sub(/\.rs$/, "", f); print "nova-scenes lib pages::" f; next }
  $2 == "scenes"                    { f = $4; sub(/\.rs$/, "", f); print "nova-scenes lib " f "::"; next }
' | sort -u)

echo "gate-fast: against $base"
echo "[build] cargo build -p sequence --features shot"
blog=$(mktemp)
cargo build -p sequence --features shot >"$blog" 2>&1 || { grep -E "^error" -A8 "$blog" | head -60; echo "gate-fast: FAIL (build), log $blog"; exit 1; }
rm -f "$blog"

# The source guards (hand-set sizes, the grid, type sizes, ratchets): about 20 s.
glog=$(mktemp)
(cd "$root" && cargo nextest run -j 4 --no-fail-fast -p seq-guards >"$glog" 2>&1)
if [ $? -ne 0 ]; then grep -E "^\s+(FAIL|native/|pages/|chat/)|ratchet|literal" "$glog" | sort -u | head -40; echo "[guards] FAIL, log $glog"; echo 1 > "$root/native/.gate-fast-failed"; else echo "[guards] ok"; rm -f "$glog"; fi

fail=0
printf '%s\n' "$runs" | while read -r pkg kind filter; do
  [ -z "$pkg" ] && continue
  case "$kind" in
    lib)  [ "$filter" = "-" ] && set -- -p "$pkg" --lib || set -- -p "$pkg" --lib "$filter" ;;
    test) set -- -p "$pkg" --test "$filter" ;;
    bin)  set -- -p "$pkg" --bins ;;
  esac
  log=$(mktemp)
  cargo test "$@" >"$log" 2>&1
  code=$?
  grep -E "^test result" "$log" | sed "s|^|[$pkg $kind $filter] |"
  if [ $code -ne 0 ]; then
    grep -E "^test .* FAILED|panicked at" "$log" | head -20
    echo "[$pkg $kind $filter] exit $code, log $log"
    echo 1 > "$root/native/.gate-fast-failed"
  else
    rm -f "$log"
  fi
done
if [ -f "$root/native/.gate-fast-failed" ]; then rm -f "$root/native/.gate-fast-failed"; fail=1; fi
echo "gate-fast: $([ $fail -eq 0 ] && echo PASS || echo FAIL) in $(( $(date +%s) - start )) s"
exit $fail
