#!/bin/bash
# Run the production Swift desk and Rust ABI against a fresh local host. No simulator required.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked -p nova-phone --lib
cargo build --locked -p nova-road --features relay-test --example phone
target="${CARGO_TARGET_DIR:-target}/debug"
work=$(mktemp -d /tmp/nova-walk.XXXXXXXX)
cleanup() {
  if [[ -n "${host:-}" ]]; then
    if [[ -n "${control:-}" ]]; then
      curl --noproxy '*' --max-time 5 -fsS -X POST "$control/quit" >/dev/null || kill "$host" 2>/dev/null || true
    else
      kill "$host" 2>/dev/null || true
    fi
    wait "$host" || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT
flags=()
if [[ $(uname -s) == Darwin ]]; then
  flags=(-framework Security -framework SystemConfiguration -framework Network -lc++)
else
  flags=(-ldl -lpthread -lm)
fi
swiftc -swift-version 6 -parse-as-library -module-cache-path "$work/cache" \
  -I crates/nova-phone/include phone/App/Desk/*.swift phone/App/{Core,Invitation}.swift \
  phone/HostWalk/HostWalk.swift "$target/libnova_phone.a" "${flags[@]}" -o "$work/walk"
export TMPDIR="$work"
"$target/examples/phone" >"$work/control" &
host=$!
for _ in {1..200}; do
  [[ -s "$work/control" ]] && break
  kill -0 "$host"
  sleep .2
done
read -r control < "$work/control"
[[ "$control" =~ ^http://127\.0\.0\.1:[0-9]+$ ]]
"$work/walk" "$control"
