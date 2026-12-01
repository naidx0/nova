#!/bin/sh
# Runs seqd's JSON subcommands against fixtures and fake binaries only (no real accounts or
# network) and saves each output as shots/core-<name>.txt. Render to PNG with
# `node scripts/render-captures.mjs`.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
SEQD=${SEQD:-$ROOT/target/release/seqd}
BINS=$ROOT/tests/fixtures/fake-bins
FIX=$ROOT/tests/fixtures
W=$(mktemp -d /tmp/seq-core-captures.XXXXXX)
OUT=$ROOT/shots
mkdir -p "$OUT"
cap() { name=$1; shift; { printf '$ %s\n' "$*" | sed "s|$ROOT|.|g; s|$W|\$TMP|g"; "$@" 2>&1; } | sed "s|$ROOT|.|g; s|$W|\$TMP|g" > "$OUT/core-$name.txt"; }

D="--data $W/data"
"$SEQD" accounts add claude Work $D >/dev/null
"$SEQD" accounts add claude Personal $D >/dev/null
"$SEQD" accounts add codex Work $D >/dev/null
touch "$W/data/accounts/acc_claude_work/.signed-in" "$W/data/accounts/acc_codex_work/.signed-in"
cp -r "$FIX/usage/claude/projects" "$W/data/accounts/acc_claude_work/"
cp -r "$FIX/usage/codex/sessions" "$W/data/accounts/acc_codex_work/"

cap accounts-list "$SEQD" accounts list $D
cap accounts-status "$SEQD" accounts status --bin-dir "$BINS" $D
cap accounts-env "$SEQD" accounts env acc_claude_personal $D
cap accounts-login "$SEQD" accounts login acc_codex_work $D
cap accounts-pin "$SEQD" accounts pin 42 acc_claude_work $D

N="--now 2026-10-21T16:45:00Z --tz America/Toronto"
cap usage-summary "$SEQD" usage summary --days 7 $N $D
cap usage-blocks "$SEQD" usage blocks --account acc_claude_work $N $D
cap usage-limits "$SEQD" usage limits $N $D

# CLI installs: an npm global claude shadowed by a native one, plus fake codex on PATH.
P=$W/clis
mkdir -p "$P/npm/lib/node_modules/@anthropic-ai/claude-code" "$P/npm/bin" "$P/home/.local/share/claude/versions" "$P/home/.local/bin" "$P/codexbin"
printf '2.1.290 (Claude Code)\n' > "$P/npm/lib/node_modules/@anthropic-ai/claude-code/VERSION"
printf '#!/bin/sh\ncat "$(dirname "$(readlink -f "$0")")/VERSION"\n' > "$P/npm/lib/node_modules/@anthropic-ai/claude-code/cli"
printf '#!/bin/sh\necho "2.1.296 (Claude Code)"\n' > "$P/home/.local/share/claude/versions/2.1.296"
chmod +x "$P/npm/lib/node_modules/@anthropic-ai/claude-code/cli" "$P/home/.local/share/claude/versions/2.1.296"
ln -s "$P/npm/lib/node_modules/@anthropic-ai/claude-code/cli" "$P/npm/bin/claude"
ln -s "$P/home/.local/share/claude/versions/2.1.296" "$P/home/.local/bin/claude"
ln -s "$BINS/fake-codex" "$P/codexbin/codex"
C="--path $P/home/.local/bin:$P/npm/bin:$P/codexbin:/usr/bin:/bin --registry http://npm --github http://gh --http-fixtures $FIX/http $D"
cap clis-scan "$SEQD" clis scan $C
cap clis-latest "$SEQD" clis latest $C
cap clis-plan "$SEQD" clis plan claude $C

cap delegation "$SEQD" demo delegation --bins "$BINS"
rm -rf "$W"
echo "captures in $OUT/core-*.txt"
