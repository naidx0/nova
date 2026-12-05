# Sequence Nova architecture

Sequence Nova is a desktop harness for agent CLIs (Claude Code, Codex, Gemini CLI, Grok, Cursor agent). The harness owns the things that should outlive any one agent: threads, memory, usage, approvals and context. Agents are plain child processes.

Goals, in order: low latency, small footprint, robust context handling, memory shared across agents, any agent CLI, very few clicks, pixel-faithful to the Good Company brand book.

## Layout

Every crate, module, UI file and script has a one-line purpose in `docs/CODEMAP.md`, and `scripts/codemap.test.mjs` fails when one is missing there. This section is the shape; the codemap is the index.

```
Cargo.toml              workspace (release: opt-level z, LTO, strip, panic=abort; the app in native/ unwinds)
crates/core             sequence-core: pure Rust library, no app-shell dependency, about 50 modules
  event.rs              event protocol + adapters for Claude stream-json and Codex JSON
  runner.rs             spawns a CLI, streams stdout lines as typed events, stop = process-group kill
  approval.rs           permission modes (Ask/Auto/Skip), the approval hub, the shell reader that judges commands
  store.rs              SQLite (rusqlite, WAL): threads, messages, notes, usage, rules, and most tables below
  context.rs, compact.rs, recall.rs   what a turn is told: budgeted history, compaction, recalled notes
  memlayers.rs          layered memory (owner, layer, grants, durability); used by bots
  bots.rs, scheduler.rs, tickets.rs, factory.rs   proactive bots, durable schedules, the software factory board
  groupchat.rs, teammates.rs, members.rs, workspaces.rs   group chats, AI teammates, project members, workspaces
  proof.rs, proofdb.rs  the Trace page's proof records
  (the rest: docs/CODEMAP.md)
crates/daemon           `seqd`: headless runner, `mcp-approve`, `mcp`, `brief`, `connector-run`, `gate-hook`, `ticket`, and JSON subcommands (accounts, usage, clis, demo)
crates/seq-providers    Session trait; Claude stream-json, Codex app-server and ACP drivers, failover, model discovery
crates/seq-accounts     multiple accounts per provider, isolated config homes, thread pins
crates/seq-usage        incremental JSONL usage ingest, 5 h blocks, limits, pricing, rollups, habits
crates/seq-clis         agent CLI detection, latest versions, updates with rollback and pin
crates/seq-mcp          rmcp harness MCP server (tool list: docs/CORE-API.md "Harness tool set")
crates/seq-peer         peer group chats: signed envelopes, roles, sealing, codes, transports (ws, iroh)
crates/seq-relay        `seq-relay`: tiny self-hostable WebSocket relay for peer chats (stores nothing)
crates/seq-vault        this machine's secrets in the OS credential store (never a file)
crates/seq-http-bridge  Streamable HTTP MCP client for HTTP connectors; app process only
crates/seq-guards       tests that scan the tree for repo rules; no dependencies
native/               the product shell: the native GPUI app (`sequence`), its kit, scenes and data crates
tests/fixtures/fake-agent   fake CLI emitting realistic JSON lines, with both approval transports
shots/                  screenshots and pixel diffs
```

Invariants, stated as absences (each has a test or a build rule that fails when it breaks):
- `core` and every `seq-*` crate have no dependency on the app shell (AGENTS.md, hard rule 9). `seqd` links no network crate (`crates/seq-guards/tests/guards.rs`).
- No code opens credential or token files, and this machine's secrets are never written to a file (`no_token_reads.rs`, `seq-vault`).
- No approval is decided outside `ApprovalHub` in `core/approval.rs`; the drivers only forward the question and the answer.
- No account is chosen or rotated automatically: accounts switch only when the person says so (AGENTS.md, hard rule 6).

The shell is deliberately thin about decisions. Everything that matters is in `core` so the daemon, the app and tests share one implementation, and agents keep running without the window (`seqd run ...`).

See `AGENTS.md` for build and rules, `docs/CORE-API.md` for the contract between core, shell and UI (one section per feature), and `docs/INDEX.md` for the doc map. Status lives in git, the PRs and the tests, not in a doc.

## What lives in core

These purposes follow each module's opening comment. The first table covers the protocol, run lifecycle and durable records; the second covers product features and presentation helpers.

| Module | Purpose |
|---|---|
| `approval.rs` | Permission modes, approval broker and transports. |
| `event.rs` | Normalizes agent CLI lines into the event protocol. |
| `runner.rs` | Spawns an agent CLI and streams stdout as typed events. |
| `runs.rs` | Keeps approval sinks and stop handles distinct per run. |
| `store.rs` | SQLite store for threads, messages, memory and usage. |
| `runlog.rs` | Append-only per-thread JSONL log for continue-by-retrieval. |
| `context.rs` | Budgets prompt context across memory and message history. |
| `compact.rs` | Compacts history sent to a fresh vendor session. |
| `recall.rs` | Selects and budgets remembered notes for a turn. |
| `memlayers.rs` | Layered memory, grants, durability and budgeted recall. |
| `memreader.rs` | Shared reading contract over the memory stores. |
| `tickets.rs` | Factory ticket stages, transitions and history. |
| `skills.rs` | Reads skill names and descriptions from SKILL.md headers. |
| `profiles.rs` | Reads factory agent profiles and repository overrides. |
| `providers.rs` | Registry of agent CLI models and effort levels. |
| `artifacts.rs` | Stores versions of agent-produced artifacts and line diffs. |
| `proof.rs` | Builds evidence-based proof records for the Trace page. |
| `proofdb.rs` | Stores scrubbed, capped tool-step output for traces. |
| `factorystore.rs` | Selects which database stores factory tickets. |
| `brain/` | Imports personal transcripts and memory for read-only queries. |
| `bots.rs` | Runs scheduled proactive bots and approval-gated proposals. |
| `bots/outward.rs` | Prepares outward cleanup steps for human approval. |
| `bots/sources.rs` | Read-only sources from GitHub and Nova threads. |

| Module | Purpose |
|---|---|
| `brand.rs` | Keeps the product name in one place. |
| `canvas.rs` | Stores the per-project Canvas items and their order. |
| `chatinvites.rs` | Tracks pending invitations to chats. |
| `connectors.rs` | Registry and launch wrapper for the person's MCP servers. |
| `control.rs` | Stores project caps, automations, research launches and gates. |
| `detect.rs` | Detects agent CLIs on PATH. |
| `diffstat.rs` | Reads a branch's change summary for the factory page. |
| `factory.rs` | Builds the factory board view over tickets. |
| `failover.rs` | Decides cross-agent failover when plan usage runs out. |
| `fakeguard.rs` | Prevents fake CLI runs from using the person's data. |
| `fsx.rs` | Bounded reads of potentially hostile files. |
| `gatehook.rs` | Runs configured project gates from git hooks and spools results. |
| `group.rs` | Defines group members, usage attribution and message envelope. |
| `groupchat.rs` | Group chats with AI teammates. |
| `habit_review.rs` | Weekly habit review automation template. |
| `inbox.rs` | Durable handoff inbox for agents in a chat. |
| `ipc.rs` | Local IPC between seqd MCP and the harness process. |
| `location.rs` | Session location: local or planned cloud. |
| `mate_tasks.rs` | Assigns control-plane tasks to an AI teammate. |
| `matememory.rs` | Stores a teammate's memory across chats and workspaces. |
| `memberrelay.rs` | Mailbox relay and client for project invitations. |
| `members.rs` | Project member roles and shared AI teammate profiles. |
| `mychats.rs` | Read-only, redacted access to a person's own chats. |
| `naming.rs` | Prepares and cleans a chat title suggestion. |
| `people.rs` | Defines contacts, project members and AI teammate reach. |
| `process.rs` | Process configuration shared by helper-command launchers. |
| `projectfiles.rs` | Reads and writes the fixed set of project instruction files. |
| `router.rs` | Chooses an agent, model and effort for Auto. |
| `rulescope.rs` | Describes the scope of an Always allow rule. |
| `scheduler.rs` | Computes durable occurrences for unattended runs. |
| `settle.rs` | Aggregates configured end-of-run checks into a verdict. |
| `team.rs` | Lets a lead list, read and message its delegated threads. |
| `teammates.rs` | Stores AI teammate profiles. |
| `waiting.rs` | Counts work waiting for the person. |
| `workspaces.rs` | Links projects and repositories in team workspaces. |
| `worktree.rs` | Manages git worktrees for writing side threads. |

## Event protocol

One JSON object per stdout line, tagged by `type` (snake_case). Sequence-native lines parse directly; foreign lines go through adapters; anything else becomes `raw`, so nothing is dropped.

| type | fields | UI |
|---|---|---|
| `session` | session_id, model | agent header (`.who`) |
| `thinking` | text | folded into the summary |
| `step` | kind (search, read, edit, term, web, think, tool), label, target, status (running, done, failed), detail?, added?, removed? | search and read merge into one summary line (`.sum`); others are step lines (`.edit-line`); `running` shows the live line with shimmer |
| `plan` | items | the agent's own to-do list, replaced whole on every update |
| `text` | delta | prose, appended |
| `approval` | id, label, tool | inline approval card (Allow, Reject, Always allow); sidebar status turns orange |
| `approval_resolved` | id, decision | card collapses to one step line: check + "Allowed `cmd`" or x + "Rejected `cmd`" |
| `widget` | kind, data | structured answer blocks (stats, table, chart, checklist, live task card) |
| `artifact` | key, title, path, kind, language, content, version? | the artifacts pane; Claude `Write`/`Edit` calls and any HTML output |
| `memory` | scope, key, body | written to harness memory, not shown |
| `usage` | input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens, context_tokens, context_window | context circle, usage counters |
| `done` | summary | |
| `error` | message | red step line |
| `raw` | line | kept in the log |
| `failover` | from, to, note | the thread moved to another agent because the first hit its plan limit (only when the project allows it) |
| `exit` | code, duration_ms, stderr_tail | always last; the turn folds: agent header, then "Worked for Ns" (four-square mark, chevron expands the steps), then the answer |

Adapters: Claude Code `--output-format stream-json` (`system`, `assistant` text, thinking and tool_use mapped to step kinds, `result` usage); Codex `exec --json` (`item.completed`, `turn.completed`) and Codex app-server notifications (`item/completed`, `thread/started`, `turn/completed`, `item/agentMessage/delta`).

Transport to the UI: a channel of `AgentEvent`s per run (ordered, no global event bus). The UI reducer is pure and only touches the tail of the item list.

## Permission modes and approvals

Modes: **Skip** (Full access, full autonomy: nothing asks, like Claude Code's bypass permissions; a delete, a push, a connector send, a credential read all run at once), **Auto** (Auto asks before it deletes, pushes, publishes, sends email, goes online, runs a command it does not know, calls a connector, edits outside the folder or uses your screen. `approval::AUTO_ASKS`), **Ask** (Ask first: anything not read-only asks). New Pilots start at full autonomy (`PilotDefaults::default` in `crates/core/src/pilots.rs`, the `permission` default in `crates/core/src/settings.rs`), and so do new chats (`box_mode` in `native/scenes/src/chat/turn.rs`). Shift+Tab cycles in the composer.

Full autonomy has no guardrails: the `ask_before` words (a Pilot's **Always ask before**, Home's **Ask before** guardrails, a folder's own policy) do not apply to a Skip run of the person's own or to a Full access Pilot's run (`pilot_hold` in `crates/core/src/approval.rs`, `pilots::ask_before`), and the app does not show them for it; they stay saved and apply again outside full autonomy. What still binds it: a team workspace's admin policy (a ceiling below Skip turns full autonomy off for every class, in `ApprovalHub::run_on_its_own`; a personal workspace has none), a run another machine started (a friend's prompt, a paired computer), which keeps the floor, AGENTS.md rules 6 and 7 (a Full access Pilot in a chat whose mode asks still asks before a credential read such as an ssh key, a CLI's login or an account's home under `.sequence/accounts`; an unreachable UI means deny). A Skip run reads a credential location without asking, as it always has: a shell command already has that reach in that mode, and rule 6 binds Nova's own code, which never reads one. An agent's own question to the person (`VENDOR_ASKS`, leaving plan mode) and a browser sign-in the person does themselves are questions, not permissions, and wait in every mode. Under Home's **Pilots decide** switch every Pilot's run is on its own (`apply_setup` in `crates/seq-shell/src/live.rs`), a Pilot set to Ask first included; a Read only Pilot, and one whose permission this build does not know, stay Read only.

Every tool call is classified (`Read`, `Edit`, `SafeTerm`, `Term`, `Web`, `Destructive`, `Control` for computer use, `Connector` for the person's own MCP servers) and the mode decides Allow or Ask. `crates/core/src/approval.rs` holds the classes and the rules. "Always allow" stores one rule (`approval_rules` in the store, loaded at start) with the scope the card picked: the Pilot that asked (`@<pilot id>/<key>`) or every Pilot, agent and run, existing and new (the bare key). A rule is keyed by tool plus the first two words of one plain command (it answers that command with other arguments), else the exact command the card showed (a command with more in it, or one that runs code or sends data); a destructive command, an edit outside the run's folder or into `.git`, a path on another machine and a network command keep the exact call (an edit's tool and paths), and a connector send keeps its own send rule; an exact rule names everything its check read (paths joined to the run's folder, an edit's `grantRoot`, a Glob's pattern), and a call with no such rule keeps none. That call is not asked again, and the agent hears a plain allow: the hub is the only keeper of a rule, never the CLI's own grant for the session, so Remove in Settings takes it back. It is a yes for that call only, saving no rule, for a credential read (Nova never keeps a standing yes to read a sign-in), a call after the run read outside content (a connector send too), a call the Pilot's own words ask before, a call the team workspace's cap asks for, and any run another machine or person started; the card says so and offers no Always allow. The hub fails closed: an unreachable UI means deny.

Three paths reach the same `ApprovalHub`:

1. **Claude Code in the app** (`seq-providers/src/claude.rs`). Launched with `claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages --permission-prompt-tool stdio`. A reply's words stream as partial messages (`stream_event` text deltas), coalesced in 50 ms windows into one text event each; the whole block that follows adds only what the deltas did not carry. Claude sends a `can_use_tool` control request on the same stream, the hub blocks until the human answers, and the driver replies allow (with `updatedInput`) or deny (with a message). No MCP server is involved and no mode flag is passed: Skip is the hub's policy, not a CLI flag.
2. **Claude Code through `seqd mcp-approve`** (the older transport, still used by `runner.rs` and `seqd brief`). Launched with `--mcp-config '{"mcpServers":{"seq":{"command":"<seqd>","args":["mcp-approve","--socket",S,"--run",R]}}}' --permission-prompt-tool mcp__seq__approve`. Claude spawns `seqd mcp-approve`, a stdio MCP server exposing one tool, `approve`, which asks the hub over a socket.
3. **Codex.** Launched as `codex app-server` (JSON-RPC over stdio). The driver runs the handshake (`initialize`, `thread/start`, `turn/start`) and answers `item/commandExecution/requestApproval`, `item/fileChange/requestApproval` (and the v1 `execCommandApproval`, `applyPatchApproval`) on stdin with `accept`, `acceptForSession` or `decline`. Only what Codex asks past its own sandbox reaches the hub. The stdout pump never blocks while a human decides.

The hub mirrors each ask and answer into the run's event stream as `approval` and `approval_resolved`, so the chat card and the sidebar status come from the same events.

Note: `seqd mcp-approve` (`serve_mcp_stdio` in `core/approval.rs`) is a small handwritten JSON-RPC loop (initialize, tools/list, tools/call, ping) with no extra dependencies. The harness server that agents use for everything else (tools: docs/CORE-API.md "Harness tool set") is the `rmcp` server in `crates/seq-mcp`.

## Data model (SQLite, WAL)

The first tables, as they were drawn at M1 (the columns shown are still there; the schema has since grown by migrations to version 28, `SCHEMA_VERSION` in `store.rs`, which is the source of truth):

```
threads(id, title, agent, status, parent_id -> threads, created_at, updated_at)
messages(id, thread_id -> threads, role, kind, body JSON, created_at)   index (thread_id, id)
memory(id, scope, key, body, source_agent, updated_at, project, chat_id, thread_id, kind, is_global)   unique (scope, project, key)
usage(agent, day, runs, input_tokens, output_tokens, cache_read_tokens, cache_creation_tokens)   pk (agent, day)
```

- `parent_id` is for side threads (delegation, `team.rs`). Messages are paged by keyset (`id > after_id`), matching the virtualized list.
- Notes (the `memory` table) are harness-owned. Any agent can write one (a `memory` event or the `memory` tool) and a turn is given only the notes it may see: its project's, its chat's, and the global ones. `scope` is a label, not an access rule.
- A second, layered memory store (`mem_entries` and friends, `memlayers.rs`) holds what bots remember; chat turns do not read it yet.
- Usage counters are per agent per day, the basis for the usage home. The rest of the tables (artifacts, approval rules, workspaces, teammates, tickets, proof steps, bots) are created in `store.rs` and the modules that own them.

## Context handling

A fresh vendor session's prompt is `context::pack_turn(history, memory, request)`: the thread's compacted history (`compact.rs`, rule-based, older turns folded into digests), then the turn's recalled notes (`recall.rs`: pinned, then the notes the request's words rank, then the newest few), then the request. The memory block is capped at 4 KB (`recall::memory_bytes`, at most an eighth of the budget in bytes) and is the same text for the same store and prompt, so the prefix stays cache-friendly. A warm session that continues gets only the notes that changed, and no history. `context::pack` (memory first, then the newest messages that fit, with a note of how many older ones were left out) remains the budgeting routine under the failover handoff `pack_handoff`. The estimate is about 4 bytes per token, which is enough for budgeting and needs no tokenizer. The context circle shows `usage.context_tokens / context_window`.

## UI

- The native kit (`native/kit`) renders the screens; the design tokens come from the Good Company brand book (`docs/brand/concepts/good-company/`), which wins where the kit disagrees.
- Scene review uses the native shot mode: `sequence --scene <id> --theme light|dark --shot <png>`.
