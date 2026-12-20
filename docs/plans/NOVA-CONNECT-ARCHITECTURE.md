<!-- audience: public -->
# Nova Connect: Architecture, Real Configuration & Cafe-Ready Multi-Device Sync

> **Purpose:** One straightforward, code-grounded architectural reference for **Nova Connect** — how a single person's computers (e.g., home Windows PC + MacBook at a cafe) and a team's computers discover, pair, sync, and run agents together with zero central cloud storage.

---

## 1. Core Thesis

Nova Connect is **local-first, end-to-end sealed peer-to-peer compute and state sync**:
- **Direct when close:** On the same Wi-Fi/LAN, `iroh-mdns` connects machines directly at 1 to 2 ms.
- **Hole-punched across the internet:** From a cafe or hotel, Iroh punches a direct UDP QUIC path through NAT routers.
- **Relay fallback over HTTPS/TLS 1.3:** When a cafe firewall blocks UDP or uses symmetric NAT, traffic falls back automatically through relays (`Relays::Public` by default, or `Relays::Custom` for a self-hosted relay). Every payload is already end-to-end sealed above Iroh, so relays only ever move opaque ciphertext.
- **Vendor ToS safe (zero token copying):** Nova never copies CLI tokens or credential files between machines (`crates/seq-guards/tests/no_token_reads.rs`). Each computer runs its own locally signed-in CLIs (`claude`, `codex`, ACP agents) and advertises what it can run via `MachineCapabilities`.

---

## 2. Real Crate & Configuration Map (What Exists Today)

| Layer | Crate / File | Real Default & Behavior |
|---|---|---|
| **Transport & NAT traversal** | `crates/seq-peer/src/iroh.rs` | `IrohOptions::default()` sets `relays: Relays::Public` (`RelayMode::Default`), `lan_discovery: true`, `dns_discovery: true`, `redial_min: 500 ms` with backoff `500 ms -> 2 s -> 5 s -> 15 s`. |
| **LAN mDNS feature** | `crates/seq-shell/Cargo.toml` | `peers` feature enables `seq-peer/iroh` and `seq-peer/iroh-mdns` (app process only; `seqd` stays zero-network). |
| **Durable offline outbox** | `crates/seq-peer/src/queue.rs`, `crates/seq-shell/src/peers/iroh_net.rs` | Profile-scoped `outbox_dir: Some(...)` with pending-first FIFO flush across reconnects and `LinkEvent::PeerDegraded(KeyId)` status. |
| **Signed remote Pilot wire** | `crates/seq-peer/src/pilot.rs`, `crates/seq-shell/src/peers/{devices,machine,runner}.rs` | `SignedPilotEnvelope` (ed25519) carried symmetrically on both `hosted` and `member` paths; guest approvals fail closed (`docs/formal/RemotePilot.tla`). |
| **Device discovery** | `crates/seq-shell/src/peers/github_link.rs`, `crates/seq-id/` | Private GitHub Gist pointer with HTTP `ETag` / `If-Match` + `412` conflict retry; optional self-hosted `seq-idd` coordination registry (never stores data). |
| **Relay modes** | `crates/seq-peer/src/iroh.rs`, `crates/seq-relay/` | `Relays::Public` (works anywhere out of the box), `Relays::Custom(vec!["https://..."])` (team/self-hosted `iroh-relay`), or `Relays::Off` (LAN + known endpoints only). |
| **Memory & corpus sync** | `crates/seq-sync/`, `crates/seq-corpus-net/`, `crates/core/src/memlayers/oplog.rs` | Memory op-log syncs between a person's own computers; `auto_thread_backfill(false)` prevents linking a device from dumping read-only copies of every thread onto the other machine. |
| **Machine capabilities** | `crates/seq-clis/src/capabilities.rs` | Cached 30 s probe publishing `installed_providers`, `acp_agents`, `known_repos`, `os`, `arch`, `ram_free_mb`, `ram_total_mb`. |

---

## 3. The Cafe Scenario (MacBook at a Cafe <-> Home Windows PC)

How Nova Connect behaves when your primary workspace, repos, and heavy hardware sit on your home Windows PC and you open Nova on your MacBook at a cafe:

```mermaid
flowchart LR
    Mac["MacBook at Cafe (Nova UI + Local CLI)"] -->|"1. Direct QUIC (UDP hole-punch)"| PC["Home Windows PC (Repos + Worktrees + CLIs)"]
    Mac -.->|"2. Fallback: TLS 1.3 Ciphertext"| Relay["n0 Public Relay or Custom seq-relay"]
    Relay -.->|"Opaque Ciphertext Only"| PC
    Mac ---|"Endpoint Lookup (ETag / 412)"| Gist["Private GitHub Gist / DNS Discovery"]
    PC ---|"Endpoint Publish (ETag / 412)"| Gist
```

### What Works Today Out of the Box
1. **Zero-config connectivity through cafe Wi-Fi:** `Relays::Public` + `dns_discovery: true` handles double-NAT and blocked UDP automatically over port 443 TLS 1.3. If both machines also run Tailscale, Iroh prefers the direct low-latency route.
2. **End-to-end privacy:** Cafe Wi-Fi and relays only see machine keys, IPs, and packet timing — never prompts, code, repo names, or files.
3. **Offline survival:** Walking from home to the cafe or hitting a Wi-Fi blip never drops queued messages; `outbox_dir` persists frames locally and flushes FIFO on reconnect.
4. **No sidebar spam & no fake device Pilots:** Linking your Mac and PC syncs memory and shared rooms without inventing fake `Windows-PC` Pilots or flooding your Mac sidebar with stale read-only copies.

### Real-World Prerequisites & Remaining Work to Match T3 Connect
1. **Home PC power state:** Your home Windows PC must stay awake (disable sleep on AC power or run a headless always-on Linux/Mac mini box) with Nova's peer runtime running. If the PC sleeps, your Mac stays responsive locally and queues outbound work in its outbox until the PC wakes.
2. **Remote Coding Thread Streaming (Next Wiring Milestone):** Today, signed remote Pilot runs, shared rooms, and memory sync work end-to-end. Wiring **full remote coding thread control** (live turn streaming, remote worktree `Changes` / `Files` / `Terminal`, and **QUIC-tunneled `localhost` preview** so clicking `localhost:4310` on your Mac opens the dev server running on your home PC) completes T3-Connect parity.
3. **Receiver-Side `AckHead` (`RoomSync.tla` G3):** Pop outbox frames only after receiver `AckHead` confirmation instead of local `write_all`, guaranteeing zero loss across abrupt half-closed cafe Wi-Fi drops.
4. **OS Network-Change Wake-Up:** Hook macOS/Windows interface-change notifications into `IrohNode` so waking from sleep at a cafe probes peers in `< 1 s` instead of waiting on a backoff timer.

---

## 4. Ten-Second Pairing UX (Three Paths, Zero IP Config)

Inside **Settings -> Computers & Mesh** (following the Typeform one-question-at-a-time onboarding pattern):

1. **Same Wi-Fi / LAN (AirDrop Style, 1 Click):**
   - `iroh-mdns` surfaces nearby Nova instances automatically (`Nearby: studio-pc  LAN 2 ms`).
   - Click **Pair** -> both machines display the same **6-digit verification code** derived from the ed25519 handshake transcript -> click **Confirm** -> linked.
2. **Your Own Remote Machine / Headless VPS (5 Seconds):**
   - **With GitHub linked:** Nova detects your other computer via your private Gist pointer (`github_link.rs`) and prompts `Link studio-pc?` -> 1 click.
   - **Headless Linux / VPS (`linux-01`):** Displays one copyable command (`nova pair <short-ticket>`) -> paste over SSH -> Mesh Graph lights up with transport, latency, installed CLIs, free RAM, and slot count.
3. **Teammate's Computer (Room-Scoped Invite):**
   - Inside a Channel or Workspace, click `+ Add person` -> share 1-time invite code -> teammate joins **only** that workspace/channel under fail-closed guest permissions.

---

## 5. Daily Multi-Device UX Rules

- **Pick Compute Like a Branch:** On New Thread (`[repo]  [computer]  [New worktree]`), choose a specific machine (`This Mac`, `Mac mini  LAN 2 ms  1/3`, `linux-01  QUIC 18 ms  0/4`) or **`Auto`**, which picks the best online machine matching `MachineCapabilities` (has repo + has selected CLI + lowest slot load + free RAM).
- **1-Click Thread Handoff:** Clicking the machine row in Overview offers **Move to This Mac** or **Move to studio-pc**, syncing branch state and room context over the durable outbox.
- **Calm Connectivity States:** Never interrupt typing with connection-lost modals. Show a quiet inline `Reconnecting` state while the durable outbox absorbs work and flushes automatically when the link recovers.
