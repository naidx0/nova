#!/bin/sh
# Install seq-node and link this computer (a server, a VPS, a build box) to your Sequence, in one paste:
#
#   curl -fsSL <where this script is served>/install-node.sh | sh -s -- --join <code> --accept-notice
#
# The app's Devices page, Link a server, gives the whole line with a fresh code. This script:
#   1. picks the build for this OS and CPU (Linux: one static binary that runs on any distribution, glibc or musl;
#      macOS: Apple silicon or Intel), downloads it and checks its SHA-256 before it runs anything;
#   2. installs it to ~/.local/bin (or --prefix), no root needed;
#   3. links: with --join it uses the code from your laptop, then asks you to compare the pairing number and type yes
#      (over Nova's SSH link, fd 3 carries that answer after the number matches); without it, it prints a code to
#      enter on the laptop;
#   4. keeps it running: a systemd service (user, or system when run as root), a launchd agent on macOS, or, with
#      neither, a background process with its log in the data folder.
# Flags: --join <code>, --accept-notice, --work <folder> (default ~/sequence-work), --name <name> (default the host
# name), --prefix <dir>, --no-start (install only), --dry-run (say what it would do and stop).
# SEQ_NODE_BASE_URL overrides where the builds are fetched from (a mirror, or a test's local server).
set -eu

BASE="${SEQ_NODE_BASE_URL:-https://github.com/naidx0/nova/releases/latest/download}"
PREFIX="$HOME/.local/bin"
WORK="$HOME/sequence-work"
NAME="$(hostname 2>/dev/null || uname -n)"
JOIN=""
ACCEPT=""
START=1
DRY=0

say() { printf '%s\n' "$*"; }
fail() { printf 'seq-node install: %s\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
  case "$1" in
    --join) JOIN="${2:?--join needs a code}"; shift 2 ;;
    --accept-notice) ACCEPT="--accept-notice"; shift ;;
    --work) WORK="${2:?--work needs a folder}"; shift 2 ;;
    --name) NAME="${2:?--name needs a name}"; shift 2 ;;
    --prefix) PREFIX="${2:?--prefix needs a folder}"; shift 2 ;;
    --no-start) START=0; shift ;;
    --dry-run) DRY=1; shift ;;
    *) fail "unknown option $1" ;;
  esac
done

case "$(uname -s)" in
  Linux) os=unknown-linux-musl ;;
  Darwin) os=apple-darwin ;;
  *) fail "$(uname -s) is not supported yet (Linux and macOS are; on Windows, run it in WSL)" ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch=x86_64 ;;
  aarch64 | arm64) arch=aarch64 ;;
  *) fail "a $(uname -m) CPU is not supported yet (x86_64 and arm64 are)" ;;
esac
triple="$arch-$os"
asset="seq-node-$triple.tar.gz"

if command -v curl >/dev/null 2>&1; then
  fetch() { curl -fsSL --retry 3 -o "$2" "$1"; }
elif command -v wget >/dev/null 2>&1; then
  fetch() { wget -q -O "$2" "$1"; }
else
  fail "curl or wget is needed to download seq-node"
fi
if command -v sha256sum >/dev/null 2>&1; then
  sha() { sha256sum "$1" | cut -d' ' -f1; }
elif command -v shasum >/dev/null 2>&1; then
  sha() { shasum -a 256 "$1" | cut -d' ' -f1; }
else
  fail "sha256sum or shasum is needed to check the download"
fi

if command -v systemctl >/dev/null 2>&1 && [ -d /run/systemd/system ]; then
  if [ "$(id -u)" = 0 ]; then keep=systemd-system; else keep=systemd-user; fi
elif [ "$os" = apple-darwin ]; then
  keep=launchd
else
  keep=background
fi

say "seq-node for $triple from $BASE"
if [ "$START" = 1 ]; then
  say "  install to $PREFIX/seq-node, work folder $WORK, name $NAME, kept running by $keep"
else
  say "  install to $PREFIX/seq-node only; not started (--no-start), so no work folder and nothing kept running"
fi
[ "$DRY" = 1 ] && exit 0

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT INT TERM
fetch "$BASE/$asset" "$tmp/$asset" || fail "could not download $BASE/$asset"
fetch "$BASE/$asset.sha256" "$tmp/$asset.sha256" || fail "could not download its checksum"
want="$(cut -d' ' -f1 <"$tmp/$asset.sha256")"
got="$(sha "$tmp/$asset")"
[ -n "$want" ] && [ "$want" = "$got" ] || fail "the download does not match its checksum; nothing was installed"
tar -xzf "$tmp/$asset" -C "$tmp"
mkdir -p "$PREFIX"
install -m 0755 "$tmp/seq-node-$triple/seq-node" "$PREFIX/seq-node"
say "Installed $PREFIX/seq-node"
"$PREFIX/seq-node" --version >/dev/null 2>&1 || fail "the installed seq-node does not run on this computer"
[ "$START" = 1 ] || exit 0
mkdir -p "$WORK"

args="--work $WORK --name $NAME $ACCEPT"
# Link first, before the service starts. A terminal takes the typed yes; Nova's SSH link passes fd 3 through the
# download pipe and writes yes only after the server prints the pairing number the laptop is holding.
set -- --work "$WORK" --name "$NAME"
[ -n "$ACCEPT" ] && set -- "$@" --accept-notice
[ -n "$JOIN" ] && set -- "$@" --join "$JOIN"
if (: </dev/tty) 2>/dev/null; then
  "$PREFIX/seq-node" "$@" --until-linked </dev/tty || fail "not linked"
elif (: <&3) 2>/dev/null; then
  "$PREFIX/seq-node" "$@" --until-linked <&3 || fail "not linked"
else
  fail "no terminal or SSH pairing input to type the yes in: run this in an interactive shell"
fi

case "$keep" in
  systemd-user | systemd-system)
    if [ "$keep" = systemd-system ]; then
      unit=/etc/systemd/system/seq-node.service; ctl="systemctl"; want_by=multi-user.target
    else
      unit="$HOME/.config/systemd/user/seq-node.service"; ctl="systemctl --user"; want_by=default.target
    fi
    mkdir -p "$(dirname "$unit")"
    cat >"$unit" <<EOF
[Unit]
Description=Sequence linked environment (seq-node)
After=network-online.target

[Service]
ExecStart=$PREFIX/seq-node $args
Restart=on-failure

[Install]
WantedBy=$want_by
EOF
    $ctl daemon-reload && $ctl enable --now seq-node.service
    [ "$keep" = systemd-user ] && command -v loginctl >/dev/null 2>&1 && loginctl enable-linger "$(id -un)" 2>/dev/null || true
    say "seq-node runs as a $keep service: $ctl status seq-node"
    ;;
  launchd)
    plist="$HOME/Library/LaunchAgents/dev.sequence.node.plist"
    mkdir -p "$(dirname "$plist")"
    cat >"$plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>Label</key><string>dev.sequence.node</string>
<key>ProgramArguments</key><array><string>$PREFIX/seq-node</string><string>--work</string><string>$WORK</string><string>--name</string><string>$NAME</string><string>--accept-notice</string></array>
<key>RunAtLoad</key><true/><key>KeepAlive</key><true/>
</dict></plist>
EOF
    launchctl bootout "gui/$(id -u)/dev.sequence.node" 2>/dev/null || true
    launchctl bootstrap "gui/$(id -u)" "$plist"
    say "seq-node runs as a launchd agent: launchctl print gui/$(id -u)/dev.sequence.node"
    ;;
  background)
    log="$WORK/.seq-node.log"
    # shellcheck disable=SC2086
    nohup "$PREFIX/seq-node" $args >"$log" 2>&1 </dev/null &
    say "seq-node runs in the background (no systemd here), log in $log. Start it again after a reboot with:"
    say "  nohup $PREFIX/seq-node $args >$log 2>&1 &"
    ;;
esac
