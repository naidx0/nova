#!/bin/sh
# Puts Nova without a window on a Linux server or a spare computer, for the user who runs this and without a password:
#   curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install-server.sh | sh
# It fetches one file, checks its sum and starts it. Nova then puts itself into ~/.local. `nova off` takes it away again.
# NOVA_FROM names another folder to fetch from.
set -eu

# All of it is read before anything is done: half a script that arrived does nothing.
main() {
FROM="${NOVA_FROM:-https://github.com/naidx0/nova/releases/latest/download}"

fail() { printf 'Nova: %s\n' "$*" >&2; exit 1; }
fetch() {
  if command -v curl >/dev/null; then curl -fsSL "$1" -o "$2"
  elif command -v wget >/dev/null; then wget -q -O "$2" "$1"
  else fail "This needs curl or wget. Nothing was installed."
  fi
}

[ "$(uname -s)" = Linux ] || fail "This is for Linux. On a Mac: curl -fsSL $FROM/install.sh | sh"
[ "$(id -u)" != 0 ] || fail "Nova can't run as root, because agents could then change anything on this computer. Create a user for it, sign in as that user and run this command again."
case "$(uname -m)" in
  x86_64 | amd64) FILE=nova-linux-x86_64 ;;
  aarch64 | arm64) FILE=nova-linux-aarch64 ;;
  *) fail "Nova needs Linux on x86_64 or aarch64. This computer is $(uname -m)." ;;
esac
[ -d "${HOME:-}" ] || fail "This user has no home folder, so Nova can't be installed."

# Not in /tmp: some servers start no program from there.
room=$(mktemp -d "$HOME/.nova-install.XXXXXX")
trap 'rm -rf "$room"' EXIT
trap 'exit 1' INT TERM
echo "Downloading Nova"
fetch "$FROM/$FILE" "$room/nova" || fail "The download failed. Nothing was installed."
fetch "$FROM/SHA256SUMS" "$room/sums" || fail "Couldn't download the checksum. Nothing was installed."
want=$(awk -v name="$FILE" '$2 == name { print $1 }' "$room/sums")
have=$(sha256sum "$room/nova" | cut -d' ' -f1)
[ -n "$want" ] && [ "$want" = "$have" ] || fail "The downloaded file doesn't match the published one. Nothing was installed."
chmod 700 "$room/nova"
"$room/nova" version >/dev/null || fail "Nova can't run on this computer. Nothing was installed."
"$room/nova" start </dev/null
}
main
