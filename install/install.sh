#!/bin/sh
# Installs Nova on a Mac with Apple silicon, for you alone and without a password:
#   curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install.sh | sh
# It fetches one file, checks its sum, puts Nova.app into your Applications and opens it. Nothing else is changed.
# NOVA_FROM names another folder to fetch from, NOVA_INTO another one to install to, NOVA_QUIET=1 does not open it.
set -eu

# All of it is read before anything is done: half a script that arrived does nothing.
main() {
FROM="${NOVA_FROM:-https://github.com/naidx0/nova/releases/latest/download}"
ID=app.trysequence.nova
FILE=Nova-mac.zip

fail() { printf 'Nova: %s\n' "$*" >&2; exit 1; }
id_of() { /usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$1/Contents/Info.plist" 2>/dev/null || true; }

[ "$(uname -s)" = Darwin ] || fail "This is for a Mac. On Windows, in PowerShell: irm $FROM/install.ps1 | iex. On a Linux server: curl -fsSL $FROM/install-server.sh | sh"
# A translated shell calls itself x86_64, so the hardware is asked.
[ "$(sysctl -n hw.optional.arm64 2>/dev/null || echo 0)" = 1 ] || fail "Nova needs a Mac with Apple silicon (M1 or later)."
[ "$(sw_vers -productVersion | cut -d. -f1)" -ge 13 ] || fail "Nova needs macOS 13 or later."

# Another program is called Nova, too. That one stays, and so does whatever else lies there.
if [ -n "${NOVA_INTO:-}" ]; then
  into=$NOVA_INTO
elif [ -w /Applications ] && { [ ! -e /Applications/Nova.app ] || [ "$(id_of /Applications/Nova.app)" = "$ID" ]; }; then
  into=/Applications
else
  into=$HOME/Applications
fi
app=$into/Nova.app
there=
if [ -e "$app" ]; then
  there=$(id_of "$app")
  # app.sequence.next is the Nova before this one.
  case "$there" in "$ID" | app.sequence.next) ;; *) fail "$app is a different app. Move it, or choose another folder: NOVA_INTO=<folder>" ;; esac
fi

room=$(mktemp -d "${TMPDIR:-/tmp}/nova-install.XXXXXX")
trap 'rm -rf "$room"' EXIT
trap 'exit 1' INT TERM
echo "Downloading Nova"
curl -fL --progress-bar "$FROM/$FILE" -o "$room/$FILE" || fail "The download failed. Nothing was installed."
curl -fsSL "$FROM/SHA256SUMS" -o "$room/sums" || fail "Couldn't download the checksum. Nothing was installed."
want=$(awk -v name="$FILE" '$2 == name { print $1 }' "$room/sums")
have=$(shasum -a 256 "$room/$FILE" | cut -d' ' -f1)
[ -n "$want" ] && [ "$want" = "$have" ] || fail "The downloaded file doesn't match the published one. Nothing was installed."

ditto -x -k "$room/$FILE" "$room/new" || fail "Couldn't unpack the file. Nothing was installed."
[ "$(id_of "$room/new/Nova.app")" = "$ID" ] || fail "The file doesn't contain Nova. Nothing was installed."
codesign --verify --deep --strict "$room/new/Nova.app" 2>/dev/null || fail "The file is damaged. Nothing was installed."

mkdir -p "$into"
# The one before goes only when the new one is there.
[ -z "$there" ] || mv "$app" "$room/before"
if ! mv "$room/new/Nova.app" "$app"; then
  [ -z "$there" ] || mv "$room/before" "$app"
  fail "Couldn't install Nova in $into."
fi
echo "Nova is installed in $into"
[ "${NOVA_QUIET:-}" = 1 ] || open "$app"
}
main
