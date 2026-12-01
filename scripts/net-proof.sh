#!/bin/sh
# Proves the peer loop between two separate IP networks (Linux, root, iproute2): a friend code, the maker's one yes, a chat
# invitation and a framed prompt, over iroh with relays off. The maker and the joiner are two processes in two network
# namespaces, joined only through a third namespace that routes between their subnets (no shared loopback, no shared
# interface). Optional: NAT=1 makes the router masquerade the maker, so it has to be reached the way a home PC is.
#   sh scripts/net-proof.sh            (builds the example first)
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cargo build -q -p seq-peer --features iroh --example net_proof
BIN=$ROOT/target/debug/examples/net_proof
DIR=$(mktemp -d /tmp/seq-net-proof.XXXXXX)
S=$$
A=sqA$S; R=sqR$S; B=sqB$S
cleanup() { ip netns del "$A" 2>/dev/null || true; ip netns del "$R" 2>/dev/null || true; ip netns del "$B" 2>/dev/null || true; rm -rf "$DIR"; }
trap cleanup EXIT INT TERM
ip netns add "$A"; ip netns add "$R"; ip netns add "$B"
ip link add vA type veth peer name vAr; ip link set vA netns "$A"; ip link set vAr netns "$R"
ip link add vB type veth peer name vBr; ip link set vB netns "$B"; ip link set vBr netns "$R"
ip -n "$A" addr add 10.10.1.2/24 dev vA; ip -n "$A" link set vA up; ip -n "$A" link set lo up
ip -n "$B" addr add 10.10.2.2/24 dev vB; ip -n "$B" link set vB up; ip -n "$B" link set lo up
ip -n "$R" addr add 10.10.1.1/24 dev vAr; ip -n "$R" addr add 10.10.2.1/24 dev vBr
ip -n "$R" link set vAr up; ip -n "$R" link set vBr up; ip -n "$R" link set lo up
ip netns exec "$R" sysctl -qw net.ipv4.ip_forward=1
ip -n "$A" route add default via 10.10.1.1
ip -n "$B" route add default via 10.10.2.1
ip netns exec "$A" ping -c1 -W2 10.10.2.2 >/dev/null || { echo "the two networks do not reach each other"; exit 1; }
echo "networks: maker 10.10.1.2 and joiner 10.10.2.2, routed through a third namespace"
ip netns exec "$A" "$BIN" maker 10.10.1.2 "$DIR" > "$DIR.maker.log" 2>&1 &
MP=$!
ip netns exec "$B" "$BIN" joiner 10.10.2.2 "$DIR" > "$DIR.joiner.log" 2>&1 &
JP=$!
rc=0
wait "$JP" || rc=1
wait "$MP" || rc=1
cat "$DIR.maker.log" "$DIR.joiner.log"
rm -f "$DIR.maker.log" "$DIR.joiner.log"
[ $rc -eq 0 ] && echo "network proof passed" || echo "network proof FAILED"
exit $rc
