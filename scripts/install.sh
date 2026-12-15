#!/bin/sh
# Install Nova on a Mac, in one paste:
#
#   curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install.sh | sh
#
# It needs an Apple silicon Mac (Intel Macs are not supported), downloads Nova-<triple>.zip and its checksum, checks
# the SHA-256 before anything is unpacked, puts Nova.app in ~/Applications (or --prefix) and opens it. An app already
# there (or the old SequenceNova.app) is replaced only when it is Nova. The app is signed ad hoc, not with a Developer
# ID (docs/SIGNING.md); its quarantine flag is cleared, so it opens with a double-click or `open`. A first install opens on
# the first-run screens; your data stays where it is unless you ask for --fresh.
#
# Flags (after `sh -s --` when piped): --prefix <dir>, --dry-run (say what it would do and stop), --no-open,
#   --fresh   also remove Nova's own data (chats, settings, its ~/.sequence folder) first; it lists exactly what it
#             removes and asks once (--yes answers for you)
# SEQ_BASE_URL overrides where the builds are fetched from (a mirror, or a test's local folder as file://).
# NOVA_VERSION (0.3.0 or v0.3.0) installs that release instead of the latest; NOVA_INSTALL_DIR is the default --prefix.
# seqd, Nova's command line, is linked into ~/.local/bin; a seqd there that is not a link is left alone.
set -eu

BASE="${SEQ_BASE_URL:-https://github.com/naidx0/nova/releases/latest/download}"
PREFIX="${NOVA_INSTALL_DIR:-$HOME/Applications}"
BIN="$HOME/.local/bin"
DRY=0
FRESH=0
YES=0
OPEN=1
APP="Nova.app"
ID=app.sequence.next

say() { printf '%s\n' "$*"; }
fail() { printf 'Nova install: %s\n' "$*" >&2; exit 1; }

if [ -n "${NOVA_VERSION:-}" ] && [ -z "${SEQ_BASE_URL:-}" ]; then
  v="${NOVA_VERSION#v}"
  printf '%s\n' "$v" | grep -Eq '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$' || fail "NOVA_VERSION must be a release such as 0.3.0, not $NOVA_VERSION"
  BASE="https://github.com/naidx0/nova/releases/download/v$v"
fi

while [ $# -gt 0 ]; do
  case "$1" in
    --prefix) PREFIX="${2:?--prefix needs a folder}"; shift 2 ;;
    --dry-run) DRY=1; shift ;;
    --fresh) FRESH=1; shift ;;
    --yes) YES=1; shift ;;
    --no-open) OPEN=0; shift ;;
    *) fail "unknown option $1" ;;
  esac
done

[ "$(uname -s)" = Darwin ] || fail "this installs the Mac app; for a server use install-node.sh"
# Rosetta reports x86_64 to a translated shell, so ask the hardware, not uname.
[ "$(sysctl -n hw.optional.arm64 2>/dev/null || echo 0)" = 1 ] || fail "Nova needs a Mac with Apple silicon (M1 or later)"
triple=aarch64-apple-darwin
asset="Nova-$triple.zip"

# Nova's data and nothing else: the app's store, seqd's folder, and what macOS keeps under the app's id.
data_paths() {
  for p in "$HOME/Library/Application Support/$ID" "$HOME/.sequence" "$HOME/Library/Caches/$ID" \
    "$HOME/Library/Preferences/$ID.plist" "$HOME/Library/Saved Application State/$ID.savedState" "$HOME/Library/WebKit/$ID"; do
    [ -e "$p" ] && printf '%s\n' "$p"
  done
  return 0
}

if [ "$DRY" = 1 ]; then
  say "would download $BASE/$asset and its checksum, check it, install $PREFIX/$APP and link seqd into $BIN"
  if [ "$FRESH" = 1 ]; then
    found="$(data_paths)"
    if [ -n "$found" ]; then say "would remove:"; printf '%s\n' "$found" | sed 's/^/  /'; else say "no Nova data to remove"; fi
  fi
  exit 0
fi

if [ "$FRESH" = 1 ]; then
  found="$(data_paths)"
  if [ -n "$found" ]; then
    say "--fresh removes Nova's data, and nothing else:"
    printf '%s\n' "$found" | sed 's/^/  /'
    if [ "$YES" != 1 ]; then
      # Piped into sh, stdin is this script: ask the terminal.
      answer=""
      if { : </dev/tty; } 2>/dev/null; then printf 'Remove these? [y/N] ' >/dev/tty; read -r answer </dev/tty || answer=""; fi
      case "$answer" in y|Y|yes|Yes) ;; *) fail "nothing was removed or installed (answer y, or pass --yes)" ;; esac
    fi
    printf '%s\n' "$found" | while IFS= read -r p; do rm -rf "$p"; done
    say "Removed Nova's data"
  fi
fi

command -v curl >/dev/null 2>&1 || fail "curl is needed to download"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/seq-install.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT INT TERM
say "Downloading $asset"
curl -fsSL "$BASE/$asset" -o "$tmp/$asset" || fail "could not download $BASE/$asset"
curl -fsSL "$BASE/$asset.sha256" -o "$tmp/$asset.sha256" || fail "could not download its checksum"
want="$(cut -d' ' -f1 <"$tmp/$asset.sha256")"
got="$(shasum -a 256 "$tmp/$asset" | cut -d' ' -f1)"
[ -n "$want" ] && [ "$want" = "$got" ] || fail "the download does not match its checksum; nothing was installed"

ditto -x -k "$tmp/$asset" "$tmp/unpacked" || fail "could not unpack $asset"
new="$tmp/unpacked/$APP"
[ -x "$new/Contents/MacOS/sequence" ] && [ -x "$new/Contents/MacOS/seqd" ] || fail "the download is not a whole $APP"

mkdir -p "$PREFIX"
if [ -e "$PREFIX/$APP" ]; then
  id="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$PREFIX/$APP/Contents/Info.plist" 2>/dev/null || true)"
  [ "$id" = "$ID" ] || fail "$PREFIX/$APP is not Nova; move it first"
  rm -rf "$PREFIX/$APP"
fi
mv "$new" "$PREFIX/$APP"
# A zip a browser fetched, then handed to SEQ_BASE_URL, keeps its quarantine flag: clear it so Gatekeeper does not ask.
xattr -dr com.apple.quarantine "$PREFIX/$APP" 2>/dev/null || true
# The app was SequenceNova.app before Nov 21 2026: retire that copy, only when it is ours (same id), so one Nova is left.
old="$PREFIX/SequenceNova.app"
if [ -e "$old" ] && [ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$old/Contents/Info.plist" 2>/dev/null || true)" = "$ID" ]; then
  rm -rf "$old" && say "Removed the old copy at $old (your data stays where it was)"
fi
say "Installed $PREFIX/$APP"
if [ -e "$BIN/seqd" ] && [ ! -L "$BIN/seqd" ]; then
  say "Kept your own $BIN/seqd"
elif mkdir -p "$BIN" && ln -sf "$PREFIX/$APP/Contents/MacOS/seqd" "$BIN/seqd"; then
  case ":$PATH:" in *":$BIN:"*) say "Linked seqd into $BIN" ;; *) say "Linked seqd into $BIN (add it to your PATH to run seqd)" ;; esac
else
  say "Could not link seqd into $BIN; it is at $PREFIX/$APP/Contents/MacOS/seqd"
fi
if [ "$OPEN" = 1 ]; then
  open "$PREFIX/$APP" || say "Open it: open \"$PREFIX/$APP\""
else
  say "Open it: open \"$PREFIX/$APP\""
fi
