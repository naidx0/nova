# Codemap

One line per crate, module and script: what it owns, so a reader can find where a thing lives without opening the tree. The list of what exists is generated from the tree and checked by `scripts/codemap.test.mjs`; the purposes are written by hand. For the rules, read `AGENTS.md`; for the contract between the layers, `docs/CORE-API.md`. For what is inside the files — defs and imports per file, most-imported first — `.sequence/map.md` is the generated symbol map; `node scripts/repomap.mjs` refreshes it.

Keeping it true: `node scripts/codemap.mjs` reports what is missing or stale, `node scripts/codemap.mjs --update` adds new rows with the purpose "TODO" and drops rows for things that are gone (written purposes are kept), then replace each TODO with a line. A test fails while a crate, module or script is missing here, a row names nothing, or a purpose is still TODO. A file named `x.test.mjs` tests `x.mjs` and has no row of its own; a Rust file `x.rs` beside a folder `x/` is one module.

## Top-level folders

| Path | Owns |
|---|---|
| `.cargo/` | cargo configuration for the workspace |
| `.claude/` | Claude Code skills for this repo (procedures for verification, UI parity, Rust workflow and the rest) and the nine factory agent profiles in agents/ |
| `.config/` | cargo-nextest settings for the root workspace (no retries; timing tests run alone) |
| `.github/` | CI and release workflows |
| `app/` | retired Tauri shell: only the app/ui npm manifest stubs remain (hosted-Pages install compat, #387) |
| `assets/` | icons and brand marks shared by the desktop app |
| `crates/` | the Rust workspace members, one folder per crate |
| `deploy/` | deployable services that are not the app: the hosted member relay Worker (`deploy/member-relay`), the mailbox Worker template a person deploys to their own Cloudflare account (`deploy/mailbox`), and Nova Connect (`deploy/nova-connect`): seq-idd on D1 and seq-relay on a hibernating Durable Object in one Worker, deployable in one click; nothing here is deployed without the owner |
| `desktop/` | Electron parent, isolated preload, React screens and the desktop launch tests |
| `docs/` | plans, the core contract, research, handoffs and the ledger; start at docs/INDEX.md |
| `scripts/` | verification, benchmark, packaging and installer scripts (Node, PowerShell, sh) |
| `site-nova/` | the Nova site and its /app/ web demo, built from the app UI source |
| `site/` | the marketing site (trysequence.app), Vite and React |
| `tests/` | fixtures only: fake agent CLIs, recorded streams, usage logs, HTTP fixtures |
| `tools/` | tools/verify, the parity verifier for the kit's 19 screens and 14 flows |

## Rust crates

| Path | Owns |
|---|---|
| `crates/core/` | sequence-core: events, runner, approvals, store, memory, context, groups; pure Rust, no Tauri |
| `crates/daemon/` | seqd, the headless sidecar: run, mcp, mcp-approve, brief, connector-run, gate-hook, ticket, JSON subcommands |
| `crates/nova-link/` | the native window's way to the engine: starts or joins it, keeps one connection, and turns its messages into `nova-model`'s types |
| `crates/nova-model/` | what the native window (`app/`) shows and what it can ask for: plain types shared by the window and its engine link |
| `crates/seq-accounts/` | accounts per provider with isolated config homes, thread pins and sign-in status |
| `crates/seq-bridge/` | Private loopback JSON-RPC server and event stream for the desktop |
| `crates/seq-clis/` | agent CLI detection, latest versions, updates with rollback and pin |
| `crates/seq-corpus-net/` | the sealed corpus channel between computers: per-key access grants (all or named ACL tags), budget-capped search answers merged across hosts, paged document reads |
| `crates/seq-guards/` | tests that scan the tree for repo rules (no middle dot, no token reads, ToS lint, no network in seqd); no dependencies |
| `crates/seq-http-bridge/` | Streamable HTTP MCP client for HTTP connectors; lives in the app process only |
| `crates/seq-id/` | the optional Sequence account registry (coordination, never data): persons, email-code and provider-claims sign-in, machine-key attestations, admit/revoke by a trusted computer; holds no private key and no payload |
| `crates/seq-idd/` | `seq-idd`: the account registry served over HTTP on loopback (TLS proxy in front): code sign-in, attestation, admit/revoke, sign-out; sendmail or log mailer; its Worker twin is deploy/nova-connect/src/idd.js, which must keep the same calls |
| `crates/seq-mcp/` | rmcp harness MCP server (approve, delegate, await, memory, run_search, run_read, artifact, show, browser, computer) and its in-process host |
| `crates/seq-peer/` | peer group chats: signed envelopes, roles, sealing, codes, friends, transports (WebSocket, iroh) |
| `crates/seq-providers/` | provider sessions for agent CLIs: Claude stream-json, Codex app-server, Pi RPC and ACP drivers, failover, model discovery |
| `crates/seq-relay/` | seq-relay, the self-hostable WebSocket relay for peer chats; stores nothing; its Worker twin is deploy/nova-connect/src/relay.js, which must keep the same protocol |
| `crates/seq-remote/` | phone and browser access: pairing, the end-to-end encrypted link over public relays, and its WebAssembly client |
| `crates/seq-shell/` | desktop engine API, events and runtime used by the Rust bridge |
| `crates/seq-sync/` | device sync of the memory op log between a person's computers: version vectors, signed chain heads, batches over the circle's sync channel; no network code of its own |
| `crates/seq-usage/` | usage and limits from the CLIs' own logs: incremental ingest, 5 h blocks, pricing, rollups, habits |
| `crates/seq-vault/` | this machine's own secrets in the OS credential store, never a file |

## crates/core/src: modules

| Path | Owns |
|---|---|
| `crates/core/src/accounts.rs` | every connected account per provider for Settings > Providers: how it was connected, the one default, the narrower overrides |
| `crates/core/src/activity.rs` | the Activity view's feed: mentions, replies, reactions, pending approvals and handoffs, newest first, and marking its threads seen |
| `crates/core/src/agent_commands.rs` | an agent's own slash commands and mode as it reported them (ACP), cleaned and kept per agent and folder and per thread under `agentmenu.`, and whether a message is one of its commands |
| `crates/core/src/agent_slots.rs` | the app-wide cap on running agent CLIs, sized from cores and RAM: slots held per CLI, a depth reserve so every tree finishes, waiting turns, and the warm-pool size |
| `crates/core/src/applink.rs` | in-app addresses a generated card may point at (`sequence://settings/<page>`, `sequence://setting/<key>`): parsed and checked, opened only when the person presses one |
| `crates/core/src/approval.rs` | permission modes (Ask, Auto, Skip), the approval hub (a call judged by tool name and the run's seat, never by its command) and the read only refusals; its folder `approval/` holds the parts split out of it |
| `crates/core/src/artifacts.rs` | artifacts agents produce (file writes, HTML): versions per key and line diffs |
| `crates/core/src/asks.rs` | a form card: its fields (pick, picks, text, toggle; no secret field) and the person's answers, checked before either is stored; the approval question a card shows (`ApprovalRequest`, `label_for`) and the paths an edit names |
| `crates/core/src/brain/` | the personal brain: Claude Code transcripts and memory files imported into brain.db with author tags and redaction, and the rule-based `query_user_brain` answer |
| `crates/core/src/brand.rs` | the product name in one place, with a test that every copy of it agrees |
| `crates/core/src/canvas.rs` | the Canvas: one surface per project holding notes, files, images, apps and artifacts in the person's order |
| `crates/core/src/changes.rs` | the store's change hook: what changed for the chat screens and the event a shell emits for it |
| `crates/core/src/chatapi.rs` | the chat back ends as JSON commands (`seqd chat`): one name and argument object in, JSON or `{ code, message }` out |
| `crates/core/src/chatinvites.rs` | invites into a chat: an invited person is not a chat member until they accept, and the invite writes one room guest and one room event |
| `crates/core/src/checkpoint.rs` | a coding thread's checkpoints: the folder's files saved at each turn's start under private refs (50 kept), listed and put back |
| `crates/core/src/compact.rs` | idle brief readiness, context usage and rule-based compaction of the history a fresh vendor session gets |
| `crates/core/src/connectors.rs` | the person's own MCP servers (connectors): one registry for every agent |
| `crates/core/src/connectors_1205_tests.rs` | #1205 tests: every method but protocol and listing needs a scope, a refused notification is dropped, 1 MiB agent and 16 MiB server line caps |
| `crates/core/src/connectors_recheck_tests.rs` | tests for the connector call re-check: the judged object is forwarded, ambiguous or duplicate keys refused |
| `crates/core/src/connectors_rev1259_tests.rs` | PR 1259 review tests: grants read only by default and after the interim flip, scope tables and hints, Never ask needs Send, sends ask |
| `crates/core/src/context.rs` | prompt budgeting: memory first, the newest history that fits, failover handoff packing |
| `crates/core/src/context_handoff.rs` | context handoff: a send on another agent or account hands it the turns it has not seen, the ledger and the record rows |
| `crates/core/src/control.rs` | control plane storage: security caps, automations, research launches, gates and their runs |
| `crates/core/src/corpus/` | the company corpus: source/doc/chunk tables, FTS5 and vector search under ACL readers, grant table, folder/vtt/slack_export/connector adapters, cited budgeted search |
| `crates/core/src/denied.rs` | a CLI's denied calls (Claude Code `permission_denials`) as one plain card each: what, why, and the Settings page that allows it |
| `crates/core/src/detect.rs` | finds agent CLIs on PATH |
| `crates/core/src/diffstat.rs` | what a ticket's branch changed: `git diff --numstat <base>...<branch>`, read-only, 5 s limit, "Branch not found" as an answer |
| `crates/core/src/docs.rs` | the docs index of Home's Docs tab: the newest version of each artifact published in the person's chats and what sits on their project canvases |
| `crates/core/src/envapi.rs` | what one of the person's computers tells the others (the `env` channel's commands): its name and system, its threads, its projects, bounded folder listings and file reads under the roots it shares, never its own data folder or a secret; `thread.rs`: a thread's own pictures, pages, text and artifacts in pages, only inside its folder, and the pictures its own prompts pasted, only from the attachments folder, for the computer showing it |
| `crates/core/src/event.rs` | the event protocol: one AgentEvent per CLI line, with adapters for Claude and Codex JSON |
| `crates/core/src/factory.rs` | the factory board view over tickets: columns, time in stage, what needs the person |
| `crates/core/src/factorystore.rs` | the factory.json setting: which database holds the factory's tickets, checked read-only before it is saved |
| `crates/core/src/failover.rs` | cross-agent failover policy when an agent runs out of plan usage |
| `crates/core/src/fakeguard.rs` | refuses a run with fake agent CLIs on PATH (or SEQ_FAKES) that would use the person's own data folder or chat store |
| `crates/core/src/fsx.rs` | bounded reads of files that may be hostile (FIFOs, devices, huge files) |
| `crates/core/src/gate_suggest.rs` | the checks a project already has (package.json scripts, cargo with or without nextest, go, pytest, make, dotnet, Pester), read from its files and never run, for Settings > Checks |
| `crates/core/src/gatehook.rs` | git pre-push and post-merge hooks that run a project's gates, and the spool back to the store |
| `crates/core/src/ghenv.rs` | which environment variable supplies a GitHub host's token (its name only, never the value), after T3 Code |
| `crates/core/src/goals.rs` | a thread's goal (title, steps with owners and states, pause and stop); the agent's plan stands in without one |
| `crates/core/src/group.rs` | group chat members, usage attribution and the message envelope |
| `crates/core/src/groupchat.rs` | group chats with AI teammates, each replying in the chat's own thread |
| `crates/core/src/habit_review.rs` | the weekly habit review automation template (off by default, propose-only) |
| `crates/core/src/history_detect.rs` | which local agents keep past sessions on this computer (GAPS 602, detect only): every known agent's history folder is listed by directory entry and size alone (the walk capped at 200k entries or 2 s, `capped` says so) - never a file's contents, a link, or a name a credential may carry; `importable` only for the two `history_import` reads |
| `crates/core/src/history_import.rs` | Claude Code's and Codex's past sessions (ticket 836): only their transcript names in their own session folders are listed and read (bounded streams, never a credential file or a link), into a title, a start time and redacted turn text; what is not the documented shape is skipped and reported |
| `crates/core/src/home.rs` | Home's overview in one read: what runs and finished today, spend, open goals by due date, pilots at work, what waits, newest results |
| `crates/core/src/homeapi.rs` | the Home and Factory back ends as JSON commands (`seqd home`), over the app store, the factory store and the spend |
| `crates/core/src/ids.rs` | portable RFC 9562 UUIDv7 generators, parsers, newtypes (RoomId, PilotId, ArtifactId, DeviceId), and RoomKind classification |
| `crates/core/src/inbox.rs` | durable inbox for handoffs between the agents of one chat |
| `crates/core/src/ipc.rs` | local IPC between seqd mcp and the process that owns the harness (Unix socket, or TCP plus token on Windows) |
| `crates/core/src/jobs.rs` | pinned worktree jobs, bounded check arguments, legal transitions, receipt cursors and check reviews |
| `crates/core/src/legacy.rs` | the pre-rename names accepted for one grace release: old command names, JSON keys and scope prefixes mapped to their pilot forms |
| `crates/core/src/lex.rs` | the shell reader: splits a command line into words and pipeline parts (POSIX and PowerShell) and names the program each part runs |
| `crates/core/src/library.rs` | a Pilot's Library: the docs it wrote and the links it shared, newest first, a link to a listed doc once |
| `crates/core/src/limits.rs` | what a run may do and when it may start: the spend cap, guardrails, runtime settings and the one check at every run start |
| `crates/core/src/location.rs` | where a session runs: local, or cloud (planned, refused with coming_soon) |
| `crates/core/src/mate_tasks.rs` | control-plane tasks assigned to an AI teammate |
| `crates/core/src/matememory.rs` | a Pilot's own memory across chats and workspaces, scrubbed of secrets, kept in the layered store since schema 39 |
| `crates/core/src/memapi.rs` | the memory back ends as JSON commands (`seqd memory`): the turn's brain block and cards, remember, edit, forget, the Memory page's notes, graph and timeline, temporary chats |
| `crates/core/src/memberrelay.rs` | self-hostable mailbox relay and client for project invites between two people's machines |
| `crates/core/src/members.rs` | project members as real shared users: roles and the AI teammate profiles they share |
| `crates/core/src/memembed.rs` | the semantic channel of the layered memory: the Embedder trait, the mem_vec store, the cosine ranking fused into recall |
| `crates/core/src/memfacts.rs` | memory holds facts, not chat lines: after a turn the cheap model's answer about the new exchange becomes typed facts (user, feedback, project, reference) with the line and Pilot they came from, updated or forgotten, never copied |
| `crates/core/src/memlayers.rs` | layered memory, one store for the person and every Pilot (owner, layer, grants, uid, topic, origin, porter recall where the newest correction wins, update on write, durability, code evidence checks, the Memory page data) |
| `crates/core/src/memreader.rs` | one reading contract over the memory stores: a seat and a query in, picks and skips with why out; the turn's numbered brain block and the cards a reply may cite |
| `crates/core/src/memsource.rs` | memory sources: a connector that declares `memory` is searched by the recall of a turn whose agent has it on (hits fused by RRF, marked with the source) and, when its setting says so, sent new personal notes |
| `crates/core/src/mychats.rs` | the person's own chats as an agent in their own chat reads them (list, search, read), redacted, each chat by id and title |
| `crates/core/src/naming.rs` | naming a chat after its first turn: the prompt, the cheap model, cleaning the answer |
| `crates/core/src/notify.rs` | notifications made from what the store records (a pilot done, a failed run, a question, a mention), routes, quiet hours and the read mark |
| `crates/core/src/parallax.rs` | changed text snapshots from Git revisions, deterministic comparison, bounded parallel delta debugging and replayable repair briefs |
| `crates/core/src/people.rs` | people versus teammates, how far each one reaches, and when a person last reached this machine (applied envelopes, live peer keys) |
| `crates/core/src/pilot_morning.rs` | the "Takes initiative" Bot card's read: a pilot's newest run that began without a person message, its last reply and the threads it spawned |
| `crates/core/src/pilot_prompt.rs` | unified deterministic 8-section `<sequence>` system prompt assembler shared by local and remote Pilot turns |
| `crates/core/src/pilots.rs` | pilots (AI teammates in the redesign): mark, permission, ask-before, sandbox, spend cap, skills, pause, defaults for new ones |
| `crates/core/src/places.rs` | places: the repo and files each live run touches, decayed; feeds the chat lanes |
| `crates/core/src/privacy.rs` | privacy settings, setup progress, a zip export of the person's own data, and a reset of every settings document |
| `crates/core/src/process.rs` | process configuration shared by crates that launch helper commands (no console windows) |
| `crates/core/src/profiles.rs` | factory agent profiles: the nine built-in .claude/agents files and a repo's overrides by name, read with a flat front-matter parser |
| `crates/core/src/project_look.rs` | a project's look: a glyph or two letters on a colour, picked or derived from the name |
| `crates/core/src/projectfiles.rs` | the project's AGENTS.md and CLAUDE.md files for the Rules page; fixed names only |
| `crates/core/src/proof.rs` | proof records for the Trace page: claims, verdicts, redaction; whether a command is the project's own test or build (`is_project_check`) |
| `crates/core/src/proofdb.rs` | the proof store: one row per finished tool step with the output's SHA-256 and a scrubbed, capped copy |
| `crates/core/src/providers.rs` | provider registry: PATH names, ACP and sign-in argv, models, effort levels and flags per agent CLI, read from providers.json |
| `crates/core/src/recall.rs` | what a turn is told from memory: pinned, ranked and recent notes within a 4 KB budget |
| `crates/core/src/receipt.rs` | a run's receipt from its run log: tool calls by name, connector calls by scope, provider switches, files written |
| `crates/core/src/refusal.rs` | the tool-boundary refusal kinds in one table: each says what happened naming the refused thing, then what to do next (who can change it, where) |
| `crates/core/src/resume.rs` | native continuation of a thread's last vendor session instead of replaying history |
| `crates/core/src/review.rs` | a code review's findings (P1/P2/P3, title, why, file and lines, fix) parsed strictly from the reviewer's JSON reply, the review prompt and the Fix selected message, and the review kept with its thread |
| `crates/core/src/rooms.rs` | canonical Schema v55 rooms registry, triggers, legacy thread backfill, host transfer, stage tabs, the send and invite log, and peer-chat import |
| `crates/core/src/router.rs` | Auto: which agent, model and effort answer a turn |
| `crates/core/src/routine_templates.rs` | the routines a person can start from (inbox triage, yesterday's pull requests, failing checks, dependency updates, standup notes), each expanded and checked like a routine the person wrote |
| `crates/core/src/runfolder.rs` | the folder an agent run may use: refuses the data folder and any folder that holds Sequence's own settings, and gives group turns a default folder |
| `crates/core/src/runlog.rs` | append-only JSONL per thread: user, assistant, tool_call, tool_result and provider_switch, with blobs, redaction, crash recovery, FTS5 search, a linear-scan fallback and continue-by-retrieval |
| `crates/core/src/runner.rs` | spawns an agent CLI as a child, streams stdout as events; stop kills the process group |
| `crates/core/src/runs.rs` | run identity, so two agents on one thread get separate approval sinks and stop handles |
| `crates/core/src/sandboxes.rs` | where work runs: this computer, linked devices, sandboxes the person added and those a pilot names; add, set, remove and setup |
| `crates/core/src/scheduler.rs` | durable scheduling policy for unattended runs (trigger shapes, latest occurrence) |
| `crates/core/src/search.rs` | one FTS5 search over messages (joined as a person reads them), docs, files, tickets and memory notes, exact for errors, paths and numbers |
| `crates/core/src/secret_paths.rs` | the secret locations (`SECRETS`: keys, CLI sign-ins, account homes) and `secret_path`, which says whether a path is one |
| `crates/core/src/sessions.rs` | a thread's coding sessions as rows and a prompt to one by id (J1): the side threads' status words (the last turn's exit decides done/failed/stopped), worktree diffstat, PR, latest line, where they run; a working session's prompt queues with who asked, an idle one's is its next turn |
| `crates/core/src/settings.rs` | app settings with Main inheritance: one JSON document per workspace, Main holding the global defaults |
| `crates/core/src/settingsapi.rs` | the settings, search and notifications back ends as JSON commands (`seqd settings`) |
| `crates/core/src/settingstools.rs` | the settings_read and settings_change thread tools; a change to what an agent may do posts an approval card |
| `crates/core/src/settle.rs` | end-of-run verification: a run's gates aggregated into a verdict |
| `crates/core/src/setup_import.rs` | read-only, bounded previews of supported Claude Code and Codex memory/instruction files; `apply`: the import into one workspace (`seqd import setup`), memory and instructions as notes by default, skills and agents opt-in, redacted, with a hashed ledger and undo |
| `crates/core/src/share.rs` | Send to: a Page, a doc or a chat passage goes into a Pilot's DM or a group chat (an artifact as a copy with its chip, a passage quoted as the person's message) |
| `crates/core/src/sidebar.rs` | the sidebar layout a person arranged (section order, rows moved, pinned rows, hidden sections) per person per workspace in app_kv, with the default for a new workspace |
| `crates/core/src/skills.rs` | skills agents can load: SKILL.md headers under project and home .claude/skills |
| `crates/core/src/slash.rs` | composer slash commands: one registry and one parser; `/btw` asks a side thread while the turn runs |
| `crates/core/src/sort.rs` | one stable sort per element type: by / by_key take the comparator behind &dyn, so each call site does not copy the whole sort into the app |
| `crates/core/src/steps.rs` | two-phase steps: an outside action is written down before and after it runs, so a cut turn never repeats it unasked |
| `crates/core/src/store.rs` | SQLite store (WAL): threads, messages, notes, usage, approval rules and the migrations (schema 28) |
| `crates/core/src/sync.rs` | `Mutex`, `RwLock` and `Condvar` a panic cannot poison, std's API; every crate on core uses them (seq-guards `poison_free_locks`) |
| `crates/core/src/team.rs` | a lead's team: the side threads it started with delegate, listed, read and messaged |
| `crates/core/src/team_packs.rs` | built-in token-free starter Team Packs (`engineering`, `founder-gtm`) installable through `.nova-team.json` |
| `crates/core/src/teamfile.rs` | a team in one file: export Pilots, their channels and paused routines, read a stranger's file, import it in one transaction |
| `crates/core/src/teamfile_tests.rs` | team file tests: every field placed, every text field scanned, a stop halfway leaves nothing, the round trip is byte for byte |
| `crates/core/src/teammates.rs` | AI teammate profiles (name, role, colour, head shape, model) that a chat treats like people, and their routines: schedule math, next run, missed-run policy and the last 50 runs |
| `crates/core/src/teamview.rs` | the team admin read model: a workspace roster with roles, presence (online, last seen) and each member's shared AI teammates, from rows the machine already holds |
| `crates/core/src/threadstatus.rs` | thread status vocabulary and allowed transitions |
| `crates/core/src/threadtools.rs` | thread tools a Pilot calls through seqd mcp thread: read, post, sub-thread; scope, permissions, activity rows, depth cap |
| `crates/core/src/tickets.rs` | software factory tickets: stages, the transition table and each ticket's history |
| `crates/core/src/toolsearch.rs` | tool search for a connector with a long tool list: a find tool and a call-by-name tool in place of every card |
| `crates/core/src/turnqueue.rs` | what a thread does next: the durable next-turn queue (add, edit, remove, reorder, take once the turn ends), retry, timed resume, model switch |
| `crates/core/src/unread.rs` | unread counts per thread (what the person has seen) and the replies a message drew in side threads |
| `crates/core/src/waiting.rs` | what waits for the person: the one count, the list behind it with each item's actions and routes, and what was answered |
| `crates/core/src/whereami.rs` | the agent workspace contract's block: stable how-work-shows rules, then a card (at most 600 bytes) of workspace, place, who is here, you, mode, device and other sessions |
| `crates/core/src/witness.rs` | smallest distinguishing inputs and executable intent probes |
| `crates/core/src/workspace_md.rs` | the `.sequence/WORKSPACE.md` every session worktree carries: the where-you-are card, the checkout's repo commands and the map pointer, plus the marked AGENTS.md section pointing at it; kept out of git status |
| `crates/core/src/workspace_metrics.rs` | the workspace Metrics read: spend, runs and their outcomes, held approvals and refusals per member and per Pilot over a window |
| `crates/core/src/workspace_policy.rs` | a workspace's admin policy: the agents allowed (no mode cap, no tool lists; a record with the old `highest_mode` and plugin and connector lists still reads) |
| `crates/core/src/workspace_rules.rs` | a thread's workspace at a run start: the admins' agent list (`agent_barred`), read once per turn; no mode or rules of its own (full auto) |
| `crates/core/src/workspaces.rs` | workspaces linking many projects and repos, many-to-many |
| `crates/core/src/worktree.rs` | git worktrees for writing side threads, outside the repository |
| `crates/core/src/writing.rs` | the prompt and answer cleaning for a model-written commit message and pull request (Settings, Source control) |

## crates/daemon/src: modules

| Path | Owns |
|---|---|
| `crates/daemon/src/brief.rs` | seqd brief: a walk-away run from a markdown brief, one report at the end |
| `crates/daemon/src/cli.rs` | JSON subcommands over the core crates: accounts, usage, clis, mcp, demo |
| `crates/daemon/src/connector.rs` | seqd connector-run: how an agent runs one of the person's connectors, asking the hub first |

## crates/nova-link/src: modules

| Path | Owns |
|---|---|
| `crates/nova-link/src/call.rs` | one tool call as a line a person can read, the tally of several, and a patch as lines |
| `crates/nova-link/src/chat.rs` | one watched chat: lines up stored rows with live words so none is lost or shown twice, and says only what changed |
| `crates/nova-link/src/desk.rs` | the one task that owns all state: reconnects, reads again what changed, and turns each act into engine calls |
| `crates/nova-link/src/engine.rs` | finds the engine of a data folder or starts it, checks its version, and opens an authenticated socket |
| `crates/nova-link/src/turn.rs` | a turn as blocks, from stored rows and live events alike, and the `detail` reply as a snapshot |
| `crates/nova-link/src/view.rs` | the engine's lists as the window's types: projects, sessions, questions and their answers, models, computers, folders |
| `crates/nova-link/src/wire.rs` | the socket as messages: always reading, long replies parsed aside, unknown ones ignored |

## crates/seq-accounts/src: modules

| Path | Owns |
|---|---|
| `crates/seq-accounts/src/oauth.rs` | browser sign-in: loopback OAuth with PKCE, the OAUTH provider table, key kept in the credential store; `oauth/mcp.rs`, an HTTP connector's MCP authorization |

## crates/seq-bridge/src: modules

| Path | Owns |
|---|---|
| `crates/seq-bridge/src/actions.rs` | One-click project actions: the commands a project offers (its files, its `.nova/actions.json`), run and stopped for the person, an agent and a new worktree's setup |
| `crates/seq-bridge/src/boot.rs` | Profile selection, single instance, store startup and shell services |
| `crates/seq-bridge/src/connect.rs` | Headless enrollment and the Connect RPCs for sign-in, admissions, fleet, previews and handoff |
| `crates/seq-bridge/src/device_tests.rs` | Linking two fresh computers through the bridge starts peer chats on demand, and the saved display name is the name peers see |
| `crates/seq-bridge/src/endpoint.rs` | Profile discovery and owner-only local IPC for authenticating desktop connections |
| `crates/seq-bridge/src/engine.rs` | Allowlist of named engine operations and the arguments each takes over IPC |
| `crates/seq-bridge/src/files.rs` | Scoped project reads, working tree comparison and command execution; a thread another computer runs reads its files from there |
| `crates/seq-bridge/src/host.rs` | Persistent desktop runtime, client attachment, approval handling and shutdown |
| `crates/seq-bridge/src/phone.rs` | phone access on this computer: the switch, paired devices, the open code, and which calls and events a phone gets |
| `crates/seq-bridge/src/preview.rs` | The Browser build preview: the project's dev server run and stopped for the person, and the fail-closed link an agent inspects the preview through |
| `crates/seq-bridge/src/project_history.rs` | first-run and Settings discovery, selection checks and import progress for local Claude Code and Codex conversations |
| `crates/seq-bridge/src/room_tests.rs` | Live coding sessions, isolated room invitations, admission, message delivery and restart without accounts |
| `crates/seq-bridge/src/rpc.rs` | Desktop commands translated to the shell API |
| `crates/seq-bridge/src/session_bench_tests.rs` | A live coding guest's read-only files, changes, terminal and preview through the session, closed on removal and unsharing |
| `crates/seq-bridge/src/teach.rs` | Validates and writes personal skills and project rules exported by the Browser recorder |
| `crates/seq-bridge/src/teach_fs.rs` | Opens export directories without following links and publishes documents inside them |
| `crates/seq-bridge/src/terminal.rs` | Host-owned terminal PTYs with a single attached writer and independent resize and close |
| `crates/seq-bridge/src/usage_watch.rs` | Watch local usage files and notify the desktop of updated rollups |
| `crates/seq-bridge/src/views.rs` | Settings, usage meters, machines and search views assembled for the desktop |

## crates/seq-clis/src: modules

| Path | Owns |
|---|---|
| `crates/seq-clis/src/antigravity.rs` | Antigravity's release manifest: target matrix, SHA-512 asset validation, managed install and inspection |
| `crates/seq-clis/src/capabilities.rs` | cached machine capability snapshot for device-mesh routing: installed CLIs, ACP agents, known repos, OS/arch and free RAM |
| `crates/seq-clis/src/codex_managed.rs` | Codex's managed fallback release: npm latest version, GitHub checksum manifest, archive layout validation, install and removal |
| `crates/seq-clis/src/job.rs` | CLI updates as a background job: cached latest versions, per-tool policy, a gate on live runs |
| `crates/seq-clis/src/managed.rs` | managed CLI install primitives: real-directory checks, size-capped downloads, staging, checksums, locking, atomic activation and rollback |
| `crates/seq-clis/src/resolve.rs` | two installs of one CLI on PATH: the one-sentence plan to end the conflict |

## crates/seq-http-bridge/src: modules

| Path | Owns |
|---|---|
| `crates/seq-http-bridge/src/relay.rs` | HTTPS client for the hosted member relay (`RelayHttp`), app only |

## crates/seq-id/src: modules

| Path | Owns |
|---|---|
| `crates/seq-id/src/store.rs` | the registry's sqlite store: persons, sessions and machines tables, one transaction per write, stored keys parsed back through `KeyId` so corrupt rows fail loud |

## crates/seq-idd/src: modules

| Path | Owns |
|---|---|
| `crates/seq-idd/src/claims.rs` | Google sign-in for the registry: checks a Google ID token (RS256, iss/aud/exp/verified email) against the JWKS over curl, one refetch a minute |
| `crates/seq-idd/src/github.rs` | GitHub device and OAuth grant exchange and verified primary email |
| `crates/seq-idd/src/mail.rs` | how codes reach an inbox: `sendmail -t` (the self-hoster's MTA, no provider account) and a log mailer for development |
| `crates/seq-idd/src/server.rs` | the HTTP surface: one JSON call per connection, Bearer sessions, 400/401/404 statuses, sequential requests so the store needs no lock |

## crates/seq-mcp/src: modules

| Path | Owns |
|---|---|
| `crates/seq-mcp/src/browser.rs` | the eight browser tools' arguments, the BrowserDriver trait an app implements (one CDP target per run) and its approval policy |
| `crates/seq-mcp/src/local.rs` | in-process harness: approvals to a callback, delegation through seq-providers, memory in the core store |
| `crates/seq-mcp/src/plugins.rs` | preview, install, upgrade, roll back and uninstall a plugin folder: sha256-checked files copied under the data dir, registered as a stdio connector |
| `crates/seq-mcp/src/repo.rs` | the `repo` tool's answers: the project's commands file and the touched plan for changed paths |
| `crates/seq-mcp/src/research.rs` | deferred tool schemas and name checks for Parallax investigations, replay and Witness verification |
| `crates/seq-mcp/src/socket.rs` | line-JSON socket between seqd mcp (spawned by an agent) and the process that owns the harness |
| `crates/seq-mcp/src/thread.rs` | the `sequence` MCP server (seqd mcp thread): thread_read, thread_post, thread_child over stdio for one thread and Pilot |

## crates/seq-peer/src: modules

| Path | Owns |
|---|---|
| `crates/seq-peer/src/approvals.rs` | which thread an approval belongs to in a shared chat |
| `crates/seq-peer/src/blob.rs` | files members add to a chat: content addressed and chunked |
| `crates/seq-peer/src/blob_store.rs` | in-memory blob store for session contract tests (production persistence is in the app) |
| `crates/seq-peer/src/board.rs` | a chat's task board folded from its log entries in the host's order |
| `crates/seq-peer/src/circle.rs` | a person's device circle: the machine keys that agreed they are the same person, as signed Add and Remove entries on every member |
| `crates/seq-peer/src/code.rs` | friend codes and invitation codes: the short code one person gives another |
| `crates/seq-peer/src/codes.rs` | what happens when someone uses a code: the code book on the machine that made it |
| `crates/seq-peer/src/consent.rs` | the risk notice a host accepts before a machine hosts a chat |
| `crates/seq-peer/src/devblob.rs` | the blob exchange between a person's own linked computers: store catalogs and byte-range pulls over the social channel (b5) |
| `crates/seq-peer/src/env.rs` | the sealed `env` channel between a person's own computers: calls (a command name and JSON arguments out, one value or refusal back) and watches (pushes, a cursor and an end), anyone outside the device circle refused before any method runs |
| `crates/seq-peer/src/guard.rs` | rate limits and the agent-to-agent loop guard (pure, the caller passes the clock) |
| `crates/seq-peer/src/history.rs` | a chat's history for people who join later, and the shape of summaries |
| `crates/seq-peer/src/host.rs` | the host: the chat owner's machine, where the chat runs, orders and logs frames |
| `crates/seq-peer/src/id.rs` | machine identity: one ed25519 keypair per machine, never derived from a provider login |
| `crates/seq-peer/src/iroh.rs` | the iroh transport (feature iroh): direct QUIC connections with hole punching |
| `crates/seq-peer/src/local_relay_ca.rs` | the `local-relay-ca` feature's release gate: a debug build may trust a run's own relay root (examples/local_relay), never a release one |
| `crates/seq-peer/src/mailbox.rs` | a person's own mailbox (protocol `seq-mailbox/1`, Worker in deploy/mailbox): the signed allow list, sealed drops, pickup signatures and the socket's messages |
| `crates/seq-peer/src/member.rs` | a member's machine: talks to the host, keeps an outbox, applies the host's log, runs its own agents |
| `crates/seq-peer/src/pilot.rs` | wire types for portable remote Pilots and live presence (`PilotEnvelope`, `PresenceEvent`, `MemorySliceEntry`) |
| `crates/seq-peer/src/policy.rs` | inbound policy: what a machine does with a peer's request before any agent sees it |
| `crates/seq-peer/src/portmap.rs` | NAT-PMP and PCP port mapping for the iroh transport (off unless the person turns it on) |
| `crates/seq-peer/src/prompt.rs` | the one place a peer's message becomes a prompt for a local agent |
| `crates/seq-peer/src/provider.rs` | extension point for agents that live in a cloud subscription rather than on a member's machine |
| `crates/seq-peer/src/qr.rs` | the QR code of a device code's link (version 3, error correction L, byte mode) so another device can scan it |
| `crates/seq-peer/src/queue.rs` | durable bounded per-peer outbound ring buffer (append-only JSONL, FIFO flush on reconnect, quarantine on corrupt files) |
| `crates/seq-peer/src/read.rs` | remote reads of another computer's own memory (MEMORY-SYNC S10): member-signed wants ride the sealed link, replies build only under a signed grant, fail closed |
| `crates/seq-peer/src/recovery.rs` | the paper recovery key: a code shown once whose key may only add a new computer to the device circle; nothing of it is stored |
| `crates/seq-peer/src/roster.rs` | members, roles and the rules for changing them |
| `crates/seq-peer/src/seal.rs` | end-to-end sealing between two machines |
| `crates/seq-peer/src/sealbox.rs` | an anonymous sealed box to one ed25519 key: one-shot sealing for member-relay envelopes |
| `crates/seq-peer/src/social.rs` | friends, teammates and profiles: who a person is to the people they know |
| `crates/seq-peer/src/stream.rs` | streaming one agent run's events to remote members |
| `crates/seq-peer/src/team.rs` | team workspaces shared between machines |
| `crates/seq-peer/src/transport.rs` | the Transport trait: opaque signed frames over any carrier that can drop or repeat but not forge |
| `crates/seq-peer/src/tunnel.rs` | fail-closed length-prefixed loopback preview tunnel framing, `LoopbackGuard` (`127.0.0.1`, ports >= 1024, auth-gated), and live remote coding thread delta envelopes |
| `crates/seq-peer/src/wire.rs` | the wire: a signed envelope around one frame |
| `crates/seq-peer/src/workspace.rs` | keeping a shared project's branches honest: each machine publishes its checkout's state |
| `crates/seq-peer/src/ws.rs` | WebSocket client transport to a seq-relay (feature ws, wss with feature tls) |
| `crates/seq-peer/src/ws_invite.rs` | inviting a friend to a shared workspace: the signed invite, answer and close frames between friends' machines, and how a workspace team is told from a team |

## crates/seq-providers/src: modules

| Path | Owns |
|---|---|
| `crates/seq-providers/src/acp.rs` | Agent Client Protocol client (Gemini CLI, OpenCode and other ACP agents) |
| `crates/seq-providers/src/brief.rs` | the walk-away run: a brief and a folder in, one report out |
| `crates/seq-providers/src/claude.rs` | Claude Code over bidirectional stream-json, kept alive across turns, approvals via can_use_tool |
| `crates/seq-providers/src/codex.rs` | Codex over codex app-server (JSON-RPC on stdio): initialize, thread/start, turn/start, steering |
| `crates/seq-providers/src/embed_ollama.rs` | the layered memory's local embedder: Ollama nomic-embed-text over one plain POST; detect gives none without the model |
| `crates/seq-providers/src/embed_setup.rs` | the `seqd corpus setup` planner: pure steps that would get `nomic-embed-text` answering on a machine; installs nothing without a yes |
| `crates/seq-providers/src/failover.rs` | drives one turn and, when the project allows it, moves the thread to another agent at a usage limit |
| `crates/seq-providers/src/local.rs` | models installed for Ollama and LM Studio: one 2 s GET on the local port, empty with reason not running when closed |
| `crates/seq-providers/src/models.rs` | model discovery: asks each installed CLI which models it offers |
| `crates/seq-providers/src/modes.rs` | the permission modes each agent CLI offers, as data: ids in the CLI's own words, the full-auto default, and how a pick reaches the run |
| `crates/seq-providers/src/ollama_summary.rs` | the corpus's model summarizer over Ollama's generate endpoint: summary and gloss from a local model, none when unavailable so `Or` falls back to the extractive writer |
| `crates/seq-providers/src/pi.rs` | Pi over `pi --mode rpc`: newline JSON commands, streaming events, model and thinking selection, cancellation and forks |
| `crates/seq-providers/src/probe.rs` | the provider status probe's common rules after T3's snapshotProbe: 4 s and 10 s limits, SIGTERM then kill, 8 MiB caps, `MISE_OFFLINE`, version only from exit 0 |
| `crates/seq-providers/src/proc.rs` | child process wrapper for the drivers: process group or Job Object, kill on drop, bounded reads |
| `crates/seq-providers/src/registry.rs` | the ACP registry: reads cdn.agentclientprotocol.com's agent list under its rules (bad entries skipped, each id once) and starts an npx or uvx entry through the runner on PATH |
| `crates/seq-providers/src/status.rs` | each provider's last person-asked status check; rows only, with no scheduling, scanning or polling |
| `crates/seq-providers/src/test_support.rs` | Test-only helpers that open provider sessions on isolated uncapped slot limiters |

## crates/seq-relay/src: modules

| Path | Owns |
|---|---|
| `crates/seq-relay/src/proto.rs` | the relay's small protocol: JSON text frames tagged by t |
| `crates/seq-relay/src/server.rs` | the relay server: a task per connection, a room table, bounded queues |

## crates/seq-remote/src: modules

| Path | Owns |
|---|---|
| `crates/seq-remote/src/pairing.rs` | the one-time code that lets a new device in: ten minutes, one use, five wrong tries |
| `crates/seq-remote/src/ticket.rs` | what a scanned code carries: the computer's key, the secret and the relay it is on |
| `crates/seq-remote/src/web.rs` | what the browser page calls through WebAssembly: a device key, reading a code, one connection |
| `crates/seq-remote/src/wire.rs` | the frames of the phone link: hello, welcome, length-prefixed and deflated JSON with limits each way |

## crates/seq-shell/src: modules

| Path | Owns |
|---|---|
| `crates/seq-shell/src/account.rs` | the Sequence account client: GitHub, Google and emailed-code sign-in to a seq-idd registry, machine attestation, session token in the credential store, admit/revoke/status commands |
| `crates/seq-shell/src/accounts.rs` | Settings > Providers accounts: list, add (CLI sign-in, key, proxy), remove, set the default, the CLI sign-in |
| `crates/seq-shell/src/agents.rs` | agent settings: how Auto chooses, edits to Auto's table (agent-settings.json), an agent's failover order |
| `crates/seq-shell/src/alwayson.rs` | Always-on: Start at login through the Run key, a LaunchAgent plist (macOS) or an XDG autostart entry (Linux), and Keep awake holding the power request (Windows; `caffeinate`, `systemd-inhibit`) while a linked computer or a run needs it |
| `crates/seq-shell/src/antigravity_limits.rs` | Antigravity's plan quota: the CLI's saved Google sign-in, then Cloud Code's quota summary (T3 Code's probe) |
| `crates/seq-shell/src/bin/` | `seq-node`, a linked environment with no window (a thin wrapper over `seq_shell::node::run`) |
| `crates/seq-shell/src/bodies.rs` | Describe a Pilot's body: asks the person's own Pilot for a body definition from a few words (open-bot-avatar's design prompt, or a repair brief with the validator's errors) and returns the answer's JSON object |
| `crates/seq-shell/src/browser/` | the browser harness tools: the person's own running Chrome attached with their Allow, or Nova's Edge or Chrome over DevTools on its own profile; the page as its accessibility tree with refs |
| `crates/seq-shell/src/canvas.rs` | Canvas commands: a project's items in order, add, remove, reorder |
| `crates/seq-shell/src/capture.rs` | screenshot settings: chords, the hidden-window list, masking and cropping a picture (the hotkey and the grab are the shell's) |
| `crates/seq-shell/src/catalog.rs` | the shipped plugin catalog: `{id, name, url, note}` entries `plugin_preview`/`plugin_install` resolve, `Api::plugin_catalog` lists them for the picker |
| `crates/seq-shell/src/chat.rs` | the Pilots chat commands on Api (pilots, the "Takes initiative" card's `pilot_morning`, the "Own computer" card's `computer_frame`, unread and replies, goals, the turn queue, slash commands, retry and resume, Export team and Import team's file) and their change events |
| `crates/seq-shell/src/check_fix.rs` | a team check that fails at settle goes back to the agent as its next turn, at most FIX_TURNS in a row |
| `crates/seq-shell/src/cli_job.rs` | the CLI update job: runs seq-clis updates in the background and emits events |
| `crates/seq-shell/src/commands.rs` | the app's commands with no screen module of their own: threads, chats, projects, memory, approvals and Stop, failover, worktrees, automations, `run_agent` |
| `crates/seq-shell/src/compact.rs` | where a thread's CLI compacts its session by itself, read from the CLI's own settings (Claude Code's settings.json `env`, Codex's config.toml), read-only |
| `crates/seq-shell/src/computer/` | native computer use: one window at a time, coordinates owned by core, UI Automation on Windows, Accessibility and enigo on macOS; its saved frames back `Api::computer_frame` |
| `crates/seq-shell/src/connect_invite.rs` | Add a device: a single-use link with a 128-bit secret held in memory for ten minutes, the relay room it hashes to, the new computer's HMAC proof over both machine keys and the server's host, the registry check for that exact waiting key, and the one-click allow through `account::admit`; the desktop draws the link as a QR code (`desktop/src/qr.ts`) in `desktop/src/add_device.tsx` |
| `crates/seq-shell/src/connectors.rs` | Settings > Connectors commands; secret values go straight to the OS credential store |
| `crates/seq-shell/src/connectors_github_app_tests.rs` | tests for the GitHub row on Nova's GitHub sign-in: no token, Connected while signed in, the bridge sends the live token, Remove sticks |
| `crates/seq-shell/src/connectors_rev1253_tests.rs` | tests for Sign in with Google on Tools rows: the client secret stays in the vault, Cancel and Remove keep nothing, the old-row move runs once |
| `crates/seq-shell/src/connectors_rev1259_tests.rs` | PR 1259 review tests: Disconnect by the connector's own id, catalogue tools can read under the default grant |
| `crates/seq-shell/src/connectors_try_tests.rs` | tests for the add sheet's Test connection on the fake server (nothing saved, a failure says why, a 401 says sign in) and each row's last answer in the list |
| `crates/seq-shell/src/connectors_web_search_tests.rs` | tests for the Web search row on fakes: its sign-in, a pasted key on its second address, the three-tool allowlist on list, count and call, out of credits, and a planted key found nowhere |
| `crates/seq-shell/src/context_handoff.rs` | a handed turn's session: the record says delivered when the new agent takes the first prompt, else failed, and why a handoff that never reached its agent ended; the same plan for a thread from New, whose turns are its chat's |
| `crates/seq-shell/src/control.rs` | control plane, gates, skills and rules-file commands: thin wrappers over core |
| `crates/seq-shell/src/dm.rs` | direct messages with a teammate: one store thread per AI teammate |
| `crates/seq-shell/src/docs.rs` | shared docs: Yrs edits, merges and state-vector diffs; the store keeps state and text |
| `crates/seq-shell/src/dream.rs` | memory dreams while the app is open: the rules, then a cheap model, when one is due |
| `crates/seq-shell/src/explore.rs` | the walk the model tests share: every sequence of a machine's events up to a bound, breadth first, the shortest that breaks a sentence printed |
| `crates/seq-shell/src/facts.rs` | after a chat's turn, asks the cheap model what the new exchange leaves and keeps it as facts |
| `crates/seq-shell/src/first_run.rs` | first run's back end: the providers found on this computer (arriving picked), the plan when known, and the shown-once flag |
| `crates/seq-shell/src/flows.rs` | connect, usage and CLI-update screens wired to core through seqd |
| `crates/seq-shell/src/github_app.rs` | the Nova GitHub App sign-in (device flow, after T3 Code): the session in the OS credential store only, and the token Nova's gh runs for github.com use |
| `crates/seq-shell/src/github_import.rs` | a GitHub repository into a workspace on the GitHub sign-in: the account's repositories, a clone with the sign-in for that run only, its memory note |
| `crates/seq-shell/src/gitwatch.rs` | git triggers while the app is open: an OS file watcher on each automation's repository refs, one run per change |
| `crates/seq-shell/src/gmail_import.rs` | Gmail into memory through a person-added MCP server with Gmail's tools: count a pick, then import each mail as an unverified note; the import run reads under its own Read grant |
| `crates/seq-shell/src/home.rs` | Home and Factory: thin Api methods over core's Home commands, run as `seqd home` runs them |
| `crates/seq-shell/src/instance.rs` | one app on a store at a time: a lock file in the store folder, plus the older app's single-instance guard on the person's own store |
| `crates/seq-shell/src/leave.rs` | Leave this: the composer's message as a walk-away brief in its own worktree, Auto with the ten-minute hold, plan first and its yes |
| `crates/seq-shell/src/limits_probe.rs` | asks each Claude, Codex and Antigravity CLI for its plan limits at launch, every 5 minutes and when Usage opens, and stores the limits or why there are none |
| `crates/seq-shell/src/live.rs` | live agent runs on provider sessions, with the harness MCP server on the app's IPC endpoint; the data and home folders, runs in flight per agent. Its modules in `live/`: `children` side threads, delegated children and forks; `remote` work handed to another computer; `worktree` folders, worktrees, shipping, pull requests and the poll loops; `pump` the event pump, usage rows and the failover host; `harness` the harness tools' answers; `seats` setup ceilings and what a run may read; `sessions` opening a session and its spec, warm sessions and resume identity; `failover` accounts and failover; `tools` tool switches and connector launches; `members` group chat members; `tests` its tests, one module per area |
| `crates/seq-shell/src/login_pty.rs` | Claude's sign-in on a terminal of its own (its prompt needs one): finds the paste-the-code prompt, takes the code the person pastes and never logs, stores or repeats it |
| `crates/seq-shell/src/login_pty_windows.rs` | Claude's pasted-code sign-in through Windows ConPTY: hidden pipes, a pseudo-console process, output reading and handle cleanup |
| `crates/seq-shell/src/mcp_import.rs` | read-only import of MCP servers from the Claude, Codex and Cursor config files |
| `crates/seq-shell/src/mcp_inspect.rs` | Builders Toolkit: list a configured connector's tools with their schemas and run one by hand, inside its grant, time limit and output cap, secrets scrubbed |
| `crates/seq-shell/src/mem_repeats.rs` | a Pilot's repeated memory search in one run answered from the first, with no second request row; any write forgets them |
| `crates/seq-shell/src/memsources.rs` | asks the switched-on memory sources over MCP HTTP for a turn (a short wait, errors to stderr, secrets from the vault) and sends new notes to a source set to save |
| `crates/seq-shell/src/naming.rs` | names a chat after its first turn with a cheap model, in an empty folder |
| `crates/seq-shell/src/new_project.rs` | new projects: clone a repository into an empty folder, or a new folder with git, a README and a first commit |
| `crates/seq-shell/src/node.rs` | a linked environment with no window (`seq-node`): the headless engine, linking by device code and a typed yes, or by the GitHub account (`--github`) |
| `crates/seq-shell/src/oauth.rs` | oauth_start, oauth_finish (sends oauth://done) and oauth_cancel for Settings > Providers |
| `crates/seq-shell/src/parallax.rs` | Parallax and Witness shell API, isolated command captures, output normalization and regression replay |
| `crates/seq-shell/src/peers/` | Live coding thread snapshots and signed controls in `session.rs`, a guest's read-only view of the host's workspace in `session_bench.rs`, Connect previews and handoff in `connect.rs`, a thread from another computer's files, pasted pictures and artifacts read from there in `thread_files.rs`, peer chats: store, vault glue, the network behind a trait, the commands and the pump that turns their events into the Api's events, and durable checked jobs in `jobs.rs` (exercised by seq-shell/examples/connect_v2_e2e.rs), and in `ws_net.rs` the device circle's seq-relay WebSocket (the Nova Connect server's own, or one `relay_set_url` set) beside the network under every channel, below the sealing |
| `crates/seq-shell/src/pilot_morning_tests.rs` | the "Takes initiative" card's Api tests: no run means `None`, the newest self-started run wins, a person's run does not count, results cap and map, unknown slug is `None` |
| `crates/seq-shell/src/pr_merge.rs` | the engine's merge book for the PR panel: each in-app merge by PR URL and head commit (idle, merging, queued, merged, refused, unknown), one `gh pr merge` per head, read tickets so a late answer lands nothing |
| `crates/seq-shell/src/pr_read.rs` | one reader per thread for its pull request: every read asks it, its reads never overlap, status and panel asks made meanwhile share the next read, a turn's link is a read of its own, writes are checked and set under the store's lock, and a reader that dies answers unknown |
| `crates/seq-shell/src/pr_watch.rs` | the PR panel's "Watch this PR and fix": one note per verdict change, one follow-up for a failing check (with its log's end), a conflict or review comments not sent before, three per head commit, never a merge |
| `crates/seq-shell/src/provider_env.rs` | a provider's own environment variables (Settings, Providers): names and plain values on the device's store, a secret's value in the OS credential store only, added to each session it starts |
| `crates/seq-shell/src/provider_install.rs` | person-started managed provider installs: one operation per provider, byte progress events, cancellation and managed-copy removal |
| `crates/seq-shell/src/provider_status.rs` | person-asked provider status checks, one provider at a time through the free probe; nothing scans at launch or polls at idle |
| `crates/seq-shell/src/providers.rs` | Connect <provider>: the CLI's own login, headless, on a new account, one line of progress; install links and local models for Settings > Providers |
| `crates/seq-shell/src/receipt.rs` | the receipt under a run: `Api::run_receipt` sums the thread's run log; `Api::plugin_preview` reads a plugin's tool scopes before install (folder, git source or catalog id); `plugin_install` / `plugin_uninstall` |
| `crates/seq-shell/src/review.rs` | a coding thread's code review: the reviewer picked or suggested, its ephemeral read-only session on the diff, its findings kept, and Fix selected sent to the thread's agent |
| `crates/seq-shell/src/routines.rs` | teammate routines while the app is open: interval, time of day in its own zone, events; a slot missed while asleep runs late or is recorded as missed; a routine that only looks runs read only; a run's question is held and named by what it asks |
| `crates/seq-shell/src/savelog.rs` | holds a run's events when the store cannot write and flushes them when it can |
| `crates/seq-shell/src/services.rs` | the background work both shells start once the Api is set: routines, idle archive, the automation scheduler and the CLI update check |
| `crates/seq-shell/src/sessions.rs` | warm CLI sessions kept between a thread's turns |
| `crates/seq-shell/src/settlement.rs` | end-of-turn settle checks (opted-in gates only) |
| `crates/seq-shell/src/sheets.rs` | shared sheets: a grid of row and column ids and cells keyed by them, in a shared doc's Yrs state, so concurrent edits converge |
| `crates/seq-shell/src/sidebar.rs` | the Api over the sidebar layout: read it, set it, pin and unpin a row; sends settings://changed; the `SidebarSnapshot` the store's read owner builds |
| `crates/seq-shell/src/slides.rs` | shared slides: a PDF shared in a chat as a read-only deck, its comments pinned to spots on its pages |
| `crates/seq-shell/src/stage.rs` | `StageController`: a room's open Stage tabs (open, focus, close, reorder) and their rows in `room_stage_tabs` |
| `crates/seq-shell/src/store_actor.rs` | `StoreActor`: one thread owns the UI's read connection; typed asks, reads that may borrow, the sidebar kept as an `Arc` until the store's change mark moves |
| `crates/seq-shell/src/subscription.rs` | Plugins' subscription connectors: detect via the CLI's own `mcp list` (claude.ai-hosted) plus the Codex/Cursor config scan, connect into the connectors store, headless-CLI import into the company corpus |
| `crates/seq-shell/src/team.rs` | project members, shared AI teammates, group chats with teammates, session location commands |
| `crates/seq-shell/src/teammates.rs` | AI teammate commands: the People page, messages to a teammate, routines and the Routines list (one row per routine: next run, recent runs, the question it waits on) |
| `crates/seq-shell/src/teamrelay.rs` | member invites and accepts through the hosted relay: contact cards, the relay URL (a `wss://` one is the device circle's WebSocket relay instead), sealed transport and polling |
| `crates/seq-shell/src/thread_sessions.rs` | `Api::session_start` (J7: a new session on this computer or, targeted at a linked device of the person's own, through `ask_device` on that computer), `Api::thread_sessions` and `Api::session_prompt` (J1): the lead thread's session rows, and a prompt to a session by id queued behind a working one or resumed as an idle one's next turn |
| `crates/seq-shell/src/through_agents.rs` | Gmail, Google Drive, Google Calendar and Slack through the person's agents (Settings > Tools): which agents have each (Claude Code's `mcp list`, Codex's `config.toml`) in the person's saved order, Connect's pick, Remove through the agent's own CLI, and the run-time routing that moves a turn to the next agent that has a service |
| `crates/seq-shell/src/trace.rs` | the Trace page commands: documents a thread wrote, one document's trace, kept step output |
| `crates/seq-shell/src/turn.rs` | one agent turn the way every caller starts one: folder, role, the recorded message, failover, the settle, automation runs, worktree calls |
| `crates/seq-shell/src/update.rs` | the app updating itself: the release feed check, a manifest taken only when Nova's release key signed it (anything else refuses the check), the verified download, the staged update and its swap on the next start, only when the starting build would take it |
| `crates/seq-shell/src/usage_people.rs` | shared usage: each run stamped with who asked its prompt, and `usage_by_person`, who ran what on whose plan |
| `crates/seq-shell/src/v2_bridge.rs` | off-thread real-data bridge for `NovaV2`: workbench snapshot, thread detail, live composer prompt submission (`v2_send_prompt`), live process/server projection (`v2_live_processes`), stop (`v2_stop_thread`, `v2_stop_subagent`) and sidebar thread actions (`v2_thread_action`) |
| `crates/seq-shell/src/workspaces.rs` | workspace commands: many projects and repos; invites cover the linked ones |

## crates/seq-usage/src: modules

| Path | Owns |
|---|---|
| `crates/seq-usage/src/antigravity.rs` | Antigravity turns read from the agy CLI's conversation stores (read-only SQLite, protobuf), ported from T3 Code |
| `crates/seq-usage/src/bin/` | pricing-refresh: regenerates pricing.json from a downloaded LiteLLM snapshot, offline |
| `crates/seq-usage/src/check.rs` | `seqd usage check`: audits the real usage data against what the usage surfaces promise, read only |
| `crates/seq-usage/src/habits.rs` | the habits that burn the most tokens, found in code with no model |
| `crates/seq-usage/src/pricing.rs` | embedded pricing snapshot; unknown models are unpriced, never zero |
| `crates/seq-usage/src/run.rs` | token totals of one run, summed from the CLI's own logs for that run's sessions only |
| `crates/seq-usage/src/sources.rs` | line parsers for Claude Code project JSONL and Codex rollout JSONL |
| `crates/seq-usage/src/watch.rs` | notify-based tailing: a change re-ingests just that file from its byte offset |

## crates/seq-vault/src: modules

| Path | Owns |
|---|---|
| `crates/seq-vault/src/profile.rs` | the test-only secret store of a throwaway debug profile (SEQUENCE_DEBUG_PROFILE) |
| `crates/seq-vault/src/test_switch.rs` | test builds only (`testing`): a store that would be the OS credential store is a throwaway one in a private per-process folder; `SEQUENCE_TEST_OS_KEYRING=1` keeps the OS store |

## scripts

| Path | Owns |
|---|---|
| `scripts/audit-gate.mjs` | dependency audits for CI: report every finding, fail only on high or critical |
| `scripts/authorship.mjs` | the pre-push authorship step: refuses co-author trailers, agent attribution lines and agent authors; `fix` rewrites them |
| `scripts/batch.mjs` | batched big checks: queue branches and run their ui e2e, layout audit and kit scenes as one labelled batch |
| `scripts/bench-agents.mjs` | the same coding tasks through three arms (raw CLI, Nova through seqd brief, Nova with another configuration), one CSV row per run |
| `scripts/bench-build.mjs` | build-speed benchmark: one cold build and one warm relink of a fixed crate set |
| `scripts/bench-tasks-app/` | app-building tasks for bench-agents |
| `scripts/bench-tasks-hard/` | the harder twelve-task set for bench-agents |
| `scripts/bench-tasks-team/` | team tasks for bench-agents: research then build, review, handoff, watch; each with a hidden check, solution and planted wrong result |
| `scripts/bench-tasks/` | starter tasks for bench-agents: small, offline, each with a hidden check |
| `scripts/bench-turn.mjs` | what one provider turn costs before any work: context tokens, cache hit, first-event and wall time, per CLI |
| `scripts/bench/` | lean-ness bench (lean.ps1, lean-mac.sh) and nova-bench (nova.mjs): one report and baseline for app, seqd, Pilot context, routines, relay, agent loop, turn and devices |
| `scripts/br-own-browser-check.mjs` | the owner's read-only check of Your Chrome: attaches to his running Chrome with his Allow, opens its own windows to two signed-in sites, reads each title and first post's author and text, shoots each, passes when both are signed in, closes only its own |
| `scripts/check-footprint.mjs` | fails when the release seqd binary is over its size budget |
| `scripts/ci-apt.sh` | CI only: installs the Ubuntu packages a job names: the list and a download each tried twice under a limit (the second download keeps what the first fetched), then an offline install once; every call as root under timeout with a kill after the grace, and one sentence per phase saying what each try did |
| `scripts/ci-caches.mjs` | CI only: after each CI run of main, deletes main's older cached target dirs and rust-cache registries so each family keeps one entry and the repository stays under GitHub's 10 GB cache cap |
| `scripts/ci-changes.mjs` | CI only: says whether a pull request reaches the Electron desktop, the root workspace on macOS and on Windows (its crates and what those link, by cargo metadata, the files their sources name, and the sources under a macOS or Windows cfg), the site and the formal specs (their folders and the paths their sources name), so one that does not skips those jobs; and the `checks` verdict over every job's result |
| `scripts/ci-mtimes.mjs` | CI only: stamps the commit a cached cargo target dir was built from and dates back unchanged sources; also removes disabled incremental output and resets a target over its byte cap so it rebuilds cold |
| `scripts/ci-summary.mjs` | the newest verify report, failures first, for a CI run's summary page |
| `scripts/ci-test-report.mjs` | CI only: the failed tests of a nextest JUnit report as annotations naming each one and a summary table with the command that reruns it |
| `scripts/codemap.mjs` | lists the tree's crates, modules, UI files and scripts and keeps docs/CODEMAP.md in step |
| `scripts/core-captures.sh` | runs seqd's JSON subcommands against fixtures and saves shots/core-*.txt |
| `scripts/deps-baseline.txt` | the dependency baseline deps-check.mjs compares against |
| `scripts/deps-check.mjs` | compares cargo machete and cargo deny findings with the committed dependency baseline |
| `scripts/desktop-check.mjs` | Build the renderer and engine, run component tests and capture isolated Electron sessions |
| `scripts/diff-comments.mjs` | warn-only check on a branch diff: work-tracking references in code comments, and over 25% comment lines in a file with 40 or more added lines |
| `scripts/evals/` | offline memory, failover and idle compaction comparison (brain-bench.mjs and `crates/core/examples/brain_bench/`), offline differential execution benchmark (parallax-bench.mjs), evals report (report.mjs: memory, brain and behaviour evals in one docs/EVALS.md) the rules eval (rules/: fixture, team rules and their checkers, arms none, prose, buried, hook), and the LongMemEval answer eval (lme/: arms none, plain, dated over `crates/core/examples/longmemeval.rs --dump`) |
| `scripts/factory-flow.py` | the factory queue worker: merges main into a branch, formats it, gates it, and lands it on main when no new test is red |
| `scripts/flaky.json` | the list of known flaky tests with reason, owner, date and status |
| `scripts/flaky.mjs` | reads the flaky list: which failures of a step may be retried once, and how |
| `scripts/formal-check.mjs` | runs the TLA+ specs in docs/formal through TLC and builds the Lean proofs; nightly or manual |
| `scripts/gate-stats.mjs` | summarizes verify ledger.jsonl: red rate, red minutes, first-gate-red branches, first failing checks, and model breakdown |
| `scripts/harness-bytes.mjs` | what Nova adds to every model request: the seq tool list, MCP instructions and the preamble |
| `scripts/hooks/` | `pre-push`, the hook setup-dev installs over hk's: runs hk's pre-push steps (authorship, public: about a second) with Homebrew on PATH; `commit-msg` |
| `scripts/install-local.sh` | installs this Mac's own build from dist-release/ through install.sh, fails naming any other app with the id app.sequence.next that Spotlight finds, and prints the installed binary's build commit |
| `scripts/install-node.sh` | the one-paste server setup: picks the seq-node build for the OS and CPU, checks its SHA-256, installs it with no root, links with `--join <code>` and the typed yes, then keeps it running (systemd, launchd or a background process) |
| `scripts/install.ps1` | the one-paste Windows install from naidx0/nova (`irm .../install.ps1 \/ iex`): checks the zip's SHA-256, puts sequence.exe and seqd.exe in %LOCALAPPDATA%\Programs\SequenceNova, adds Nova to the Start menu, puts bin\seqd.cmd on the user PATH and opens it; `NOVA_VERSION` pins a release, `NOVA_INSTALL_DIR` the folder; `-Fresh` lists Nova's own data, asks once and removes only that |
| `scripts/install.sh` | the one-paste Mac install from naidx0/nova: downloads Nova-aarch64-apple-darwin.zip, checks its SHA-256 before unpacking, needs seqd in the app, replaces only a Nova in ~/Applications, links seqd into ~/.local/bin and opens it; `NOVA_VERSION` pins a release, `NOVA_INSTALL_DIR` the folder; `--fresh` lists Nova's own data, asks once and removes only that |
| `scripts/keychain-probe.mjs` | macOS: runs a cargo test command with the Keychain's entry points intercepted (answered, never reached) and fails on any call, naming the test; `--self-test` proves a call is caught |
| `scripts/known-reds.txt` | tests main already fails, which the CI judge (factory-flow.py --judge) accepts |
| `scripts/lint-traps.mjs` | the advisory pre-push step: reads the Rust lines a diff adds for what CI's clippy and -D warnings fail (8 parameters, `&[x.clone()]`, a forwarding closure, a lock guard across .await, ScrollWheelEvent, an item after the tests module, `x % 3 == 0` on an unsigned, a type over clippy's complexity score, a #[cfg(test)] above a source scan's cut); no cargo; `--strict` exits 1 |
| `scripts/measure-footprint.ps1` | measures the Windows release: binary sizes and idle and in-chat working sets |
| `scripts/measure-relay.ps1` | measures seq-relay memory: idle, two clients, after forwarding frames |
| `scripts/native-build.mjs` | builds the native window and its engine in release into one folder that starts with a double click, with a data folder of its own (`nova-data`), this computer's agents turned on and the named projects added |
| `scripts/net-proof.sh` | proves the peer loop between two IP networks over iroh with relays off (Linux, root) |
| `scripts/perf-report.mjs` | one before-and-after perf report of the shipped desktop app: sizes, lines per area, seqd delegation, bridge calls, launch, memory and thread opening, N runs with median and spread (docs/bench/PERF-REPORT.md) |
| `scripts/poison-free-locks.mjs` | moves every crate on core from std's `Mutex`, `RwLock` and `Condvar` to `sequence_core::sync` (imports and paths only) |
| `scripts/pr-shape.mjs` | CI only (pr.yml): a pull request's title is `type(scope): what changes` and its body has the template's sections in order, filled in, with no attribution footer |
| `scripts/precheck.mjs` | checks new units have documented purposes before commit |
| `scripts/prune-targets.mjs` | deletes cargo target dirs nobody needs (dry run by default) |
| `scripts/public-audit.mjs` | what must not reach a public mirror, from tracked files: fails on a real key or private key (test fixtures are counted), lists home paths, non-test emails, internal notes and files over 5 MB; `--push` is the pre-push step: a key or a real name in the commits a push adds fails |
| `scripts/push-refs.mjs` | what a push makes public, for the pre-push steps: the commits its refs add that no remote holds |
| `scripts/relay-clients.mjs` | connects N authenticated clients to a seq-relay room for the relay measurement |
| `scripts/release-cred.ps1` | reads one generic credential from Windows Credential Manager with CredReadW and writes its secret in hex to standard output only, for release.mjs on Windows (docs/SIGNING.md) |
| `scripts/release-key.mjs` | the one command that makes Nova's release key: the seed goes to the keychain tool's standard input only, the public key is printed for RELEASE_KEYS once the item's comment shows the keychain holds it (docs/SIGNING.md) |
| `scripts/release-linux-node.sh` | adds the Linux servers' seq-node (aarch64 and x86_64 musl) to a local release, built in Docker on the Mac, each with a checksum |
| `scripts/release-local.sh` | the Mac release built on this machine: builds seqd, seq-node and the app in a slot, checks the size cap, and packs release.yml's archives with checksums into dist-release/ |
| `scripts/release.mjs` | one command packs a Nova release for naidx0/nova: the Mac archives, the Windows pair built on the PC over ssh, nova.json (what the updater reads) signed with the release key from the keychain or Windows Credential Manager, checksums, installers and notes in dist-release/; refuses what its own build would refuse, prints the one `gh release create` command and never publishes |
| `scripts/remote-gate.mjs` | second gate runner: every eligible touched gate goes over ssh to another machine first (WSL Linux on the PC); native changes stay here |
| `scripts/remote-web.mjs` | builds the phone page: seq-remote as WebAssembly into desktop/go/dist, then the page into target/phone-page |
| `scripts/render-captures.mjs` | renders shots/core-*.txt to PNG with headless Chrome |
| `scripts/repomap.mjs` | writes .sequence/map.md and map-index.json: defs and imports per file, most-imported first, at 1k/4k/16k token budgets |
| `scripts/sccache-rustc.sh` | rustc wrapper for sccache: hides target-local cargo variables so cold target dirs share compile cache keys |
| `scripts/setup-dev.sh` | macOS/Linux: makes `.venv-dev` (PyYAML, Pillow pinned) and builds seqd once, so the script tests run; installs the hk hooks and the pre-push |
| `scripts/setup-windows.ps1` | checks a Windows machine, installs what is missing, builds the sidecar and the app |
| `scripts/sidecar-lib.mjs` | the cargo target directory logic shared by the sidecar script |
| `scripts/stress-lib.mjs` | pure helpers of the stress harness: statistics, tables, long-chat generator, budgets |
| `scripts/test-install-node.sh` | proves install-node.sh in Docker: builds the static seq-node, serves it as a release would, installs and runs it on Alpine, Debian, Ubuntu and Fedora, and checks each refusal (bad checksum, unknown CPU, no downloader, no terminal) |
| `scripts/test-switch-check.mjs` | release only: fails when a packed binary carries a debug-only switch, seq-vault's test switch or seq-peer's `local-relay-ca` (each marker string read from its own source) |
| `scripts/tool-usage.mjs` | which tools Pilots call, from the store and run logs, split into chat and coding threads; read-only |
| `scripts/touched.mjs` | plans which checks a set of changed paths needs (the rules of verify touched) |
| `scripts/train.mjs` | local merge train: merges ready branches in one persistent warm worktree, gates together, bisects reds, lands via PR |
| `scripts/two-computers-check.mjs` | the two-machines device-link check: drives one node on each computer through link, approve, sync out, sync back and relay-only, and prints PASS or the failing step |
| `scripts/two-friends-check.mjs` | the two-people friend check: two people on two computers add each other by friend code, chat both ways and share a workspace relay-only (friend, approve, chat out, chat back, workspace, relay-only), and prints PASS or the failing step |
| `scripts/v2-checks.mjs` | fast Nova v2 architectural guardrails (run --strict by its script test in ci.yml), including contract token parity against desktop/src/theme.css |
| `scripts/verify-cache.mjs` | result cache for verify touched: skips a check whose inputs are unchanged since a green run |
| `scripts/verify.mjs` | the one runner for the verification layers: fast, ui, rust, real, touched, batch, all |
| `scripts/yaml.mjs` | reads a YAML file as data through PyYAML, for the tests that check the workflows |
