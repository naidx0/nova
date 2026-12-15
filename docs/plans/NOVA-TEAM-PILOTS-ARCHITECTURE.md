<!-- audience: public -->
# Nova v2: Unified Engineering & Cross-Functional Team Pilots Architecture

> **Purpose:** Bring **Engineering, Product, Design, and GTM/Ops** together inside **one calm, local-first workbench** — built on Nova's existing Rooms, Portable Pilots (`pilot_uid`), Connectors (`connectors.rs`), Routines, Artifacts, and Device Mesh — instead of scattering work across eight disconnected SaaS bots.

---

## 1. Mental Model (Strict Boundaries)

| Concept | Identity | Lifetime & Memory | Where It Lives in UI | Visual Identity |
|---|---|---|---|---|
| **Pilot** | `pilot_uid` (UUIDv7), `@handle`, portable via `.nova-team.json` | Persistent teammate with isolated layered memory (`matememory.rs`), routines, and scoped connectors | Workspace Channels (`@handle`), Activity (`Route to`), Pilot DMs, Customize (`Routines`), Command Center `Needs you` (only when a Pilot actually raised an approval) | **`open-bot-avatar`** geometric bot (`100x100` SVG `body.path` + minimal eyes, calm reactive states, zero dither) |
| **Coding Subagent** | Ephemeral child run ID | Scoped to one coding thread; zero persistent teammate memory | Inside the thread's Subagent Inspector and Overview `Running` list | Uniform `ring` spinner + model label |
| **Computer (Machine)** | `KeyId` (`DeviceId`) | Compute host running locally signed-in CLIs; bills its own owner (`Machine != Pilot`) | New Thread picker, Overview `Environment`, Command Center `Machines`, Settings `Computers & Mesh` | Monochrome Phosphor device glyph (`laptop`, `desktop`, `hard-drives`) |
| **Person** | Member `KeyId` | Human owner, member, or guest (fail-closed permissions) | Workspace Channels, People DMs, Room Members popover | OXYN-style geometric/dithered ASCII PFP (never plain letter circles) |

---

## 2. Starter Team Packs (Installable via `.nova-team.json`)

Because Pilots are portable, token-free definitions (`pilot_uid` + role + instructions + required connector slugs + routines + `open-bot-avatar` mark), a solo founder or full team can install a starter pack in seconds and commit `.nova-team.json` to git with zero secrets leaked.

### Engineering Pack
| Pilot | Handle | Real Tools & Connectors | Core Routines & Triggers | Fail-Closed Gate |
|---|---|---|---|---|
| **PR Bot** | `@pr-bot` | GitHub (`pr_read`, `pr_diff`, `pr_comment`, `pr_checks`), git worktree, test runner via `MachineCapabilities` | On PR open or push: runs targeted checks on the fastest linked machine, posts a concise diff review and check tally in `#engineering` or the PR thread | Never merges or force-pushes without owner approval |
| **Shipper** | `@shipper` | GitHub Releases, git tags, CI status, changelog builder | Pre-release checklist artifact, verifies footprint and verification gates, drafts release notes | Tag, publish, and deploy always ask |
| **On-Call** | `@oncall` | Sentry / Logs MCP, GitHub commits, alert email (`Read`), Linux server slot | On error spike: correlates stack trace against recent commits, opens an isolated repro worktree thread, posts incident timeline in `#ops` | Restart, rollback, or prod shell always asks |
| **Scout** | `@scout` | Repo search, Workspace & Team Memory, `AGENTS.md` / `CORE-API.md` / TLA+ specs | Audits PRs for architecture and contract drift; answers codebase questions in channels | Read-only by default |

### Product, Design & Founder / GTM Pack
| Pilot | Handle | Real Tools & Connectors | Core Routines & Triggers | Fail-Closed Gate |
|---|---|---|---|---|
| **Inbox** | `@inbox` | Gmail (`read_email`, `search_emails`, `list_email_labels`, `draft_email`, `modify_email`, `send_email`), Calendar MCP | Morning digest artifact in Pilot DM, labels urgent customer or partner threads, prepares reply drafts | `send_email` always asks (`AUTO_ASKS`) |
| **Product** | `@product` | Linear / GitHub Issues, support inbox (`Read`), Workspace Memory | Weekly customer signal synthesis + structured spec artifact with 1-click **Start coding thread** handoff | External issue edits scoped |
| **Design QA** | `@design` | Local Browser/Preview, Playwright light + dark shots, `nova-design` skill | Checks preview builds for WCAG AA contrast, spacing, and token parity; drops visual diff artifacts in `#design-review` | Read-only + artifact output |
| **Writer** | `@writer` | Merged PRs / git history, Docs, blog & social draft connectors | Turns real merged PRs into accurate changelogs, release posts, and customer updates | External publish always asks |

---

## 3. One Cross-Team Loop (Zero Copy-Paste Across SaaS Bots)

```mermaid
flowchart LR
    Inbox["@inbox (Gmail Read/Draft)"] -->|"Flags customer bug"| Product["@product (Spec Artifact in #launch)"]
    Product -->|"1-click Start coding thread"| Code["Coding Thread + Parallel Subagents"]
    Code -->|"Opens PR"| PRBot["@pr-bot (Tests on linux-01 + Diff Audit)"]
    PRBot -->|"Checks green"| Design["@design (Light/Dark QA Artifact)"]
    Design -->|"Verified"| Shipper["@shipper (Release Gate in Command Center)"]
    Shipper -->|"Approved & merged"| Writer["@writer + @inbox (Changelog + Customer Reply Draft)"]
```

Every handoff stays inside Nova's single `rooms` + `room_stage_tabs` + `artifacts` graph. No separate dashboards, no duplicated memory, and no stale marketing copy diverging from shipped code.

---

## 4. Real-Time Tool & Connector Setup (`crates/core/src/connectors.rs`)

Nova already enforces per-tool scopes (`Read`, `Draft`, `Write`, `Send`) in `crates/core/src/connectors.rs` (including `GMAIL_TOOLS`: `read_email`, `search_emails`, `list_email_labels`, `draft_email`, `modify_email`, `send_email`) and per-Pilot grants via `connector_set("teammate:{id}")`.

When a Pilot is created or invoked and needs an unconfigured tool (for example, `@inbox` needing Gmail or `@pr-bot` needing GitHub):
1. **Inline Setup Card:** The Pilot renders a compact Setup Card directly in the chat or Details panel (`@inbox needs Gmail` / `@pr-bot needs GitHub`).
2. **Real-Time Connect:** User clicks **Connect** (binds existing local CLI, OAuth flow, or Stdio / Streamable HTTP MCP server; credentials live strictly in the OS credential store via `seq-vault`, never in repo files).
3. **Scoped Trust Policy:** User confirms scope rules right on the card:
   - Gmail example: `Read & Search: Auto`, `Draft replies: Auto`, `Send email: Always ask`.
   - GitHub example: `Read diffs & run checks: Auto`, `Comment on PR: Auto`, `Merge PR: Always ask`.
4. **Immediate Resume:** `connector_set("teammate:{id}")` grants the scoped tool and the Pilot resumes its turn immediately with zero restart.

---

## 5. Unified `<sequence>` System Prompt & Backend Roadmap

To keep local and remote (`SignedPilotEnvelope`) Pilot turns 100% consistent:
1. **Single 8-Section Prompt Assembler:** Shared by local `profile_block` and remote `runner::plan` (prefix-cache stable):
   - Identity & Role -> Voice & Done-When -> Instructions & Repo Rules -> Allowed Tools / Connectors / Skills -> Bounded Memory Slice (`<` escaped, deterministic order) -> Workspace Roster -> Remote Execution Constraints -> Fail-Closed Approval & Guest Security Rules (`Min(host, pilot, ask)`).
2. **Six Concrete Backend Wiring Steps (from `.audit/pilot-system-v2-spec.md`):**
   - Populate `memory_slice` and `origin_thread` in `Machine::ask_envelope`.
   - Unify local and remote `<sequence>` system prompt assembly.
   - Add `Auto-route` machine selection using cached `MachineCapabilities` (`installed_providers`, `known_repos`, `ram_free_mb`, slot load).
   - Add `pilot_require_connector` / `pilot_grant_connector` real-time setup commands wrapping `connectors.rs` + `connector_set("teammate:{id}")`.
   - Support `open-bot-avatar` JSON/SVG geometry (`body_path` + `eyes`) in `native/kit/src/marks` and `pilots.rs`.
   - Wire the 5-step Typeform Create Pilot flow (`Name -> Mark & Color -> Function & Brain -> Tools & Routines -> Confirm`) and rich Pilot Details panel (active code threads, recent artifacts, routines with `Run now`, scope-filtered memory cards, `.nova-team.json` export).
