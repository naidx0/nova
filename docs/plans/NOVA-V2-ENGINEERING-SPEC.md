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
2. **Provider-Owned Permission Modes (Round 9 Composer Rule):** The UI composer displays the **active provider's exact permission modes** (switching models updates the mode list immediately). `Shift+Tab` cycles every mode *except* no-ask bypass/full-access, which is strictly gated to isolated git worktrees.
3. **ACP Fidelity & Steer Semantics:** Because ACP has no native mid-turn steer, `acp.rs::steer()` MUST cleanly cancel the in-flight turn (`CancelNotification`), drain pending permission requests (`None` -> `Cancelled`), and re-prompt without leaking orphan child processes.
4. **Capability Advertisement for Multi-Machine Routing:** Every linked machine runs `seq_clis` / `seq_providers::probe` (cached, zero-cost) and publishes its `MachineCapabilities` (`installed_providers`, `acp_agents`, `known_repos`, `os`, `arch`, `ram_free_mb`) over the mesh presence channel so Nova never routes a Codex or ACP thread to a computer that lacks that CLI.

---

## 2. Patching Gap 1 — SQLite Schema v55, UUIDv7 Identity & Zero `seqd` Bloat

`crates/core/src/store.rs` is currently at `SCHEMA_VERSION = 54`, while `crates/seq-shell/src/peers/store.rs` holds a separate `peers.db`.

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

### 2.2 Idempotent SQLite Schema v55 DDL (`crates/core/src/store.rs`)
Add the v55 migration transactionally inside `Store::migrate()`:

```sql
CREATE TABLE IF NOT EXISTS rooms (
    room_id TEXT PRIMARY KEY,
    legacy_thread_id INTEGER UNIQUE,
    legacy_peer_chat_id TEXT UNIQUE,
    kind TEXT NOT NULL CHECK(kind IN ('code_thread','channel','pilot_dm','person_dm')),
    title TEXT NOT NULL,
    project_path TEXT,
    worktree_path TEXT,
    git_branch TEXT,
    owner_device_id TEXT,
    target_device_id TEXT,
    pinned INTEGER NOT NULL DEFAULT 0,
    settled_at INTEGER,
    archived INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS room_members (
    room_id TEXT NOT NULL REFERENCES rooms(room_id) ON DELETE CASCADE,
    member_kind TEXT NOT NULL CHECK(member_kind IN ('person','pilot','agent')),
    member_id TEXT NOT NULL,
    role TEXT NOT NULL CHECK(role IN ('owner','member','guest')),
    added_by TEXT,
    added_at INTEGER NOT NULL,
    PRIMARY KEY (room_id, member_kind, member_id)
);

CREATE TABLE IF NOT EXISTS room_events (
    event_id TEXT PRIMARY KEY,
    room_id TEXT NOT NULL REFERENCES rooms(room_id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    author_kind TEXT NOT NULL,
    author_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(room_id, seq)
);
CREATE INDEX IF NOT EXISTS idx_room_events_room_seq ON room_events(room_id, seq);

CREATE TABLE IF NOT EXISTS room_summary (
    room_id TEXT PRIMARY KEY REFERENCES rooms(room_id) ON DELETE CASCADE,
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

CREATE TABLE IF NOT EXISTS room_stage_tabs (
    room_id TEXT NOT NULL REFERENCES rooms(room_id) ON DELETE CASCADE,
    tab_id TEXT NOT NULL,
    tab_kind TEXT NOT NULL CHECK(tab_kind IN ('changes','files','terminal','browser','preview','plan','side_chat','traces','artifact')),
    artifact_id TEXT,
    title TEXT NOT NULL,
    position INTEGER NOT NULL,
    active INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (room_id, tab_id)
);
```

### 2.3 Migration Invariants (Tested Failing-First)
- Every legacy row in `threads` receives a deterministic/stable `RoomId` and keeps `legacy_thread_id = threads.id` so old memory links (`memory.thread_id`), receipts, and checkpoints resolve with zero data loss.
- Every legacy `teammates` row gets a stable `pilot_uid` (UUIDv7) stored in its profile; `crates/core/src/memlayers/oplog.rs` stops generating random per-device 16-byte hex `sync_uids`.
- `peers.db` chats import cleanly into `rooms` (`legacy_peer_chat_id = chat_id`) and `room_members`.
- Fix [`peer_listed`](../../native/scenes/src/real.rs#L649-L652) immediately: eliminate integer `n<id>` suppression (`peer-id-collision` burndown).
- Update [`chat/add.rs`](../../native/scenes/src/chat/add.rs#L308-L343) to offer **People + Pilots + Agents** and route invitations through unified `room_members` + `Store::invite_chat_person`.

---

## 3. Patching Gap 2 — T3-Connect-Grade Device Mesh & Portable Pilots (`crates/seq-peer` + `crates/seq-shell/src/peers/`)

### 3.1 Strict Separation: `Machine != Pilot`
- **Delete** `device_teammate()` in `crates/seq-shell/src/peers/commands.rs:768` (`no-auto-device-pilot` burndown) and remove synthetic Pilot creation from `on_device_event()` and `device_pilots()`.
- **Stop** `thread_pending()` -> `thread_fold()` (`crates/core/src/memlayers/oplog.rs`) from auto-inserting cluttered read-only thread copies on every linked device. Remote rooms appear cleanly under their **Machine / Project** or in **Command Center -> Machines**, and can be steered, approved, or continued remotely.

### 3.2 Reliable Connectivity & Zero Dropped Frames (`crates/seq-peer/src/iroh.rs`)
- Set `lan_discovery: true` and `dns_discovery: true` in `IrohOptions::default()` (`lan-discovery-enabled` burndown).
- **Fix `start_dial()` frame loss (`iroh.rs:1441`):** Replace `lock(&sh.pending).remove(&k)` on transient dial timeout with a **durable bounded per-peer outbound ring buffer** (persisted across reconnects, flushed in strict sequence order when QUIC or relay reconnects, emitting `LinkEvent::PeerDegraded(k)` for UI status without destroying queued prompts/events).
- Add network-interface change wake-up + exponential backoff (`500ms -> 2s -> 5s -> 15s` cap).
- Add HTTP `ETag` / `If-Match` optimistic locking on GitHub Gist discovery in `crates/seq-shell/src/peers/github_link.rs`.

### 3.3 Inline Signed `PilotEnvelope` & Live Presence (`crates/seq-shell/src/peers/machine.rs`)
- Fix the `hosted == true` asymmetry in `Machine::queue_runs()` (`machine.rs:1932-1938`) so host -> member and member -> host runs execute symmetrically.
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
- Kill the out-of-band `social.device_ask_placed` metadata race (`devices.rs:3414-3417`): permission mode rides atomically inside the signed request frame.
- Broadcast lightweight presence heartbeats (`PresenceEvent { device_id, capabilities, active_runs: Vec<LiveRunPresence> }`) so every computer sees every Pilot's live status (`Working`, `Needs you`, `Failed`, `Idle`), active `room_id`, and current step in real time.

---

## 4. Patching Gap 3 & Gap 4 — 60fps Off-Thread `SidebarSnapshot`, `StreamBuffer` & Reuse-vs-Replace Map

### 4.1 Zero Foreground SQLite in `sidebar()` (`native/scenes/src/real.rs`)
- Replace the 12 synchronous foreground SQL/API calls + N+1 `last_reply` loop in `native/scenes/src/real.rs:295-573` with:
  1. Incremental triggers/writes updating `room_summary` whenever a message, approval, diffstat, PR status, or settle flag changes.
  2. A background `SidebarProjector` running on `seq_shell::rt` that queries `rooms JOIN room_summary` in **one indexed read (<1 ms for 500 rooms)** and publishes an immutable `Arc<SidebarSnapshot>` to GPUI via a debounced (16 ms) channel.
- Route all direct turn events and background `Bus` events (`native/scenes/src/chat/turn.rs:2195-2202`) through one **16 ms frame-coalesced `StreamBuffer`**. Automatically pause shimmer and spinner timers when the window is unfocused or no run is active.
- Move `chat::thread` initial hydration onto `cx.background_executor()` and expand the warm LRU view cache from 8 to 24 rooms.

### 4.2 Subtract Before You Add — Reuse vs. Replace Map

| Area | Reuse (Keep Existing Proven Rust Engines) | Delete / Replace (Eliminate Drift & Fragmentation) |
|---|---|---|
| **Right Tool Panel / Stage** | `native/scenes/src/pages/surfaces/{diff_view.rs, files.rs, terminal_live.rs, pr.rs, preview.rs, browser_tabs.rs}` | Delete the 4 contradictory open paths (`open_product` key discard in `items.rs:1690`, `page_route` `_` discard in `home/docs.rs:106`, single `Side::Page`, mismatched 5-item `panels.rs` map). Replace with **one `StageController`** backed by `room_stage_tabs` + Round 9's floating **Tools Palette** (`Preview`, `Changes`, `Files`, `Terminal`, `Browser`, `Plan`, `Side chat`, `Traces`). |
| **Agent Page Creation** | `publish_artifact()` in `crates/seq-shell/src/live.rs` | Fix `live.rs:8627` (`open: true`), emit `room://open_artifact { room_id, artifact_id }`, and bubble sub-thread artifacts up to the parent room's Stage in `native/scenes/src/nova.rs:995`. |
| **Command Center** | Real data loaders in `native/scenes/src/pages/home/{usage.rs, limits.rs, waiting.rs, docs.rs}` and `native/scenes/src/pages/factory/{board.rs, ticket.rs}` | Mount them inside one clean top-level **Command Center** route (`Fleet`, `Machines`, `GitHub & PRs`, `Usage & Cost`, `Memory & Docs`) using plain numbers and unboxed rows per Round 9 `GUIDE.md`. Restore `$` Cost alongside Tokens and 5h limits. |
| **Sidebar & Focused Shell** | `native/kit` tokens & motion curves | Replace 60px flat rows and invisible `opacity(0.0)` `section_archive` (`sidebar.rs:2116`) with Round 9's **52px Icon Rail** (`Threads`, `Workspace`, `Command Center`, `Artifacts`, `Search`, `Settings`), **Pinned / Active / Settled** state-colored rows, **quiet floating Overview** on window ground, and **Workspace + Activity** Pilot routing. |

---

## 5. Patching Gap 5 — Formal Verification (`docs/formal/`)

Add two concise TLA+ specs verified by `node scripts/formal-check.mjs`:
1. **`docs/formal/RoomSync.tla`:** Proves that under arbitrary peer disconnects, dial timeouts, and reconnects, durable outbound ring buffers preserve FIFO event ordering per `RoomId` with zero dropped frames and zero duplicate `seq` rows.
2. **`docs/formal/RemotePilot.tla`:** Proves that an inline `PilotEnvelope` run never executes with stripped identity (`pilot_id != NONE`), never silently downgrades or escalates permissions due to metadata races, and always fails closed when a guest or non-owner triggers a write call.

---

## 6. Patching Gap 6 & Gap 7 — Executable Verification Gates & 3 Golden Journeys

### 6.1 Expand `scripts/v2-checks.mjs` (Fast Structural Gate, <500ms)
Keep all 6 existing smoking-gun burndown checks and add 4 v2 contract checks before marking v2 complete:
- `no-sidebar-fg-lock`: `native/scenes/src/real.rs` `sidebar()` makes zero direct `ui_store().lock()` N+1 loops.
- `remote-pilot-envelope`: `crates/seq-shell/src/peers/machine.rs` `queue_runs()` never forces `teammate: None` on a Pilot run.
- `durable-peer-queue`: `crates/seq-peer/src/iroh.rs` `start_dial()` does not discard `sh.pending` on transient dial error.
- `token-map-parity`: `cargo nextest run -p seq-guards --locked` passes cleanly after Track 0 token reconciliation.

### 6.2 Three Golden End-to-End `verify-nova` Scripts (Hard Merge Gate to `main`)
Every journey runs against fake CLIs in isolated `SEQUENCE_DEBUG_PROFILE` worlds with **light + dark screenshots** visually checked:
1. **`.claude/skills/verify-nova/scripts/v2-solo-pr.txt`:** Fresh profile -> connect fake Claude + Codex -> open 2 parallel coding threads on isolated worktrees -> verify live thinking steps & oxyn working marks -> open floating Tools palette -> inspect `Changes` + `Terminal` + `PR` in resizable panel -> open Command Center -> verify Fleet, GitHub PRs, and `$` Cost -> settle one thread and verify it moves cleanly into `Settled`.
2. **`.claude/skills/verify-nova/scripts/v2-remote-pilot.txt` (`pair`):** Two computers linked over local relay -> verify **zero** auto-created device stand-in Pilots and **zero** thread spam -> trigger Pilot `Scout` from Computer 1 onto Computer 2 -> verify `Scout` keeps full identity/instructions/model -> `Scout` calls `show(kind="page")` twice -> both pages open as switchable tabs inside `Scout`'s Stage on Computer 1 -> live status reflects on Computer 1.
3. **`.claude/skills/verify-nova/scripts/v2-team-channel.txt` (`pair`):** Computer 1 creates `#launch-v2` channel + local thread collision trap -> invites Computer 2 (friend) + Pilot via `+ Add People or Pilots` -> verify Computer 2 sees `#launch-v2` (zero `n<id>` hide bug) -> exchange bidirectional human messages + Pilot turn -> verify owner-scoped approval card fails closed for guest/non-owner.

---

## 7. Phased Agent Dispatch Order (Ready When You Say Go)

| Wave | Scope | Dependencies | Verification Command |
|---|---|---|---|
| **Wave 0 (UI Lock)** | Finish Round 10 / Brand Book lock -> atomically update `BRAND.md`, `tokens.json`, `TOKENS.md`, `native/kit/src/{theme,typeface,units}.rs` | User approves locked Brand Book & Round 9/10 UI | `cargo nextest run -p seq-guards --locked` |
| **Wave 1 (Backend Core)** | `ids.rs` (UUIDv7) + Schema v55 migration (`rooms`, `room_members`, `room_events`, `room_summary`, `room_stage_tabs`) + `peer_listed` fix + `CORE-API.md`/`SHELL-API.md` | None (can run in parallel with Wave 0 UI polish) | `cargo nextest run -p sequence-core -p seq-shell --locked` + `node scripts/check-footprint.mjs` |
| **Wave 2 (Device Mesh)** | Remove `device_teammate` + thread spam + `lan_discovery: true` + durable `iroh` ring buffer + `PilotEnvelope` + live presence + `RoomSync.tla`/`RemotePilot.tla` | Wave 1 | `cargo nextest run -p seq-peer -p seq-shell --locked` + `node scripts/formal-check.mjs` |
| **Wave 3 (60fps + Stage)** | `SidebarProjector` + `StreamBuffer` + `show(kind="page")` `open: true` + sub-thread bubbling + unified `StageController` | Wave 1 | `cargo nextest run --workspace --locked` |
| **Wave 4 (Nova v2 Shell)** | Wire Round 9/10 Rail, State-Colored Thread List, Quiet Overview, Floating Tools Palette, Composer + Effort Bars, Workspace Pilot Routing, Command Center | Wave 0 + Wave 2 + Wave 3 | `node scripts/v2-checks.mjs --strict` + `verify-nova` 3 Golden Journeys (light + dark) |
