# Run your own relay for your friends

Nova connects machines directly. A relay is only needed to meet, and to carry traffic when a direct path is impossible
(two strict firewalls). By default Nova uses n0's free public relays. Those are rate-limited, and a team that wants its
own path, or a network that blocks n0, can run the stock `iroh-relay` program on any small server and list it in
Settings. Nova needs no extra build for this: `Relays::Custom` takes up to 7 `https://` addresses
(`crates/seq-peer/src/iroh.rs`), and with a custom list n0's relays are not used at all.

The relay is blind: traffic through it is end-to-end encrypted to the two machines' keys, so the host sees which keys
talk and how much, never what is said.

## Install

Use the same version as Nova's `iroh` (1.4.1 on Nov 19 2026, see `Cargo.lock`):

```
cargo install iroh-relay@1.4.1 --locked --features server
```

## Configure (`relay.toml`)

For a server with a public DNS name, the relay fetches its own certificate from Let's Encrypt:

```toml
enable_relay = true
http_bind_addr = "[::]:80"           # Let's Encrypt's challenge, and the plain-HTTP captive-portal check
enable_quic_addr_discovery = true    # lets machines learn their public address (UDP 7842)

[tls]
cert_mode = "LetsEncrypt"
hostname = "relay.example.com"
contact = "you@example.com"          # Let's Encrypt asks for one
prod_tls = true
cert_dir = "/var/lib/iroh-relay"
```

Open TCP 80, TCP 443 and UDP 7842, then run `iroh-relay --config-path relay.toml` (under systemd or similar). For a
certificate you already have, use `cert_mode = "Manual"` with `cert_dir` holding `default.crt` and `default.key` (an
RSA key; an EC key that LibreSSL wrote was refused).

## Use it

Both sides need at least one relay in common to meet; direct paths are still tried first.

- A server with no window: `seq-node --relays https://relay.example.com ...` (a comma-separated list).
- The app: the back-end command `peers_settings` with `relays: { "custom": ["https://relay.example.com"] }`. A field
  for it in Settings is the frontend's.

## What proves it

- `crates/seq-shell/tests/two_computers.rs` `relay_only_path_converges`: two node processes with only a custom relay
  (iroh's test relay) and no direct addresses link and sync both ways.
- By hand, Nov 19 2026 (Mac): the stock `iroh-relay` 1.4.1 binary with a Manual self-signed certificate on
  `https://localhost:3443` (the nodes trusted it through their test-only skip-verify switch). Two node processes of the
  `two_computers` test binary, built from main 2c7428a7e, ran the `two-computers-check.mjs` steps with `SEQ_TWO_PC_RELAYS` set to that address, relay-only. All 5 steps passed on both sides in 4 of 5 runs. The
  first run after a fresh start timed out on sync, and the next 3 were clean. The same driver with public relays
  passed all 5 steps on both sides as a control.
