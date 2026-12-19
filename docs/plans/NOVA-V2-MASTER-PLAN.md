# Nova v2: Back-to-the-Backbone Audit & Master Overhaul Plan

> Historical. The Good Company brand and the site files this plan names were removed; the brand is `docs/brand/v2/BRAND.md`.

> **Branch:** `vision/nova-rearchitecture` (branched from `main` @ `90b6c1b`, Nova `0.2.3`).
> **Scope:** Big-picture architectural, sync, runtime, and UX overhaul — not small edge-case patches.

---

## 1. Back to the Backbone: The Plain Function System

### What Nova Is Supposed to Be
**An all-in-one, lean native Rust workspace of People, Pilots, and Coding — built for solo founders first, and teams second.**

- **Solo founder (Day 1):** One ultra-fast GPUI control plane (<70 MB RAM) over every coding agent CLI you already pay for (Claude Code, Codex, Pi, Gemini/OpenCode/any ACP), running across your own computers (Mac, Windows PC, headless Linux server) with zero-friction device sync, clear project/branch/worktree organization, live thinking walkthroughs, persistent artifact/preview tabs, and full observability over agents, machines, GitHub workflows, and spend.
- **Team workspace (Day 30):** Invite a teammate into *any* channel or thread and they immediately see the same conversation, artifacts, and Pilots — with clear per-person approval boundaries and zero mode-switching friction.

### What Nova Currently Achieves vs. Where It Drifted
Nova already has an astonishing amount of real Rust infrastructure: native GPUI rendering, Claude/Codex/Pi/ACP drivers, layered memory with FTS5 + embeddings, git worktrees + checkpoints, `iroh` QUIC + `seq-peer` E2E sealing, `seq-usage` log ingestion, and `seq-mcp` harness tools.

**Why it feels broken and inconsistent in daily use:**
Over hundreds of incremental PRs, four structural fractures emerged. Where the code has since shipped the fix, this list says so. A behaviour this plan still wants and the code does not have stays, marked not built yet with its plan-gap row.
1. **Split-brain data model:** `sequence.db` is schema 55: `rooms` (`room_uid`, `thread_id`, `kind`, `host_device_id`, `origin_device_id`, `settled_at`, timestamps), `room_members`, `room_events`, `room_summary`, `room_stage_tabs`. `threads.kind` includes `channel`. Peer chats still live in `peers.db`. `PeerDb::import_into_rooms` copies them into `rooms` when the app's peer pump starts; store open does not. Pilot slugs and random `sync_uids` inserts are not built yet (plan-gap: Phase 1, Stop random `sync_uids`, PARTIAL).
2. **Device mesh and Pilots:** `device_teammate` is gone. `Store::open` leaves `auto_thread_backfill` false. A remote run carries a signed `PilotEnvelope`. `Machine` broadcasts `PresenceEvent` heartbeats of local Pilot runs (`status` `working`, `capabilities` empty, `device_id` the peer key). Putting `MachineCapabilities` on that heartbeat is not built yet (plan-gap: Phase 2, `MachineCapabilities` on the mesh, PARTIAL).
3. **UI thread and panes:** `sidebar()` reads `sidebar_summary_snapshot`. Other `ui_store().lock()` calls remain (not built yet: plan-gap Phase 3, Sidebar read off the UI thread, PARTIAL). There is no `StreamBuffer` type (not built yet: plan-gap Phase 3, 16 ms `StreamBuffer`, PARTIAL). `seq_shell::stage::StageController` holds a conversation's Page tabs and the v2 Tools tabs. Clicked artifact keys are kept. `show(kind="page")` sets `open: true` and emits `thread://open`, then `room://open_artifact`, which the app reads to open or focus the tab by `artifact_id`.
4. **Observability:** Command Center ships five tabs: Control, Machines, Usage, Memory, Audit. A GitHub and PRs station is not built yet (plan-gap: Phase 4, GitHub and PRs station, MISSING).

---

## 2. Forensic Root-Cause Diagnosis (Code-Grounded)

Every major issue you reported maps to a place in the code. A row that names a shipped fix is the current behaviour. A row that is still only a target says not built yet and its plan-gap row.

### A. Device-to-Device Connectivity, Syncing & Auto-Created Threads

| Symptom | Exact Root Cause in Code |
|---|---|
| **Connecting devices auto-creates fake Pilots** | Shipped: there is no `device_teammate`. A linked computer is a machine, not a Pilot. |
| **Connecting devices auto-creates threads everywhere** | Shipped: `Store::open`, `open_read_only` and `memory_db` set `auto_thread_backfill` false and persist that before import. A missing `app_kv` key reads as off. Turning the flag on still backfills. |
| **Pilots lose identity & break on remote devices** | Shipped: `queue_runs` embeds a signed `PilotEnvelope` on the run, and the runner reads that envelope. The `device_ask_placed` side frame is gone: the mode and place ride only in the envelope on `device_ask_routed`, and `queue_runs` is one path for host and member. |
| **Pilot identity splits & memories orphan across devices** | `pilot_uid` is stored on the profile. `uid_of` still inserts a random `sync_uids` row when no portable id is stored (not built yet: plan-gap Phase 1, Stop random `sync_uids`, PARTIAL). |
| **Pilot live activity invisible across devices** | Shipped: `Machine::note_live_pilot` then `broadcast_presence` sends a `PresenceEvent` to each linked device key. The other machine reads it with `live_runs_of`. The heartbeat's `capabilities` list is empty. Advertising `MachineCapabilities` on it is not built yet (plan-gap: Phase 2, `MachineCapabilities` on the mesh, PARTIAL). |
| **Device-to-device connectivity drops & stalls** | Shipped: `lan_discovery` and `dns_discovery` default on, the shell sets `outbox_dir: Some`, and Gist discovery uses `ETag` / `If-Match`. `route_to_target` refuses a provider the stored snapshot does not advertise (see `docs/CORE-API.md`). |

### B. Threads, Channels & Adding People

| Symptom | Exact Root Cause in Code |
|---|---|
| **Threads & channels mix and break** | Shipped: `THREAD_KINDS` includes `channel`, and `RoomKind` is `code_thread`, `channel`, `pilot_dm`, `person_dm`. Peer chats still live in `peers.db`, and the peer pump imports each into `rooms` when it starts. |
| **Adding people & DMing works, but adding people to channels/threads fails** | Shipped: Add offers People and Pilots. `invite_chat_person` and `invite_to_chat` call `log_chat_invite` (one `room_members` guest row and one `room_events` invite). `share_human_message` calls `log_owner_thread_message` (one `room_events` message), and a friend's delivered line is one `room_events` message through `log_peer_chat_message`. `peer_listed` ignores the integer in `n<id>`. A Pilot turn in that log is not built yet (plan-gap contradiction 11). The v2 scenes do not call that Add path. |

### C. Agents Creating Pages & Artifact / Preview Opening

| Symptom | Exact Root Cause in Code |
|---|---|
| **Pilots fail to show pages inside Pilot view** | Shipped: `show(kind="page")` publishes with `open: true` and emits `thread://open`. `Nova::open_artifact` reads `room://open_artifact` and bubbles a sub-thread open up to the parent Pilot DM. |
| **Clicking an artifact opens the wrong page or rips you out of the chat** | Shipped: `page_route` keeps the clicked artifact key. Shipped: `seq_shell::stage::StageController` over `room_stage_tabs` holds a conversation's Page tabs, keyed by `artifact_id`, and restores them when the conversation opens. The surfaces pane (`pages/surfaces`) still shows one panel at a time and the v2 Tools tabs are not saved per room. |
| **No way to sort/switch open pages; `+ Add` is confusing** | Two conflicting systems: `ThreadView` holds a single `Option<PagePanel>` (no tabs, opening a second replaces the first), while `surfaces` maps 14 `Open` variants onto 6 `Tab`s with a mismatched 5-item `+ Add panel` menu ([panels.rs:13-110](../../native/scenes/src/pages/surfaces/panels.rs#L13-L110)) and ephemeral `PaneState` that resets whenever you switch threads. |

### D. Background Streaming, Responsiveness, Sidebar & Observability

| Symptom | Exact Root Cause in Code |
|---|---|
| **Laggy UI, inconsistent background streaming, weird GPU activity** | 1. `live.rs` locks `Mutex<Store>` synchronously on every event batch while GPUI locks the same store on the UI thread.<br>2. `sidebar()` ([real.rs:295-573](../../native/scenes/src/real.rs#L295-L573)) runs **synchronously on the GPUI foreground thread** with ~12 SQL calls + an **N+1 loop** (`last_said`/`last_answer` per thread) on every status/unread event.<br>3. `skeleton_first` ([pages/chat.rs:57-76](../../native/scenes/src/pages/chat.rs#L57-L76)) still loads threads synchronously on the UI thread.<br>4. Background/sub-thread streaming over `Bus` (`follow_event`) has **zero frame coalescing**, while shimmer/Pilot mark timers keep requesting GPU frames. |
| **Cluttered sidebar & invisible settled threads** | `BRAND 10` flattened project folders into one list of oversized `TWO_LINE_H = 60.0` px rows ([sidebar.rs:1895](../../native/shell/src/sidebar.rs#L1895)). Settled threads are filtered out (`!c.settled()`) and hidden behind a **20x20 px `opacity(0.0)` icon** that only appears if you hover the `Threads` header ([sidebar.rs:2116-2149](../../native/shell/src/sidebar.rs#L2116-L2149)). |
| **Weak observability & hidden thinking** | Activity and Mission Control were removed from the sidebar; Home was stripped to a blank composer; Cost was removed from Usage; Devices/GitHub live inside Settings; and agent steps default to `Steps::Closed` ([appearance.rs:16-43](../../native/scenes/src/pages/settings/appearance.rs#L16-L43)). |

---

## 3. Benchmark & Gap Matrix: Nova vs. Grok Build / Cursor Agents, OpenBot.run & T3 Connect

| Capability | Grok Build 2.0 / Cursor Agents Window / Grokbot | OpenBot.run (`nightly-labs/openbot`) | T3 Code + T3 Connect (`pingdotgg/t3code`) | Nova Today (0.2.3) | **Nova v2 Target** |
|---|---|---|---|---|---|
| **Runtime & Feel** | Rust TUI + translucent macOS Agents Window, actor-owned state, ultra-fast | Local-first desktop + iOS/Android mobile | Event-sourced Node WS + Rust telemetry sidecar | Native Rust + GPUI (<70 MB), but UI-thread SQL lag | **Native Rust + GPUI (<70 MB, 60fps, macOS vibrancy/glass)** |
| **Sidebar & Density** | Razor-thin chrome, clean translucent sidebar, quiet typography | Clean teammates + shared workspaces + task queues | Environment -> Project -> Branch/Worktree threads | Flat 60px rows, no projects, hidden hover-only settled threads | **Pinned, Active and Settled shelves. Waiting is a row status, not a filter** |
| **Multi-Device / Mesh** | Cloud Agents + remote SSH (skills don't auto-sync) | Local host paired to iOS/Android mobile | **T3 Connect** (LAN + Tailscale + Cloudflare relay, auto-balance threads across machines) | Auto-created fake stand-ins, disabled discovery, no live Pilot status | **Nova Mesh (T3 Connect-grade): LAN mDNS + Direct QUIC + built-in free relay/mailbox, Machines != Pilots** |
| **Persistent Teammates (Pilots)** | **Grokbot**: named persistent coworkers with own workspace, browser & team seats | **OpenBot**: persistent AI teammates with roles, avatars, instructions & multiplayer | Multi-provider thread handoff & `delegate_task` | Rich Pilots + Memory, but identity stripped on remote runs | **UUIDv7 Portable Pilots: identity, memory, skills & live status follow across every machine** |
| **Team & Multiplayer** | Grokbot team seats & org workspaces | Built-in multiplayer: share a project, everyone sees live context & teammates | Solo-focused | Split `store.rs` vs `peers.db`, one-way channel sync, `n<id>` collisions | **Unified Room Engine: invite people or Pilots to any thread/channel with zero friction** |
| **Pages, Artifacts & Right Pane** | **Cursor 3 Agents Window**: isolated right-side tabs per conversation + Design Mode browser | File sharing + browser control | Diff / Files / Terminal / 1-click PR | 4 broken open paths, single PagePanel, artifact key discarded | **Per-Room Isolated Multi-Tab Stage (Diff, Pages, Files, Terminal, Browser, PR) persisted by `ArtifactId`** |
| **Observability & Thinking** | 8 parallel subagents, plan-first workflow, rewindable workspaces | Shared progress feed & approvals | Live plan + tool walkthrough, checkpoints, 1-click diff/PR | `Steps::Closed`, Activity & Mission Control deleted, Cost removed | **Command Center tabs: Control, Machines, Usage, Memory, Audit. GitHub and PRs station not built yet** |

---

## 4. The Hyper-Optimistic Nova v2 Architecture Blueprint

```mermaid
flowchart TB
    subgraph UI["GPUI Native Shell (60fps, Zero Blocking SQL)"]
        SB["Compact Sidebar\nPinned | Active | Settled"]
        CC["Command Center\nControl | Machines | Usage | Memory | Audit"]
        CONV["Conversation & Live Thinking\nCoalesced 16ms StreamBuffer"]
        STAGE["Unified Multi-Tab Stage\nChanges | Pages/Artifacts | Files | Terminal | PR"]
    end

    subgraph KERNEL["Nova v2 Core Kernel (Async Actor + Projections)"]
        ROOMS["Unified Room Store (UUIDv7)\nThread | Channel | DirectMessage | PilotDM"]
        PILOTS["Portable Pilot Registry (UUIDv7)\nProfile + Memory + Live Status"]
        ARTS["Artifact Registry (ArtifactId)\nPage | HTML | MD | SVG | CSV | Code"]
    end

    subgraph MESH["Zero-Config Device Mesh (Free, E2E Sealed)"]
        DISC["Discovery: LAN mDNS + DNS + Built-in Relay/Mailbox"]
        SYNC["Unified Op-Log Sync\nRooms + Pilots + Artifacts + Live Presence"]
        EXEC["Remote Pilot Runner\nFull Pilot Envelope (Identity + Model + Folder)"]
    end

    UI <--> KERNEL
    KERNEL <--> MESH
```

### Pillar 1 — Unified Room & Identity Kernel (Fixes Channels, Threads, People & ID Collisions)
1. **UUIDv7 everywhere:** Shipped newtypes: `RoomId`, `PilotId`, `ArtifactId`, `DeviceId`. `rooms.room_uid` is the room key. Thread rows stay `i64`, stored as `rooms.thread_id`. Stopping random `sync_uids` inserts is not built yet (plan-gap: Phase 1, Stop random `sync_uids`, PARTIAL).
2. **Explicit `RoomKind`:** Shipped: `code_thread`, `channel`, `pilot_dm`, `person_dm`. `THREAD_KINDS` includes `channel`.
3. **Single Unified Room & Roster Store:** Merge the split `sequence.db` vs `peers.db` chat model into one `rooms` + `room_members` + `room_events` log.
   - A local room and a shared room are the **same object**. An invite (`log_chat_invite`) writes one `room_members` row (`person`, `guest`) and one `room_events` row (`kind` `invite`). Accepting it sets that role to `member` and writes no second event.
   - An owner send (`log_owner_thread_message`, called from `share_human_message`) writes one `room_events` row (`kind` `message`) and a repeat of the same message id writes nothing. A friend's delivered line is one `room_events` row too (`log_peer_chat_message`, keyed by its host sequence). A Pilot turn in that log is not built yet (plan-gap contradiction 11). `peer_listed` no longer hides `n<id>` on an integer collision.

### Pillar 2 — Zero-Friction Device Mesh & True Cross-Device Pilots
1. **Separate Machines from Pilots:**
   - **Stop auto-creating fake device Pilots.** Shipped: no `device_teammate`. A linked computer is a machine.
   - **Stop auto-backfilling every thread as cluttered read-only copies.** Shipped: a fresh store has `auto_thread_backfill() == false`. Remote threads under Machine / Project in the v2 sidebar, steered from that row, are not built yet (plan-gap: Phase 2, Stop auto thread backfill, PARTIAL, for the UI half).
2. **Portable Pilot Identity on Remote Execution:**
   - Include the full signed `PilotEnvelope` (`pilot_id`, `profile_block`, `instructions`, `model`, `effort`, `mode`, `skills`, `memory_slice`, `work_folder`) **inline** inside the run request frame (killing the out-of-band `device_ask_placed` race and the `hosted == true` asymmetry bug).
   - Sync live Pilot status over the presence stream. Shipped: heartbeats carry `active_runs` with `status` `working`. `RunPresenceStatus` on the wire is `working`, `needs_you`, `failed`, `idle`. Filling `capabilities` from `MachineCapabilities`, and the Idle / Thinking / Waiting labels on that heartbeat, is not built yet (plan-gap: Phase 2, `MachineCapabilities` on the mesh, PARTIAL).
3. **Reliable, Free Connectivity Out of the Box:**
   - Enable `lan_discovery: true` (instant zero-latency sync on home/office Wi-Fi) + `dns_discovery: true` + automatic relay fallback + built-in free store-and-forward mailbox for `sync` and `env` frames (using ETag optimistic locking if GitHub Gist discovery is used).
   - Never drop pending frames on a transient dial timeout — queue them durably in an outbound ring buffer with exponential reconnect and immediate wake on network change.

### Pillar 3 — Silky 60fps GPUI Streaming & Reactive Store
1. **Zero SQLite on the GPUI Foreground Thread:** Introduce an async `StoreActor` (WAL reader pool + single batched writer) that publishes pre-computed immutable snapshots (`Arc<SidebarSnapshot>`, `Arc<RoomSnapshot>`) to GPUI.
2. **Materialized `room_summary` Projection:** Maintain `last_preview`, `unread_count`, `waiting_count`, `active_pilot_id`, `git_branch`, `diff_stat`, and `settled_at` incrementally on write — turning the O(N) N+1 sidebar query into a single <1ms indexed read.
3. **Single Coalesced `StreamBuffer`:** Route both direct turns and background/sub-thread/remote `Bus` events through one 16ms frame-coalesced ring buffer. Pause shimmer and mark animations automatically when the window is unfocused or no run is active.
4. **Background Thread Loading:** Move `crate::chat::thread` parsing onto `cx.background_executor()` and expand the warm LRU view cache from 8 to 24 rooms.

### Pillar 4 — Unified Workbench & Persistent Multi-Tab Artifact Stage
1. **One Persistent `Stage` per Room:** Replace both `Side::Page` and `Route::Surface` with a single resizable right-hand **Stage** with real tabs (`Changes`, `Page: Launch Plan`, `Page: Checklist`, `Files`, `Terminal`, `PR #42`, `Trace`) persisted in SQLite per `RoomId`. Switching rooms restores your exact tabs.
2. **Keyed by `ArtifactId` — Never Discard Keys:** Clicking *any* artifact chip (`page`, `html`, `markdown`, `svg`, `csv`, `json`, `code`) in a Pilot DM, Channel, Coding Thread, Library, or Docs opens **that exact `ArtifactId`** as a tab in the right-hand Stage beside the conversation — never clobbering another page and never ripping you out of the Pilot view.
3. **Fix Agent Page Creation:** Shipped: `show(kind="page")` goes through `publish_artifact()` with `open: true`, emits `thread://open`, and `open_pane` bubbles a sub-thread page to the parent Pilot DM. `room://open_artifact { room_id, artifact_id }` is sent beside it and opens or focuses the Stage tab by `artifact_id`.
4. **Unified `+` Tab Menu & Clean Sorting:** One `+` button on the Stage tab bar (`Changes`, `Files`, `Terminal`, `Browser`, `Preview`, `New Page`), plus a sortable artifact drawer (`Newest | Name | Kind | Pilot`) inside Docs and Pilot Library.

### Pillar 5 — Observability Command Center (Solo Founder -> Team)
Command Center is a top-level space. Shipped tabs (`CommandCenterTab` in `native/scenes/src/v2_spaces/command_center.rs`): **Control**, **Machines**, **Usage**, **Memory**, **Audit**. Control counts needs-you, running, failed and all threads and lists pending approvals. Usage reads live usage events, including `api_usd`. The older station names are not the tab bar.
- **GitHub & PRs:** not built yet (plan-gap: Phase 4, GitHub and PRs station, MISSING). Pull request review stays on the thread tools column.
- The composer does not show the active provider's permission modes, and there is no Shift+Tab cycle under `native/scenes/src/v2`. Not built yet (plan-gap: Phase 4, Composer shows the provider permission modes, MISSING).

### Pillar 6 — Cursor / Grok-Inspired Clean UI & Project/Branch Sidebar
- **Compact, High-Signal Visual Hierarchy:** Shipped dark kit (`native/kit/src/theme.rs`): sidebar `#0e0e0e`, page ground `#141414`, cards that same ground, hairline `#252525`. The dark composer box is the ground (`composer_box` equals `bg`). The top bar is 44 px (`TOPBAR_H` in `native/scenes/src/v2/mod.rs`). The reading column is 840 px (`READING_W`). Target: `docs/design/v2/GPUI-CONTRACT.md`, measured from Round 18, wins for every look value: a 48 px top bar, an 800 px composer wrap and a `#181818` dark composer card among them. Where the shell still draws 44 / 840 / ground-coloured composer, the shell is behind the contract and the visual lanes close the gap; `scripts/v2-checks.mjs` `token-map-parity` lists the colour differences.
- **Project / Branch Sidebar Mode (T3 Code ergonomics):** Toggleable top pill:
  - **Code view:** Grouped by **Project / Repo** (collapsible), showing each thread with its `branch`, `+30 -5` diffstat, machine dot, and status (`Working`, `Needs you`, `PR ready`, `Settled`).
  - **Workspace view:** Compact **Pilots**, **Channels**, **Direct (People)** — with live cross-device Pilot status dots.
- **First-Class Status Shelves:** Shipped: **Pinned**, **Active** and **Settled** (`native/scenes/src/v2/sidebar.rs`). Waiting is a row status (`Waiting`), not a shelf. Filter pills named Active, Waiting, Settled are not built yet (plan-gap: Phase 4, `Active` `Waiting` `Settled` pills, PARTIAL). The spec's shelf names match the code.

---

## 5. Phased Execution Roadmap

> **Execution philosophy:** One cohesive, verified architectural and UI shift on `vision/nova-rearchitecture` (solo-founder first, team-ready second), not fragmented monthly micro-patches. Every surface is routed to the real Rust kernel and proven end-to-end before merging to `main`.
> - **UI Direction & Kit Rules (Round 9):** [`docs/design/v2/GUIDE.md`](../design/v2/GUIDE.md) and [`NOVA-V2-UI-BRIEF.md`](./NOVA-V2-UI-BRIEF.md)
> - **Agent-Executable Engineering Spec (All 7 Gaps, Schema v55, ACP/CLI Rules, Mesh Protocol, Formal Invariants & 3 Golden Journeys):** [`NOVA-V2-ENGINEERING-SPEC.md`](./NOVA-V2-ENGINEERING-SPEC.md)

| Phase | Milestone | Big-Picture Deliverables | Exit Criteria / Proof |
|---|---|---|---|
| **Track 0** | **Real UI System & Token Contract** | Use `ibelick/skills` (`extract-taste`) + Nova's real site (`site/`), floating-seats sky-washed logo, and Good Company tokens to build **3 genuinely distinct brand-book UI formats** (Typography, Buttons, Icons, Sidebar, Chat Box, Side-by-Side Stage Panels, Command Center). Lock the winning system, then atomically update `BRAND.md`, `tokens.json`, `TOKENS.md`, and `native/kit` (`seq-guards` green). | 3 distinct brand-book specimen pages reviewed and 1 direction locked; `cargo nextest run -p seq-guards --locked` and `nova-kit` tests 100% green. |
| **Phase 1** | **Identity, Room Kernel & People-in-Channels** | UUIDv7 `RoomId`/`PilotId`/`ArtifactId`/`DeviceId`; explicit `RoomKind`; unified local+peer room log (`rooms`, `room_members`, `room_events`); fix `peer_listed` `n<id>` collision; wire `+ Add People or Pilots` into every room; sync `docs/CORE-API.md` & `docs/redesign/SHELL-API.md`. | Two machines: create channel, add friend + Pilot, exchange bidirectional messages & Pilot runs with zero missing rows; `peer-id-collision` resolved. |
| **Phase 2** | **Device Mesh & Portable Pilots** | Remove auto-created synthetic device Pilots & read-only thread spam; enable LAN/DNS discovery + durable outbound queue + ETag mailbox locking; inline signed `PilotEnvelope` on remote runs; sync live Pilot status across devices. | Run a Pilot from Mac on Windows PC: Pilot keeps name, instructions, memory, and model; Mac shows live status & steps in real time; `no-auto-device-pilot` & `lan-discovery-enabled` resolved. |
| **Phase 3** | **60fps Streaming & Unified Multi-Tab Stage** | Async `StoreActor` + materialized `room_summary` (<1ms sidebar reads); 16ms coalesced `StreamBuffer`; persistent per-room multi-tab Stage keyed by `ArtifactId`; fix `show(kind="page")` (`open: true`) + sub-thread bubbling. | 100+ threads in sidebar with <1ms rebuild; Pilot creates 3 pages -> all 3 open as switchable tabs beside Pilot without leaving view; `page-open-flag` & `artifact-key-preserved` resolved. |
| **Phase 4** | **Nova v2 Shell, Project/Branch Sidebar & Command Center** | Shipped Command Center tabs: Control, Machines, Usage, Memory, Audit. Shipped sidebar shelves: Pinned, Active, Settled. Not built yet: Active / Waiting / Settled filter pills (plan-gap: Phase 4, `Active` `Waiting` `Settled` pills, PARTIAL) and a GitHub and PRs station (plan-gap: Phase 4, GitHub and PRs station, MISSING). | `node scripts/v2-checks.mjs --strict` over ten burndown ids. CI sets `V2_CHECKS_STRICT=1` and allows `token-map-parity` while that id is open (plan-gap: Track 0, Brand lock in kit tokens, PARTIAL). The old `6/6` count is stale. |

