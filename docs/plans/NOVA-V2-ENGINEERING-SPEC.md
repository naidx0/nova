# Nova v2: Agent Engineering Specification & Build Directions

> **Branch:** `vision/nova-rearchitecture`
> **Companion Plans:** [`NOVA-V2-MASTER-PLAN.md`](./NOVA-V2-MASTER-PLAN.md) | [`NOVA-V2-UI-BRIEF.md`](./NOVA-V2-UI-BRIEF.md) | [`docs/design/v2/GUIDE.md`](../design/v2/GUIDE.md)
> **Purpose:** Turn Nova v2's ambitious vision into **exact, zero-ambiguity engineering directions** that autonomous coding agents execute slice by slice with TDD discipline, strict layer separation, and mechanical verification gates.

---

## 0. Non-Negotiable Agent Execution Contract

Every agent working on Nova v2 MUST follow these rules without exception:

1. **PStack / TDD Discipline:** Every fix or capability starts with a failing test (`cargo nextest run`), then the minimal root-cause implementation, then proof. Never weaken, skip, or `#[ignore]` an existing test.
2. **Contract First:** Any change to backend JSON shapes, command names, or event topics MUST update `docs/CORE-API.md` and `docs/redesign/SHELL-API.md` in the **same commit**.
3. **Hard Crate Boundaries & Budgets:**
   - `crates/core` stays 100% free of GPUI, `seq-shell`, and networking (`seq-peer` / `iroh` NEVER enter `crates/core`).
   - `seqd` (`crates/daemon`) MUST stay **under 6 MiB** (`node scripts/check-footprint.mjs`) with **zero network code** (`crates/seq-guards/tests/guards.rs`).
   - Idle app memory stays **under 70 MB**; sidebar rebuild stays **under 1 ms**.
4. **Vendor ToS & Security:** Agents attach ONLY by spawning vendor CLIs via `crates/seq-providers`. Never read, parse, copy, or transmit CLI credential files or tokens (`tos_lint.rs`, `no_token_reads.rs`). Approvals and guest actions always **fail closed**.
5. **Formatting & Copy Guards:**
   - Run `cargo fmt --all -- --check` for `crates/`. **NEVER run `cargo fmt` under `native/`** (hand-formatted; source-reading tests break).
   - **NEVER write `U+00B7` (middle dot)** anywhere in code, docs, HTML, or UI copy (`no_middle_dot.rs`). Separators render as spatial gaps.
   - Fake binaries (`tests/fixtures/fake-bins/`) only in tests and `verify-nova` runs; never touch real `HOME`, real accounts, or outside networks.

---

## 1. ACP & Agent CLI Integration Rules (`crates/seq-providers` + `crates/seq-clis`)

Nova's superpower is unifying every coding agent CLI you already pay for under **one deterministic `Session` trait** (`crates/seq-providers/src/lib.rs`):

| Transport (`seq_providers::Transport`) | Driver File | Protocol & Sign-In | Permission Modes (Exact Provider Truth) |
|---|---|---|---|
| `ClaudeStreamJson` | `crates/seq-providers/src/claude.rs` | `claude` stream-json + `control_request{subtype:"initialize"}` | `Ask`, `Accept edits`, `Plan`, `Auto`, `Bypass` (worktree-only) |
| `CodexAppServer` | `crates/seq-providers/src/codex.rs` | `codex` app-server (`thread/start`, `turn/steer`, `account/read`) | `Read only`, `Ask`, `Auto`, `Full access` (worktree-only) |
| `PiRpc` | `crates/seq-providers/src/pi.rs` | Pi RPC protocol | Provider-native modes mapped via `SessionSpec` |
| `Acp` | `crates/seq-providers/src/acp.rs` | `agent-client-protocol` v1 (`InitializeRequest`, `NewSessionRequest`, `LoadSessionRequest`, `PromptRequest`, `ForkSessionRequest`, `RequestPermissionRequest`) for Gemini CLI (`--experimental-acp`), OpenCode (`acp`), Antigravity (`agy acp`), and custom/registry ACP binaries | Nova approval policy (`Ask`, `Accept edits`, `Full access` worktree-only) enforced in `acp.rs` permission handler |

### Strict Provider Consistency Rules for Agents
1. **Single `SessionSpec` Entry Point:** Every local, delegated, or remote run constructs a `SessionSpec` with explicit `program`, `cwd`, `account`, `resume`, `settings`, `asks`, `setup_tools`, `codes_elsewhere`, `where_block` (ACP), and `instructions`. Never spawn a provider binary outside `seq_providers::proc`.
2. **Provider-Owned Permission Modes (Round 9 Composer Rule):** Not built yet (plan-gap: Phase 4, Composer shows the provider permission modes, MISSING). The v2 composer does not list the active provider's modes and has no `Shift+Tab` handler. When it ships, switching models updates that list, and `Shift+Tab` cycles every mode except no-ask bypass and full access, which stay gated to isolated git worktrees.
3. **ACP Fidelity & Steer Semantics:** Because ACP has no native mid-turn steer, `acp.rs::steer()` MUST cleanly cancel the in-flight turn (`CancelNotification`), drain pending permission requests (`None` -> `Cancelled`), and re-prompt without leaking orphan child processes.
4. **Capability Advertisement for Multi-Machine Routing:** `MachineCapabilities` is the snapshot `route_to_target` and `select_target_machine` read (`installed_providers`, `acp_agents`, `known_repos`, `ram_free_mb`). A stored snapshot that is not advertised, or that lacks the provider, is an error. Shipped: the presence heartbeat carries it as `capabilities` tokens (`devices::capability_tokens`), and the receiver stores a linked computer's own in `peer_capabilities`. Auto-route through `select_target_machine` is not called outside tests yet (plan-gap: Phase 2, `MachineCapabilities` on the mesh, PARTIAL). The refusal strings are in `docs/CORE-API.md`.

---

## 2. Patching Gap 1 — SQLite Schema v55, UUIDv7 Identity & Zero `seqd` Bloat

`crates/core/src/store.rs` `SCHEMA_VERSION` is **56** (56 rebuilt `room_stage_tabs` with `artifact_id` and a `tab_kind` check). `crates/seq-shell/src/peers/store.rs` still holds `peers.db`. `PeerDb::import_into_rooms` copies each `chats` row into `rooms`. Store open does not call it; the app's peer pump calls it once when it starts. There is no `legacy_peer_chat_id` column. A peer chat's room key is `peer_chat_room_uid` (`deterministic_uuid("peer-chat", chat_id)`).

### 2.1 Zero-Bloat Strongly-Typed UUIDv7 IDs (`crates/core/src/ids.rs`)
- Add newtypes: `RoomId(String)`, `PilotId(String)`, `ArtifactId(String)`, `DeviceId(String)` formatted as canonical lowercase 36-char UUIDv7 (48-bit Unix ms timestamp + 74-bit CSPRNG, implemented in ~45 lines using existing RNG or minimal dep so `seqd` grows by <4 KiB).
- Add explicit enum:
  ```rust
  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
  #[serde(rename_all = "snake_case")]
  pub enum RoomKind {
      CodeThread,
      Channel,
      PilotDm,
      PersonDm,
  }
  ```

### 2.2 Shipped SQLite schema v55 (`crates/core/src/rooms.rs`)
`rooms::SCHEMA_V55` and `rooms::SCHEMA_V55_SIDE` are the tables. `docs/CORE-API.md` "Rooms (schema 55)" is the same contract. The key is `room_uid`. `thread_id` is the legacy `threads.id`. Title, project, branch, pin and archive stay on `threads`.

```sql
CREATE TABLE IF NOT EXISTS rooms(
  room_uid TEXT PRIMARY KEY,
  thread_id INTEGER UNIQUE REFERENCES threads(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  host_device_id TEXT,
  origin_device_id TEXT,
  settled_at INTEGER,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS room_stage_tabs(
  room_uid TEXT NOT NULL REFERENCES rooms(room_uid) ON DELETE CASCADE,
  tab_key TEXT NOT NULL,
  tab_kind TEXT NOT NULL CHECK(tab_kind IN ('changes','files','terminal','browser','preview','plan','side_chat','traces','artifact')),
  artifact_id TEXT,
  title TEXT NOT NULL,
  position INTEGER NOT NULL,
  active INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(room_uid, tab_key)
);
CREATE TABLE IF NOT EXISTS room_members(
  room_uid TEXT NOT NULL REFERENCES rooms(room_uid) ON DELETE CASCADE,
  member_kind TEXT NOT NULL CHECK(member_kind IN ('person','pilot','agent')),
  member_id TEXT NOT NULL,
  role TEXT NOT NULL CHECK(role IN ('owner','member','guest')),
  added_by TEXT,
  added_at INTEGER NOT NULL,
  PRIMARY KEY(room_uid, member_kind, member_id)
);
CREATE TABLE IF NOT EXISTS room_events(
  event_id TEXT PRIMARY KEY,
  room_uid TEXT NOT NULL REFERENCES rooms(room_uid) ON DELETE CASCADE,
  seq INTEGER NOT NULL,
  author_kind TEXT NOT NULL,
  author_id TEXT NOT NULL,
  kind TEXT NOT NULL,
  payload_json TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  UNIQUE(room_uid, seq)
);
CREATE TABLE IF NOT EXISTS room_summary(
  room_uid TEXT PRIMARY KEY REFERENCES rooms(room_uid) ON DELETE CASCADE,
  state TEXT NOT NULL DEFAULT 'idle',
  last_preview TEXT NOT NULL DEFAULT '',
  unread_count INTEGER NOT NULL DEFAULT 0,
  waiting_count INTEGER NOT NULL DEFAULT 0,
  failed_count INTEGER NOT NULL DEFAULT 0,
  active_pilot_id TEXT,
  diff_added INTEGER NOT NULL DEFAULT 0,
  diff_removed INTEGER NOT NULL DEFAULT 0,
  pr_number INTEGER,
  pr_state TEXT,
  subagent_count INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL
);
```

Shipped at 56: `room_stage_tabs.artifact_id` (`rooms::stage_artifact_id`) and the `tab_kind` check (CORE-API "Stage tabs (schema 56)"). Not built yet (plan-gap: Phase 1, `rooms` DDL as specified, PARTIAL). These columns and checks are not in the shipped DDL: `room_id`, `legacy_thread_id`, `legacy_peer_chat_id`, `title`, `project_path`, `worktree_path`, `git_branch`, `owner_device_id`, `target_device_id`, `pinned`, `archived`, a `kind` CHECK, and `tab_id`. `tab_key` is the tab key.

### 2.3 Migration invariants
- Shipped: every legacy `threads` row gets a stable `room_uid` from `legacy_thread_room_id(thread_id, created_at)`, and `rooms.thread_id` stays that `threads.id`.
- Shipped: a teammate profile can hold `pilot_uid`. Shipped: `oplog::uid_of` derives every new `sync_uids` row from the record (CORE-API "Portable sync uids"); a stored row is kept. Store open does not backfill `pilot_uid` on old rows (the sync uid of such a Pilot is `legacy_pilot_id(id)`, the value a backfill would write).
- Shipped: `PeerDb::import_into_rooms` calls `Store::import_peer_chat`, and the peer pump runs it when it starts. A second call adds no room and no member. There is no `legacy_peer_chat_id` column (plan-gap: Phase 1, `rooms` DDL as specified, PARTIAL).
- Shipped: `peer_listed` does not hide a shared chat because a local thread has the same integer (`peer-id-collision`).
- Shipped: Add offers People and Pilots. `invite_chat_person` writes the room log through `log_chat_invite`. The v2 scenes do not call that Add path.

---

## 3. Patching Gap 2 — T3-Connect-Grade Device Mesh & Portable Pilots (`crates/seq-peer` + `crates/seq-shell/src/peers/`)

### 3.1 Strict Separation: `Machine != Pilot`
- **Delete** `device_teammate()`. Shipped: no `fn device_teammate` under `crates/seq-shell` (`no-auto-device-pilot`).
- **Stop** auto-inserting a thread copy on every linked device. Shipped: `Store::open` sets `auto_thread_backfill` false before import, and `thread_pending_with` skips the scan when the flag is false. Drawing those remote rooms under Machine / Project for a one-click steer is not built yet (plan-gap: Phase 2, Stop auto thread backfill, PARTIAL).

### 3.2 Reliable Connectivity & Zero Dropped Frames (`crates/seq-peer/src/iroh.rs`)
- Set `lan_discovery: true` and `dns_discovery: true` in `IrohOptions::default()` (`lan-discovery-enabled` burndown).
- **Fix `start_dial()` frame loss (`iroh.rs:1441`):** Replace `lock(&sh.pending).remove(&k)` on transient dial timeout with a **durable bounded per-peer outbound ring buffer** (persisted across reconnects, flushed in strict sequence order when QUIC or relay reconnects, emitting `LinkEvent::PeerDegraded(k)` for UI status without destroying queued prompts/events).
- Add network-interface change wake-up + exponential backoff (`500ms -> 2s -> 5s -> 15s` cap).
- Add HTTP `ETag` / `If-Match` optimistic locking on GitHub Gist discovery in `crates/seq-shell/src/peers/github_link.rs`.

### 3.3 Inline Signed `PilotEnvelope` & Live Presence (`crates/seq-shell/src/peers/machine.rs`)
- Shipped: `Machine::queue_runs()` takes no side from its caller. The session that holds the prompt's chat now (`hosted`, else `joined`) gives the roster and the run card, so host -> member and member -> host runs go through one path, and a run saved before the chat moved still runs (`queue_runs_host_and_member_run_through_one_path`).
- Embed a signed `PilotEnvelope` inline in every remote run request frame:
  ```rust
  pub struct PilotEnvelope {
      pub pilot_id: PilotId,
      pub name: String,
      pub instructions: String,
      pub model: String,
      pub effort: Option<String>,
      pub mode: String,
      pub allowed_tools: Option<Vec<String>>,
      pub skills: Vec<String>,
      pub memory_slice: Vec<MemoryEntry>,
      pub work_folder: Option<String>,
  }
  ```
- Shipped: the out-of-band `device_ask_placed` side frame is gone. `device_ask_routed` puts the mode, model, effort and place (`origin_thread_uid`, `origin_title`, `work_folder`) in the signed envelope, sends no `DeviceAsk` frame and retries none, and the runner reads the place only from the envelope (`interleaved_asks_run_where_their_envelopes_say_never_where_a_side_frame_says`). It calls `route_to_target` when that computer's capability snapshot is stored.
- Presence heartbeats are shipped. `Machine::note_live_pilot` keeps a `LiveRunPresence` with `status` `working` when `PresenceEvent::validate` accepts it. `broadcast_presence` sends `encode_wire` bytes to each linked device key that is online. `device_id` is `presence_device_id` (the peer key hex). `recv_presence` stores `active_runs` by `device_id`, and `live_runs_of` reads them. A run's entry follows it (`needs_you`, `working`, then `idle` or `failed` once, then dropped), and a heartbeat is taken only from a linked computer about itself. `capabilities` carries `MachineCapabilities` as tokens, stored by the receiver for `route_to_target`; Auto-route by `select_target_machine` is still not called outside tests (plan-gap: Phase 2, Presence heartbeats on the wire, was MISSING and is now this heartbeat; `MachineCapabilities` on the mesh, PARTIAL).

---

## 4. Patching Gap 3 & Gap 4 — 60fps Off-Thread `SidebarSnapshot`, `StreamBuffer` & Reuse-vs-Replace Map

### 4.1 Zero Foreground SQLite in `sidebar()` (`native/scenes/src/real.rs`)
- Shipped: `StoreActor` (`crates/seq-shell/src/store_actor.rs`). One thread owns the UI's read-only WAL connection; the app asks it with `api.store_reads().read(..)` and takes no store lock on the window's thread (`ui_store()` is gone). `sidebar()` takes `sidebar_summary_snapshot`, an `Arc<SidebarSnapshot>` kept until the store's change mark moves and rebuilt ahead of the ask, once per burst, when a write fires the change hook. `room_summary` triggers and `list_room_summaries` are shipped. A point read still waits for the owner's answer, and a message write fires no change hook, so the first sidebar after one rebuilds on the ask. The guard `crates/seq-guards/tests/no_store_lock_on_ui_thread.rs` pins the direct writer locks left under `native/` (168, may only fall). Not built yet: a sidebar that never waits on a rebuild (plan-gap: Phase 3, Sidebar read off the UI thread, PARTIAL).
- Turn coalescing is `coalesce_stream_batch` in `native/scenes/src/chat/turn.rs`, with a 16 ms test. There is no `StreamBuffer` type. Not built yet: plan-gap Phase 3, 16 ms `StreamBuffer`, PARTIAL. Pausing shimmer when the window is unfocused or idle is not built yet (plan-gap: Phase 3, Pause shimmer when unfocused or idle, MISSING).
- The warm view cache is 24 (`KEPT_VIEWS`). Parsing the thread off the UI thread is not built yet: `skeleton_first` still calls `chat::thread` inside `cx.update` (plan-gap: Phase 3, Parse the thread off the UI thread, PARTIAL).

### 4.2 Subtract Before You Add — Reuse vs. Replace Map

| Area | Reuse (Keep Existing Proven Rust Engines) | Delete / Replace (Eliminate Drift & Fragmentation) |
|---|---|---|
| **Right Tool Panel / Stage** | `native/scenes/src/pages/surfaces/{diff_view.rs, files.rs, terminal_live.rs, pr.rs, preview.rs, browser_tabs.rs}` | The clicked artifact key is kept. `seq_shell::stage::StageController` holds a conversation's Page tabs (saved in `room_stage_tabs`) and the v2 Tools tabs (`native/scenes/src/v2/tools.rs`, in memory). The surfaces pane still shows one panel at a time. |
| **Agent Page Creation** | `publish_artifact()` in `crates/seq-shell/src/live.rs` | Shipped: `open: true` and `thread://open`, and `Nova::open_pane` bubbles a sub-thread page to the parent. Shipped: `room://open_artifact { room_id, artifact_id, thread_id, surface, key, version }` goes right after `thread://open` (CORE-API events); `Nova::open_artifact` opens or focuses the Stage tab by `artifact_id`. |
| **Command Center** | `native/scenes/src/v2_spaces/command_center.rs` | Shipped tabs: `Control`, `Machines`, `Usage`, `Memory`, `Audit`. Usage carries `api_usd`. A GitHub and PRs tab is not built yet (plan-gap: Phase 4, GitHub and PRs station, MISSING). The names Fleet, GitHub and PRs, Usage and Cost, Memory and Docs are not the tab bar. |
| **Sidebar & Focused Shell** | `native/kit` tokens and the v2 sidebar | Shipped: 52 px rail (`RAIL_W`), shelves Pinned, Active, Settled. Active / Waiting / Settled filter pills are not built yet (plan-gap: Phase 4, `Active` `Waiting` `Settled` pills, PARTIAL). Waiting is a row status. |

---

## 5. Patching Gap 5 — Formal Verification (`docs/formal/`)

Shipped: both specs below, plus their `.cfg` files, are what `node scripts/formal-check.mjs` runs.
1. **`docs/formal/RoomSync.tla`:** Proves that under arbitrary peer disconnects, dial timeouts, and reconnects, durable outbound ring buffers preserve FIFO event ordering per `RoomId` with zero dropped frames and zero duplicate `seq` rows.
2. **`docs/formal/RemotePilot.tla`:** Proves that an inline `PilotEnvelope` run never executes with stripped identity (`pilot_id != NONE`), never silently downgrades or escalates permissions due to metadata races, and always fails closed when a guest or non-owner triggers a write call.

---

## 6. Patching Gap 6 & Gap 7 — Executable Verification Gates & 3 Golden Journeys

### 6.1 Expand `scripts/v2-checks.mjs` (Fast Structural Gate, <500ms)
Ten burndown ids (six smoking guns plus the four below). `node scripts/v2-checks.mjs --strict` fails while any id is open. CI sets `V2_CHECKS_STRICT=1` and allows no id: all ten pass. The old exit of `6/6` is stale (plan-gap contradiction 10).
- `no-sidebar-fg-lock`: `native/scenes/src/real.rs` `sidebar()` makes zero direct `ui_store().lock()` N+1 loops.
- `remote-pilot-envelope`: `crates/seq-shell/src/peers/machine.rs` `queue_runs()` never forces `teammate: None` on a Pilot run.
- `durable-peer-queue`: `crates/seq-peer/src/iroh.rs` `start_dial()` does not discard `sh.pending` on transient dial error.
- `token-map-parity`: the section 2 token table in `docs/design/v2/GPUI-CONTRACT.md` against `native/kit/src/theme.rs`. CI enforces it with the rest.

### 6.2 Three Golden End-to-End `verify-nova` Scripts (Hard Merge Gate to `main`)
Every journey runs against fake CLIs in isolated `SEQUENCE_DEBUG_PROFILE` worlds with **light + dark screenshots** visually checked:
The three scripts are the floor that runs today. No workflow runs them (plan-gap: Phase 4, `v2-solo-pr.txt`, `v2-remote-pilot.txt`, `v2-team-channel.txt`, each PARTIAL). The fuller journeys below are not built yet where the script says so.
1. **`.claude/skills/verify-nova/scripts/v2-solo-pr.txt`:** Connects fake Claude and Codex, opens two coding threads, shots the side list (Changes stands in for the Stage), and opens Settings usage. It does not open Command Center and it does not settle a thread into a Settled shelf. A multi-tab Stage and a GitHub and PRs station are not built yet (plan-gap: Phase 3, One `StageController`, MISSING; Phase 4, GitHub and PRs station, MISSING).
2. **`.claude/skills/verify-nova/scripts/v2-remote-pilot.txt` (`pair`):** Links over a relay, shots Pilots after the link (no synthetic device Pilot), and asks Scout to show two pages. Stage tabs for those pages are not built yet (plan-gap: Phase 3, One `StageController`, MISSING). The Rust floor for identity across two computers is `crates/seq-shell/tests/two_computers.rs`.
3. **`.claude/skills/verify-nova/scripts/v2-team-channel.txt` (`pair`):** Creates `#launch-v2` with Scout, sends a human line and a Pilot line, and shots Pilots. Guest approval denial is the `two_computers` floor, not a step this script clicks.

---

## 7. Phased Agent Dispatch Order (Ready When You Say Go)

| Wave | Scope | Dependencies | Verification Command |
|---|---|---|---|
| **Wave 0 (UI Lock)** | Finish Round 10 / Brand Book lock -> atomically update `BRAND.md`, `tokens.json`, `TOKENS.md`, `native/kit/src/{theme,typeface,units}.rs` | User approves locked Brand Book & Round 9/10 UI | `cargo nextest run -p seq-guards --locked` |
| **Wave 1 (Backend Core)** | `ids.rs` (UUIDv7) + Schema v55 migration (`rooms`, `room_members`, `room_events`, `room_summary`, `room_stage_tabs`) + `peer_listed` fix + `CORE-API.md`/`SHELL-API.md` | None (can run in parallel with Wave 0 UI polish) | `cargo nextest run -p sequence-core -p seq-shell --locked` + `node scripts/check-footprint.mjs` |
| **Wave 2 (Device Mesh)** | Remove `device_teammate` + thread spam + `lan_discovery: true` + durable `iroh` ring buffer + `PilotEnvelope` + live presence + `RoomSync.tla`/`RemotePilot.tla` | Wave 1 | `cargo nextest run -p seq-peer -p seq-shell --locked` + `node scripts/formal-check.mjs` |
| **Wave 3 (60fps + Stage)** | `show(kind="page")` `open: true` and sub-thread bubbling are shipped. `StoreActor` is shipped. `StageController` is shipped (`seq_shell::stage`). `StreamBuffer` is not built yet (plan-gap: Phase 3, 16 ms `StreamBuffer`, PARTIAL). | Wave 1 | `cargo nextest run --workspace --locked` |
| **Wave 4 (Nova v2 Shell)** | Rail, Pinned / Active / Settled shelves, and Command Center tabs Control, Machines, Usage, Memory, Audit are shipped. Composer permission modes and a GitHub and PRs tab are not built yet (plan-gap: Phase 4, Composer shows the provider permission modes, MISSING; GitHub and PRs station, MISSING). | Wave 0 + Wave 2 + Wave 3 | `node scripts/v2-checks.mjs --strict` (ten ids; CI allows `token-map-parity` while it is open) plus the three `v2-*.txt` floors |
