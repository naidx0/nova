#!/bin/bash
# A real Nova without a window, in a folder of its own, with an agent that only pretends. Linux.
#   nova-try.sh start            builds it when NOVA_BIN is not set, starts it, lets this script in, and says ready
#   nova-try.sh doctor           is this one worth driving: which build, does it run, does it answer, may we in
#   nova-try.sh nova <words>     any command of `nova` in it, with its key: new, list, follow, say, cancel, status, log
#   nova-try.sh stop             ends only what `start` began. What was seen stays in $TRY/evidence, a file for each command
# TRY is the folder (default: $TMPDIR/nova-try). Two at once: give each its own TRY.
set -euo pipefail
TRY=${TRY:-${TMPDIR:-/tmp}/nova-try}
ROOT=$(git -C "$(dirname "$0")" rev-parse --show-toplevel)
BIN=${NOVA_BIN:-${CARGO_TARGET_DIR:-$ROOT/target}/debug/nova}
[ -x "$TRY/nova" ] && BIN="$TRY/nova"
export NOVA_SETUP_TRY="$TRY/home" NOVA_DOOR_BY_SCRIPT=1 DBUS_SESSION_BUS_ADDRESS="unix:path=$TRY/no-bus"
KEY="$TRY/key"
# Nova does not run as root. In a container where one is root, everything here goes on as `nobody`.
if [ "$(id -u)" = 0 ]; then
  as() { setpriv --reuid nobody --regid nogroup --clear-groups env HOME="$TRY" SHELL=/bin/sh "$@"; }
else
  as() { "$@"; }
fi
nova() { as "$BIN" "$@"; }

case "${1:-}" in
start)
  [ -e "$TRY/home" ] && { echo "There is one in $TRY already: doctor it, or stop it."; exit 1; }
  if [ -z "${NOVA_BIN:-}" ]; then (cd "$ROOT" && cargo build --locked -p nova-server --features pretend --bin nova); fi
  grep -qa -- --pretend "$BIN" || { echo "$BIN has no pretended agent in it. Build it with --features pretend."; exit 1; }
  mkdir -p "$TRY/home" "$TRY/evidence" "$TRY/project"
  if [ "$(id -u)" = 0 ]; then
    # It has to reach the program and its folder, and neither may be opened further for that.
    cp -p "$BIN" "$TRY/nova"; BIN="$TRY/nova"; chown -R nobody:nogroup "$TRY"
  fi
  nova start --keys-in-file
  as python3 - "$TRY/home/app.trysequence.nova" project Shop "$TRY/project" < "$(dirname "$0")/speaks.py" > /dev/null
  nova door open
  nova ask Verify --key "$KEY" > "$TRY/asks" 2>&1 & asks=$!
  for _ in $(seq 100); do
    digits=$(nova door | grep -oE '\b[0-9]{4}\b' | head -1 || true)
    [ -n "$digits" ] && break; sleep 0.1
  done
  [ -n "$digits" ] || { cat "$TRY/asks"; echo "Nobody asked to be let in."; exit 1; }
  nova door yes "$digits" --may all
  wait $asks
  exec "$0" doctor ;;
doctor)
  echo "build   $(stat -c %y "$BIN" | cut -c1-19)  $BIN"
  echo "commit  $(git -C "$ROOT" log -1 --format='%cd  %h %s' --date=format-local:'%Y-%m-%d %H:%M:%S' -- crates)"
  [ "$(stat -c %Y "$BIN")" -ge "$(git -C "$ROOT" log -1 --format=%ct -- crates)" ] || echo "OLDER than the last commit of the engine: it proves nothing about that one"
  nova status
  nova list --key "$KEY" > /dev/null
  echo "ready   $TRY" ;;
nova) shift; cd "$TRY/project"
  # Only the words for programs take a key.
  key=(); case "${1:-}" in new|list|follow|say|cancel) key=(--key "$KEY") ;; esac
  log="$TRY/evidence/$(date +%H%M%S-%N | cut -c1-10)-$1.txt"
  printf '$ nova %s\n' "${*@Q}" > "$log"
  set +e; nova "$@" "${key[@]}" 2>&1 | tee -a "$log"; done=${PIPESTATUS[0]}
  echo "exit $done" >> "$log"; exit "$done" ;;
stop)
  [ -d "$TRY/home" ] || { echo "Nothing runs in $TRY."; exit 0; }
  nova off --work --quiet || true
  rm -rf "$TRY/home" "$TRY/project" "$TRY/nova" "$KEY" "$TRY/asks"
  echo "ended   what was seen is in $TRY/evidence" ;;
*) sed -n '2,8p' "$0"; exit 2 ;;
esac
