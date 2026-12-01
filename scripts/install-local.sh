#!/bin/sh
# Install the Nova.app this Mac built (scripts/release-local.sh) and prove which Nova macOS will open:
#
#   sh scripts/install-local.sh [dir]     dir holds Nova-<triple>.zip and its .sha256 (default: dist-release/)
#
# scripts/install.sh does the install: the SHA-256 is checked before anything is unpacked, and ~/Applications/Nova.app is
# replaced only when its bundle id is app.sequence.next. Nothing here reads or writes ~/.sequence or ~/Library/Application
# Support/app.sequence.next. Then every other bundle Spotlight knows with that id is named, and the run fails (exit 3) when
# one is an .app macOS could open instead (Nov 27 2026: a stale ~/dev/firstrun-app/Nova.app opened in place of the new
# build). Last, it prints the commit the installed binary says it was built from (`sequence --version`).
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DIR=${1:-$ROOT/dist-release}
PREFIX=${SEQ_INSTALL_PREFIX:-$HOME/Applications}
MDFIND=${SEQ_MDFIND:-mdfind}
ID=app.sequence.next
[ -d "$DIR" ] || { echo "install-local: no $DIR (sh scripts/release-local.sh builds it)" >&2; exit 1; }
SEQ_BASE_URL="file://$(cd "$DIR" && pwd)" sh "$ROOT/scripts/install.sh" --prefix "$PREFIX"
app="$PREFIX/Nova.app"
real="$(cd "$PREFIX" && pwd -P)/Nova.app"
others=$("$MDFIND" "kMDItemCFBundleIdentifier == '$ID'" 2>/dev/null | grep -vxF -e "$app" -e "$real" || true)
stray=$(printf '%s\n' "$others" | grep '\.app$' || true)
notes=$(printf '%s\n' "$others" | grep -v '\.app$' | grep . || true)
[ -z "$notes" ] || printf 'install-local: also indexed with %s, not an .app (macOS will not open it):\n%s\n' "$ID" "$notes"
echo "install-local: $app is $("$app/Contents/MacOS/sequence" --version 2>/dev/null || echo "a build from before --version (commit unknown)")"
if [ -n "$stray" ]; then
  printf 'install-local: FAIL: other apps with the id %s, which macOS may open instead of %s:\n%s\nMove them to the Trash (builds, not data) and run this again.\n' "$ID" "$app" "$stray" >&2
  exit 3
fi
