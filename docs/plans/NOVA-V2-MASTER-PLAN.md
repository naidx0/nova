# Nova v2: Back-to-the-Backbone Audit & Master Overhaul Plan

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
Over hundreds of incremental PRs, four structural fractures emerged:
1. **Split-brain data model:** Two separate SQLite databases (`sequence.db` and `peers.db`), integer auto-increment thread IDs that collide across machines, slug-based Pilot IDs (`handle_of(name)`) instead of UUIDs, and no real `"channel"` entity.
2. **Broken device-to-device & Pilot abstraction:** Linking two devices auto-creates fake "device stand-in Pilots" and backfills every thread as read-only copies; running a Pilot on another machine literally replaces the Pilot with the stand-in and strips its entire identity.
3. **Synchronous UI-thread contention & fragmented panes:** Hot-path `Mutex<Store>` locks, synchronous N+1 sidebar SQL queries on every event, uncoalesced background streams, and 4 contradictory code paths for opening artifacts/pages (two of which discard the clicked artifact key!).
4. **Removed observability:** Activity and Mission Control were deleted from the sidebar, Home was emptied into a blank composer, Settled threads were hidden behind an `opacity(0.0)` hover icon, and agent thinking/steps default to collapsed.

---

## 2. Forensic Root-Cause Diagnosis (Code-Grounded)

Every major issue you reported maps directly to specific structural bugs in the current codebase:

### A. Device-to-Device Connectivity, Syncing & Auto-Created Threads

| Symptom | Exact Root Cause in Code |
|---|---|
| **Connecting devices auto-creates fake Pilots** | `on_device_event()` ([commands.rs:726-731](../../crates/seq-shell/src/peers/commands.rs#L726-L731)) and `device_pilots()` ([commands.rs:752-791](../../crates/seq-shell/src/peers/commands.rs#L752-L791)) automatically insert a synthetic `Teammate` row (`role: "Always-on"`, `agent: "claude"`, `device: Some(...)`) for every linked machine. Deleting it breaks `Store::pilot_place()` ([sandboxes.rs:315-335](../../crates/core/src/sandboxes.rs#L315-L335)). |
| **Connecting devices auto-creates threads everywhere** | `thread_pending()` ([oplog.rs:607-696](../../crates/core/src/memlayers/oplog.rs#L607-L696)) backfills *every* non-imported thread into `mem_ops`. When synced, `thread_fold()` -> `make()` ([oplog.rs:723-738, 1020-1047](../../crates/core/src/memlayers/oplog.rs#L723-L738)) inserts read-only `threads` rows on the other machine (`RunRoute::Elsewhere` in [devices.rs:1223-1235](../../crates/seq-shell/src/peers/devices.rs#L1223-L1235)). |
| **Pilots lose identity & break on remote devices** | When a Pilot is placed on a linked device, [commands.rs:1526-1557](../../crates/seq-shell/src/commands.rs#L1526-L1557) and [teammates.rs:626-653](../../crates/seq-shell/src/teammates.rs#L626-L653) **replace the Pilot with the device stand-in** (`device_pilot(&s, k)`). On the runner, `Machine::queue_runs()` ([machine.rs:1965](../../crates/seq-shell/src/peers/machine.rs#L1965)) runs with `teammate: None` — completely stripping the Pilot's name, instructions, voice, skills, memory, permissions, and model. |
| **Pilot identity splits & memories orphan across devices** | `Teammate.id` is just `handle_of(&name)` (first word lowercased, [teammates.rs:251-256](../../crates/core/src/teammates.rs#L251-L256)) — no UUID. `uid_of(c, "captain", id)` ([oplog.rs:253-264](../../crates/core/src/memlayers/oplog.rs#L253-L264)) generates a **random 16-byte hex `uid` locally per device**. Two devices with `"scout"` get different `uid`s, overwrite each other in LWW, and `local_of()` orphans Pilot memories under raw hex strings. |
| **Pilot live activity invisible across devices** | `Store::pilots_status()` ([pilots.rs:899-954](../../crates/core/src/pilots.rs#L899-L954)) only reads local SQLite + local `team::turning`. `ShellThread` ([envapi.rs:209-215](../../crates/core/src/envapi.rs#L209-L215)) has no Pilot ID field. A Pilot actively running on Device B looks `Idle` on Device A. |
| **Device-to-device connectivity drops & stalls** | `IrohOptions::default()` ([iroh.rs:205-229](../../crates/seq-peer/src/iroh.rs#L205-L229)) disables `lan_discovery`, `dns_discovery`, and `port_mapping`. `start_dial()` ([iroh.rs:1403-1462](../../crates/seq-peer/src/iroh.rs#L1403-L1462)) drops pending frames after 20s. `Machine::queue_runs()` ([machine.rs:1932-1938](../../crates/seq-shell/src/peers/machine.rs#L1932-L1938)) only applies `device_place()` when `hosted == true` (breaking host -> member runs). Out-of-band `social.device_ask_placed` metadata races the prompt and silently downgrades to `Mode::Ask` ([devices.rs:3414-3417](../../crates/seq-shell/src/peers/devices.rs#L3414-L3417)). GitHub Gist auto-link ([github_link.rs:463-494](../../crates/seq-shell/src/peers/github_link.rs#L463-L494)) uses unguarded `PATCH` RMW races via `curl`. |

### B. Threads, Channels & Adding People

| Symptom | Exact Root Cause in Code |
|---|---|
| **Threads & channels mix and break** | `THREAD_KINDS` ([store.rs:145](../../crates/core/src/store.rs#L145)) has **no `"channel"` kind** — channels are overloaded onto `kind = "project"`, DMs use `app_kv` keys, and peer chats live in a separate `peers.db`. All 4 share `Route::Channel(...)` and `Real::thread` loads every `t<id>` as `Kind::Channel` ([chat/real.rs:2808](../../native/scenes/src/chat/real.rs#L2808)). |
| **Adding people & DMing works, but adding people to channels/threads fails** | 1. `Store::invite_chat_person` ([chatinvites.rs](../../crates/core/src/chatinvites.rs)) has **zero callers** in `native/`.<br>2. `+ Add Member` ([chat/add.rs:308-343](../../native/scenes/src/chat/add.rs#L308-L343)) explicitly excludes people.<br>3. When sharing a channel via `share::invite` -> `"n<id>"`, **`ThreadView` never calls `peer_send`** for the owner's plain messages (only `share_tap()` bridges agent runs!), making human messages one-way.<br>4. **Critical ID collision in `peer_listed()` ([real.rs:649-652](../../native/scenes/src/real.rs#L649-L652)):** If Alice shares channel `"n5"` and Bob has *any* local thread with integer `id = 5`, Bob's sidebar **completely hides Alice's shared channel** (and hides all peer chats outside the Personal workspace). |

### C. Agents Creating Pages & Artifact / Preview Opening

| Symptom | Exact Root Cause in Code |
|---|---|
| **Pilots fail to show pages inside Pilot view** | `artifact_style_help()` ([artifacts.rs:413](../../crates/core/src/artifacts.rs#L413)) tells Pilots to call `show(kind="page")`, **but `live.rs:8616-8632`** ([live.rs:8627](../../crates/seq-shell/src/live.rs#L8627)) **hardcodes `open: false` and never emits `thread://open`!** Furthermore, if a Pilot delegates to a sub-thread, `Nova::open_pane()` ([nova.rs:995-996](../../native/scenes/src/nova.rs#L995-L996)) sees `here == false` and ignores the open event. |
| **Clicking an artifact opens the wrong page or rips you out of the chat** | `open_product()` ([items.rs:1690-1694](../../native/scenes/src/chat/items.rs#L1690-L1694)) and `home::docs::page_route()` ([home/docs.rs:102-112](../../native/scenes/src/pages/home/docs.rs#L102-L112)) **discard the clicked artifact key (`_`)** and always route to `Open::Preview` -> `newest_page()`! Clicking a page in Pilot Library or a markdown/csv/svg artifact yanks you out of the Pilot DM into `Route::Surface`. |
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
| **Sidebar & Density** | Razor-thin chrome, clean translucent sidebar, quiet typography | Clean teammates + shared workspaces + task queues | Environment -> Project -> Branch/Worktree threads | Flat 60px rows, no projects, hidden hover-only settled threads | **32–34px aerospace-clean rows: Projects/Branches + Pilots + Channels + Active/Waiting/Settled pills** |
| **Multi-Device / Mesh** | Cloud Agents + remote SSH (skills don't auto-sync) | Local host paired to iOS/Android mobile | **T3 Connect** (LAN + Tailscale + Cloudflare relay, auto-balance threads across machines) | Auto-created fake stand-ins, disabled discovery, no live Pilot status | **Nova Mesh (T3 Connect-grade): LAN mDNS + Direct QUIC + built-in free relay/mailbox, Machines != Pilots** |
| **Persistent Teammates (Pilots)** | **Grokbot**: named persistent coworkers with own workspace, browser & team seats | **OpenBot**: persistent AI teammates with roles, avatars, instructions & multiplayer | Multi-provider thread handoff & `delegate_task` | Rich Pilots + Memory, but identity stripped on remote runs | **UUIDv7 Portable Pilots: identity, memory, skills & live status follow across every machine** |
| **Team & Multiplayer** | Grokbot team seats & org workspaces | Built-in multiplayer: share a project, everyone sees live context & teammates | Solo-focused | Split `store.rs` vs `peers.db`, one-way channel sync, `n<id>` collisions | **Unified Room Engine: invite people or Pilots to any thread/channel with zero friction** |
| **Pages, Artifacts & Right Pane** | **Cursor 3 Agents Window**: isolated right-side tabs per conversation + Design Mode browser | File sharing + browser control | Diff / Files / Terminal / 1-click PR | 4 broken open paths, single PagePanel, artifact key discarded | **Per-Room Isolated Multi-Tab Stage (Diff, Pages, Files, Terminal, Browser, PR) persisted by `ArtifactId`** |
| **Observability & Thinking** | 8 parallel subagents, plan-first workflow, rewindable workspaces | Shared progress feed & approvals | Live plan + tool walkthrough, checkpoints, 1-click diff/PR | `Steps::Closed`, Activity & Mission Control deleted, Cost removed | **Live Thinking Walkthrough + Command Center (Fleet, Machines, GitHub PRs/Actions, Usage & Cost)** |

---

## 4. The Hyper-Optimistic Nova v2 Architecture Blueprint

```mermaid
flowchart TB
    subgraph UI["GPUI Native Shell (60fps, Zero Blocking SQL)"]
        SB["Compact Sidebar\nProjects/Branches | Rooms | Active/Waiting/Settled"]
        CC["Command Center\nFleet | Machines | GitHub PRs | Usage | Memory | Docs"]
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
1. **UUIDv7 everywhere:** Replace auto-increment `i64` thread IDs and `handle_of(name)` Pilot slugs with stable UUIDv7s (`RoomId`, `PilotId`, `ArtifactId`, `DeviceId`). Eliminate `sync_uids` random-hex mapping entirely — a Pilot or Room has the *exact same* ID on every computer and for every teammate.
2. **Explicit `RoomKind`:** Replace overloaded `kind="project"` + `app_kv` DM tags with a first-class enum: `RoomKind::{CodeThread, Channel, PilotDM, PersonDM}`.
3. **Single Unified Room & Roster Store:** Merge the split `sequence.db` vs `peers.db` chat model into one `rooms` + `room_members` + `room_events` log.
   - A local room and a shared room are the **same object** — inviting a person (`+ Add People or Pilots`) simply appends a `MemberAdded` event and attaches the peer replication stream.
   - Owner messages, friend messages, and Pilot turns all flow through the **exact same** `room_send` pipeline — zero one-way bridges, zero `n<id>` integer collisions, zero `PeerView` vs `ThreadView` divergence.

### Pillar 2 — Zero-Friction Device Mesh & True Cross-Device Pilots
1. **Separate Machines from Pilots:**
   - **Stop auto-creating fake device Pilots** (`device_teammate`). A linked Mac mini, Windows PC, or Linux server is a **Machine** (an execution target with online status, transport badge `LAN / Direct QUIC / Relay`, CPU/RAM, and active runs).
   - **Stop auto-backfilling every thread as cluttered read-only copies.** Instead, remote threads appear cleanly under their **Machine / Project** in the sidebar (or in the **Machines** tab) and can be **steered, approved, or continued remotely** with one click.
2. **Portable Pilot Identity on Remote Execution:**
   - Include the full signed `PilotEnvelope` (`pilot_id`, `profile_block`, `instructions`, `model`, `effort`, `mode`, `skills`, `memory_slice`, `work_folder`) **inline** inside the run request frame (killing the out-of-band `device_ask_placed` race and the `hosted == true` asymmetry bug).
   - Sync live Pilot status (`Idle | Thinking | Running tool | Waiting for you`, active `room_id`, `device_id`) over the lightweight presence stream so every device sees every Pilot's live activity for free.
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
3. **Fix Agent Page Creation:** Make `show(kind="page")` and `artifact(kind="page")` go through one unified `publish_artifact()` path that defaults `open: true`, emits `room://open_artifact { room_id, artifact_id }`, and bubbles sub-thread artifacts up to the parent Pilot DM's Stage automatically.
4. **Unified `+` Tab Menu & Clean Sorting:** One `+` button on the Stage tab bar (`Changes`, `Files`, `Terminal`, `Browser`, `Preview`, `New Page`), plus a sortable artifact drawer (`Newest | Name | Kind | Pilot`) inside Docs and Pilot Library.

### Pillar 5 — Observability Command Center (Solo Founder -> Team)
Restore and elevate Nova's observability into a single top-level **Command Center** (one click or `Cmd+1` from the sidebar):
- **Fleet (Live Runs & Needs You):** Every running Pilot and coding thread across all machines, live step ticker, one-click Approve / Steer / Stop, and queued turns.
- **Machines:** Visual topology of `This Mac`, `Mac mini`, `studio-pc`, `Linux server` — transport badge (`LAN Direct` / `QUIC` / `Relay`), latency, active Pilots, running worktrees, and one-click `Link a computer` / `SSH server`.
- **GitHub & PRs:** Cross-repo open PRs created by your threads/Pilots, live GitHub Actions check status, failing log preview, and 1-click Merge / Fix CI.
- **Usage & Cost:** Restore **Cost ($)** alongside Tokens & 5h Plan Limits, broken down by Provider, Model, Pilot, and Machine.
- **Memory & Docs:** Keep the strong foundation you already like, upgraded with direct Stage opening and clean sorting.
- **Live Thinking Walkthrough:** Default coding & Pilot threads to a crisp **compact live thinking stream** while working (showing current reasoning + tool pills in real time), smoothly folding into a clean expandable summary chip once settled.

### Pillar 6 — Cursor / Grok-Inspired Clean UI & Project/Branch Sidebar
- **Compact, High-Signal Visual Hierarchy:** Neutral obsidian dark surfaces (`#0c0c0e` sidebar, `#111113` canvas, `#18181b` cards, `#26262a` hairlines) and crisp paper light mode; reduce sidebar row height from `60px` to `32–36px` with tight typographic hierarchy (`13px` titles, `11px` mono branch/diff metadata).
- **Project / Branch Sidebar Mode (T3 Code ergonomics):** Toggleable top pill:
  - **Code view:** Grouped by **Project / Repo** (collapsible), showing each thread with its `branch`, `+30 -5` diffstat, machine dot, and status (`Working`, `Needs you`, `PR ready`, `Settled`).
  - **Workspace view:** Compact **Pilots**, **Channels**, **Direct (People)** — with live cross-device Pilot status dots.
- **First-Class Status Filters:** Replace the invisible `opacity(0.0)` hover icon with explicit compact filter pills at the top of the sidebar: **`Active` | `Waiting` | `Settled`** (always 1 click away!).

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
| **Phase 4** | **Nova v2 Shell, Project/Branch Sidebar & Command Center** | Ship Track 0 UI System into `native/shell` & `native/scenes`: compact 34px `Code` (Project/Branch) + `Workspace` sidebar, explicit `Active | Waiting | Settled` pills, Live Thinking Walkthrough, and top-level **Command Center** (`Cmd+1`: Fleet, Machines, GitHub & PRs, Usage & Cost, Memory & Docs). | `node scripts/v2-checks.mjs --strict` (`6/6`), light + dark `verify-nova` screenshots, and solo-founder + 2-computer paired walkthroughs green end-to-end. |

