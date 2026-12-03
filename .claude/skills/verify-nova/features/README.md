# Nova verification map

This folder is the maintained source for verifying what a person sees and does in the Nova desktop app. Read this index
before driving the app, then use the matching feature file as the recipe. `../SKILL.md` explains the helper; every
command here is `node .claude/skills/verify-nova/verify-nova.mjs <command>`, run from the repository root.

## Baseline preconditions

- The app is built with the `shot` feature and `seqd` sits beside it (`build`), and `doctor` prints no `FAIL`.
- Every run starts from an empty throwaway world (`launch` or `run`): onboarded, no account, no Pilot, no chat. The
  fake `claude` and `codex`, and the fake ACP agent as `agy` (Antigravity), are the only agent CLIs on `PATH`; the
  first two read as signed in.
- A script's seed steps (`connect`, `pilot`, `work`, `channel`) make a feature's preconditions. They are listed under
  `Preconditions:` and are never the thing being proved.
- Never drive an instance this run did not start, and never one on real data.

## Driving conventions

- Address elements by their `debug_selector` handle (`click new-pilot`, `wait tools-connectors`); never by position.
- Reach screens the way a person does (`open settings:tools` is the sidebar or Settings nav; `click` for buttons).
- Wait for a handle (`wait <selector>`), not a fixed sleep, wherever a handle marks the state. A chat answer has none
  in a Pilot's DM, so its recipe waits a fixed time and then checks `store.json`.
- After any step that changes the window, any `wait <selector>` and `clock off`, at least `wait 500` before a `shot`
  (SKILL.md, the quiet window); `run` refuses a script that shoots sooner.
- Shoot light and dark of every screen a change touches. A fresh profile follows the computer's appearance, so every
  script sets `theme light` before its first shot.

## Proof and skip reporting

- Capture the action and the resulting state: a shot before, one just after, one settled.
- Pair the pixels with a second view of the effect: `evidence/store.json` for chats and turns, `evidence/files.txt`
  for files a Pilot wrote, `world/data/ui-settings.json` (before cleanup) for a setting.
- Record the run name, the feature file and the entry point with every artifact you cite.
- A journey that cannot run reports the step that failed (`script <n>: <step> failed: <why>` in `app.log`) and the
  missing precondition, and the reason goes in that feature's `Gotchas`. Never weaken a journey to make it pass, and
  never report an entry point as verified through a different one.

## Feature entry contract

Each feature file starts with an H1 title and one paragraph on the behaviour a person sees, then exactly four H2s in
this order: `Sub-features` (short IDs, one line each), `How to get to it (user POV)` (every entry point),
`Driving it with verify-nova` (starts with `Preconditions:`, then labelled bullets pairing an action with its exact
step and observable result), `Gotchas`. Keep implementation detail out: name only user paths, handles, required
state, commands and proof. Each feature has a script in `../scripts/` that runs its main journey end to end.

## Features

- [Coding thread](./coding-thread.md) covers a chat with an agent: typing, sending, the live turn and its answer.
  Script: `scripts/coding-thread.txt`. Runs end to end on Windows.
  A reply streaming word by word is in the same file. Script: `scripts/stream-reply.txt`.
- [Pilots](./pilots.md) covers the Pilots list in Settings, the New Pilot form, and a Pilot's DM.
  Script: `scripts/pilots.txt`. Runs end to end on Windows.
- [Requests and Needs you](./requests.md) covers what waits for the person: a Pilot's ask on Home and in the
  sidebar inbox, and memory writes that wait in Requests. Script: `scripts/requests.txt`. Runs end to end on Windows.
- [Always allow](./always-allow.md) covers an approval card's Always allow for one Pilot or every Pilot, the rule
  holding across a restart, and removing it in Settings > Security. Script: `scripts/always-allow.txt`. Runs end to
  end on macOS.
- [Tools and connectors](./tools.md) covers Settings > Tools, its Connectors and adding an MCP server.
  Script: `scripts/tools.txt`. Runs end to end on Windows.
  Gmail into memory (add the fake Gmail server, Import, Memory's Requests) is in the same file. Script:
  `scripts/gmail-import.txt`. Runs end to end on Windows.
  The Web search row is in the same file. Script: `scripts/web-search.txt`.
- [Linked computers](./computers.md) covers Settings > Devices: this computer, linked ones, and Add a computer.
  Script: `scripts/computers.txt`. Runs end to end on Windows.
- [New thread](./new-thread.md) covers Settings > Chats' default model, New, and the short name a thread gets.
  Script: `scripts/new-thread.txt`. Runs to its quit on Windows, but New ignores the saved default (see its Gotchas).
- [Side threads and the right panel](./side-thread.md) covers a run that splits into side threads and the right
  panel that opens one. Script: `scripts/side-thread.txt`. Runs end to end on Windows.
- [Streaming run with many tool calls](./stream-tools.md) covers a coding run streaming 30 commands and folding when
  done. Script: `scripts/stream-tools.txt`. Runs end to end on Windows.
- [Context handoff](./context-handoff.md) covers changing the agent in the picker mid-thread: the box's line before
  the send, the divider, what was handed and the context meter. Script: `scripts/context-handoff.txt`.
- [Files and pages beside a chat](./files.md) covers file chips in an answer, the Files pane (Read and Source) and a
  page beside the chat. Script: `scripts/files.txt`. The Markdown half runs on Windows; the page chip crashes the app.
