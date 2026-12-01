#!/bin/bash
# Lean-ness bench for the native GPUI app on macOS (the Mac counterpart of lean.ps1).
#
#   lean-mac.sh <exe> startup [runs=7]          first presented frame (ms since process start), median and range
#   lean-mac.sh <exe> chat [rows=2000] [runs=5] first presented frame opening a seeded N-row channel chat (200 threads)
#   lean-mac.sh <exe> idle [seconds=120] [step=5]   idle RSS (process tree) and CPU% over the window, after a settle
#   lean-mac.sh <exe> states [seconds=120]      onboarded, fake CLIs on PATH: idle CPU%, idle wakeups/s and context switches/s
#                                               of the tree with the window shown, hidden (NSRunningApplication hide) and shown
#                                               again. Minimizing takes the same path in GPUI (the occlusion callback), and
#                                               System Events would need Accessibility and can raise a dialog, so it is not driven.
#   lean-mac.sh <exe> size                      exe bytes
#
# What it reads: startup is the app's own --startup-report line (first_frame_ms_since_process_start). Idle RSS is the
# sum of `ps -o rss` over the app pid and every descendant (upper bound: shared pages are double counted). CPU% is the
# delta of `ps -o cputime` (10 ms resolution) over the window, as a share of one core, summed over the tree.
# The app never sees the person's data: SEQUENCE_DEBUG_PROFILE moves the store, secrets and crash dir into a throwaway
# profile and HOME is a throwaway folder. Use a RELEASE build: a debug exe is 20x larger and says nothing about users.
set -u
EXE=${1:?usage: lean-mac.sh <exe> <startup|idle|size> [n]}; MODE=${2:?mode}; A=${3:-}; B=${4:-}
[ -x "$EXE" ] || { echo "not executable: $EXE" >&2; exit 2; }
WORK=$(mktemp -d "${TMPDIR:-/tmp}/lean-mac.XXXXXX"); P="$WORK/profile"; mkdir -p "$P/data" "$P/crash" "$WORK/home"
cleanup() { [ -n "${APP_PID:-}" ] && kill "$APP_PID" 2>/dev/null; rm -rf "$WORK"; }
trap cleanup EXIT
# exec: a backgrounded run_env's pid is the app itself, so cleanup's kill reaches it (and idle RSS counts no shell).
run_env() { exec env -i HOME="$WORK/home" PATH=/usr/bin:/bin SEQUENCE_DEBUG_PROFILE="$P" SEQUENCE_DATA="$P/data" NOVA_CRASH_DIR="$P/crash" "$@"; }

median() { sort -n | awk '{a[NR]=$1} END{ if(NR==0){print "n/a"} else if(NR%2){print a[(NR+1)/2]} else {printf "%.1f\n",(a[NR/2]+a[NR/2+1])/2} }'; }
tree() { # pid and all descendants
  local p=$1 kids; echo "$p"; kids=$(pgrep -P "$p" 2>/dev/null); for k in $kids; do tree "$k"; done
}
rss_kb() { local s=0 p r; for p in $(tree "$1"); do r=$(ps -o rss= -p "$p" 2>/dev/null | tr -d ' '); s=$((s + ${r:-0})); done; echo "$s"; }
cpu_s() { # summed cputime of the tree, seconds (ps prints [DD-]HH:MM:SS.ss or MM:SS.ss)
  local s=0 p t
  for p in $(tree "$1"); do
    t=$(ps -o cputime= -p "$p" 2>/dev/null | tr -d ' ')
    [ -n "$t" ] && s=$(echo "$s $t" | awk '{n=split($2,x,/[:-]/); v=0; for(i=1;i<=n;i++) v=v*60+x[i]; print $1+v}')
  done
  echo "$s"
}

case "$MODE" in
  size) stat -f '%z bytes' "$EXE"; shasum -a 256 "$EXE" | cut -c1-16 ;;
  startup)
    RUNS=${A:-7}; V=""; COLD=""
    for i in $(seq 1 "$RUNS"); do
      out=$(run_env "$EXE" --quiet-window --startup-report --exit-after 3 2>&1 | grep -o 'first_frame_ms_since_process_start=[0-9.]*' | head -1 | cut -d= -f2)
      echo "run $i: ${out:-none} ms" >&2
      [ "$i" = 1 ] && COLD="$out"
      [ -n "$out" ] && V="$V$out"$'\n'
    done
    echo "startup first frame, ms since process start, $RUNS runs (first is cold): cold ${COLD:-n/a}  median $(printf '%s' "$V" | median)  min $(printf '%s' "$V" | sort -n | head -1)  max $(printf '%s' "$V" | sort -n | tail -1)" ;;
  chat)
    ROWS=${A:-2000}; RUNS=${B:-5}
    echo '{"onboarded":true}' > "$P/data/ui-settings.json"
    (run_env "$EXE" --quiet-window --startup-report --exit-after 1 >/dev/null 2>&1)
    python3 - "$P/app/sequence.db" "$ROWS" <<'PY'
import sqlite3, sys, time
db, rows = sys.argv[1], int(sys.argv[2])
con = sqlite3.connect(db); cur = con.cursor(); now = int(time.time() * 1000)
cur.execute("BEGIN")
long_tid = 1
for i in range(200):
    cur.execute("INSERT INTO threads(title,agent,status,created_at,updated_at,kind,archived,pinned) VALUES(?,?,?,?,?,'chat',0,0)",
                (f"Bench thread {i}", "claude", "idle", now - (200 - i) * 1000, now - (200 - i) * 1000))
    tid = cur.lastrowid
    for m in range(3):
        role = "user" if m % 2 == 0 else "agent"
        body = f'{{"type":"text","delta":"msg {m} of {i}"}}' if role == "agent" else f"msg {m} of {i}"
        cur.execute("INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?,?,'text',?,?)", (tid, role, body, now - (200 - i) * 1000 + m))
    if i == 100: long_tid = tid
for m in range(rows):
    role = "user" if m % 2 == 0 else "agent"
    raw = f"Row {m}: the quick brown fox jumps over the lazy dog to give this row width to wrap. `code {m}`"
    body = f'{{"type":"text","delta":"{raw}"}}' if role == "agent" else raw
    cur.execute("INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?,?,'text',?,?)", (long_tid, role, body, now + m))
con.commit(); con.close()
print(long_tid)
PY
    TID=$(sqlite3 "$P/app/sequence.db" "SELECT thread_id FROM messages GROUP BY thread_id ORDER BY COUNT(*) DESC LIMIT 1")
    echo "{\"onboarded\":true,\"nav.last_route\":\"channel:t$TID\"}" > "$P/data/ui-settings.json"
    V=""
    for i in $(seq 1 "$RUNS"); do
      out=$(run_env "$EXE" --quiet-window --startup-report --exit-after 3 2>&1 | grep -o 'first_frame_ms_since_process_start=[0-9.]*' | head -1 | cut -d= -f2)
      echo "chat run $i: ${out:-none} ms" >&2; [ -n "$out" ] && V="$V$out"$'\n'
    done
    echo "chat open ($ROWS rows, 200 threads), ms since process start, $RUNS runs: median $(printf '%s' "$V" | median)  min $(printf '%s' "$V" | sort -n | head -1)  max $(printf '%s' "$V" | sort -n | tail -1)" ;;
  idle)
    SECS=${A:-120}; STEP=${B:-5}
    run_env "$EXE" --quiet-window > "$WORK/app.log" 2>&1 & APP_PID=$!
    sleep 15   # settle: first frame, font and glyph caches, background tasks
    kill -0 "$APP_PID" 2>/dev/null || { echo "app exited during settle:"; cat "$WORK/app.log"; exit 1; }
    c0=$(cpu_s "$APP_PID"); n=$((SECS / STEP)); R=""
    for i in $(seq 1 "$n"); do sleep "$STEP"; R="$R$(rss_kb "$APP_PID")"$'\n'; done
    c1=$(cpu_s "$APP_PID")
    echo "idle, ${SECS}s after a 15 s settle, process tree: $(echo "$R" | grep -c .) RSS samples; median RSS $(printf '%s' "$R" | median | awk '{printf "%.1f MB", $1/1024}')  max $(printf '%s' "$R" | sort -n | tail -1 | awk '{printf "%.1f MB", $1/1024}')"
    echo "idle CPU: $(echo "$c0 $c1 $SECS" | awk '{printf "%.2f%% of one core (%.2f cpu-s over %d s)", 100*($2-$1)/$3, $2-$1, $3}'); procs in tree: $(tree "$APP_PID" | wc -l | tr -d ' ')" ;;
  states)
    SECS=${A:-120}
    # The CLIs a person has, as the repo's fakes (never a real one): first on PATH under their real names.
    FAKES="$WORK/bin"; mkdir -p "$FAKES"; ROOT=$(cd "$(dirname "$0")/../.." && pwd)
    for c in claude codex gemini; do [ -x "$ROOT/tests/fixtures/fake-bins/fake-$c" ] && ln -s "$ROOT/tests/fixtures/fake-bins/fake-$c" "$FAKES/$c"; done
    echo '{"onboarded":true}' > "$P/data/ui-settings.json"
    env -i HOME="$WORK/home" PATH="$FAKES:/usr/bin:/bin" SEQUENCE_DEBUG_PROFILE="$P" SEQUENCE_DATA="$P/data" NOVA_CRASH_DIR="$P/crash" "$EXE" --quiet-window > "$WORK/app.log" 2>&1 & APP_PID=$!
    sleep 15
    kill -0 "$APP_PID" 2>/dev/null || { echo "app exited during settle:"; cat "$WORK/app.log"; exit 1; }
    counts() { # summed idle wakeups and context switches of the tree, from top's cumulative counters
      local w=0 c=0 p line
      for p in $(tree "$APP_PID"); do
        line=$(top -l 1 -pid "$p" -stats pid,idlew,csw 2>/dev/null | awk -v p="$p" '$1==p {gsub(/[^0-9 ]/,""); print $2, $3}')
        [ -n "$line" ] && { w=$((w + ${line% *})); c=$((c + ${line#* })); }
      done
      echo "$w $c"
    }
    js() { osascript -l JavaScript -e "ObjC.import('AppKit'); \$.NSRunningApplication.runningApplicationWithProcessIdentifier($APP_PID).$1" >/dev/null 2>&1; }
    for state in shown hidden shown_again; do
      case $state in
        hidden) js hide ;;
        shown_again) js unhide ;;
      esac
      sleep 5
      c0=$(cpu_s "$APP_PID"); k0=$(counts); sleep "$SECS"; c1=$(cpu_s "$APP_PID"); k1=$(counts)
      echo "state $state: $(echo "$c0 $c1 $SECS ${k0% *} ${k1% *} ${k0#* } ${k1#* }" | awk '{printf "cpu %.2f%% of one core, idle wakeups %.1f/s, context switches %.1f/s", 100*($2-$1)/$3, ($5-$4)/$3, ($7-$6)/$3}'), rss $(rss_kb "$APP_PID" | awk '{printf "%.1f MB", $1/1024}'), procs $(tree "$APP_PID" | wc -l | tr -d ' ')"
    done ;;
  *) echo "unknown mode $MODE" >&2; exit 64 ;;
esac
