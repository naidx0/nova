# Nova v2 design guide and kit

> Historical: the round files this guide names were deleted; `round-18.html` and `brand-book.html` are current, and `.claude/skills/nova-design/SKILL.md` holds the live rules.

The rules the round 9 study (`round-9.html`) settled on, updated for round 12 (`round-12.html`) and `DESIGN.md`, in one place. The study is the reference for how
each looks and moves; this file is the reference for why. Nothing here is wired to `native/` yet: these are
explorations, and the Rust is untouched until a direction is picked.

## How the app is organised

- **Rail.** Threads (code), Workspace (people and Pilots), Command Center, Artifacts, search, settings. The Threads
  and Workspace buttons switch the list and the main view together.
- **Thread list.** Sections Pinned, Active, Settled (ten shown, then "Show more"), after T3 Code. A live thread is a
  two line card: title and status, then project, computer, sub-agents and PR. A settled thread is one grey line.
  Active sorts by what needs you first. No sub-agent tree and no Pilot faces in the list.
- **Status sits where the time would.** On hover it fades out over 150 ms and Pin, Settle and More slide in. Archive
  and Delete are only in the context menu.
- **A thread.** The conversation in the middle, the overview floating beside it, the composer below. The panel on
  the right is closed by default and holds only tools.
- **Overview.** Quiet 252px cards floating beside the chat: Tools (all eight, inline), Environment (where it runs,
  branch with its diff, PR), Running (dev servers, then up to three sub-agents, then "N more"), Context (one bar), Usage
  for the thread's provider (one row per window), Output. Detail lives in tooltips. It hides when the chat column is
  under 740 and while the tools panel is open.
- **Tools** (Preview, Changes, Files, Terminal, Browser, Plan, Side chat, Traces). All eight sit in the overview's
  Tools card; any of them opens the docked panel on that tab. The title-bar button opens or closes the panel directly,
  and the panel's + is an anchored menu. No centred palette or modal. The tool the agent is using carries a Sky wash
  and dot; open tools carry a small grey dot.
- **Workspace.** Channels and messages, plus Activity. Pilots are routed from here and nowhere else: pick a Pilot in
  "Route to" and its @name goes into the message. Creating Pilots comes later.

## State and colour

Sky means needs you, and only that.

| State | Colour | Row treatment |
| --- | --- | --- |
| Needs you | sky | sky status, sky edge, title weight 500 |
| Failed | red | red status, red edge |
| Plan ready | violet | violet status |
| Done, unread | green | green status, bold title until opened |
| Working | plain | spinner and live duration |
| Queued, paused | grey | stepped back, "Queued 2nd", "Paused" |
| Settled | grey | one line, project tile in grayscale |

## Conversation

- A run is a list of steps; each is a link to where it happened (file to Files, edit to Changes, command to
  Terminal, plan step to Plan). The target flashes once.
- A live run shows its last finished step and the one line happening now, with the shimmer on that line only.
  Earlier steps fold into "N steps". A finished run is one line, "Worked for 2m 10s".
- The same step in a row is one line with a count ("Ran cargo nextest 3 times"). Thinking in a row adds up.
- A thought is one line with its first words; opened, long thinking scrolls in a short box.
- Sub-agents are rows in the chat: working mark, task, model, time. Open one in place for its last step and Stop.
- Anyone else speaking to the agent, a person or another agent, is a bubble on the left with their name.
- The plan sits on the composer: the step running now and "2 of 7". Steps are read only; the agent moves them. Right
  click a step to edit its words, ask about it, or ask the agent to skip it.
- A long thread keeps a fade under the header and a "Latest" button once you scroll up.

## Composer

- Permission and model sit as plain text, no pill, no chevrons. Effort is a set of bars beside the model, one per
  level the provider offers.
- Permission modes are the provider's own: Claude Code (Ask, Accept edits, Plan, Auto, Bypass), Codex (Read only, Ask,
  Auto, Full access), and Nova's approvals for models Nova routes itself (Ask, Accept edits, Full access). Changing
  model changes the list. Shift Tab cycles every mode except the one that never asks. That mode is worktree only.
- Model picker: one list grouped by provider with how it is paid for (no plan meters in the picker); each model says
  what it is for and its context. Effort is a segmented track named by the provider's levels. "Make it the default" at the foot. Ctrl Shift M opens it.
- Send is a round button; stop is the same button with a square.

## Kit

- **Type.** Geist for everything people read, Geist Mono for code only. Tabular figures for numbers.
- **Icons.** Phosphor Regular (MIT), 256 grid, `currentColor`. 138 are mapped in `src/icons8.cjs`.
- **Spinners** (oxyn geometry, one family per kind of work; nothing that waits on you moves):
  ring for working and waiting (the 7 by 7 sheet lit where 1.5 <= distance <= 3.3, 28 dots, only the lit dots are
  drawn), arc for commands, bars for reading, dots for searching, wave for thinking, square for editing, plan for
  planning. Needs you is the ring at rest in sky; queued is the ring at rest, dim.
- **Pilots.** Out of threads, sub-agents and the overview for now. They return in their own mode. The Kit page still
  shows the twelve shapes and colours from `native/kit/src/marks`.
- **Meters.** Label, 3 to 4 px bar, even pace tick, figure. A line only when the window is running ahead or out;
  the rest is in the tooltip.
- **Motion.** Hover 120 ms EaseOut. Menu in 160, out 100. Fold 220 on the soft curve. Panel and sidebar 200 on glide.
  Sheet 240 on drawer. Shimmer 2.4 s linear, one line only. Reduced motion lands moves at once and keeps fades under
  120 ms; Settings, Appearance overrides the system.
- **Tooltips.** After 380 ms, inverted ground, one short sentence, never the only way to see something.
- **Sizes are yours.** The list (232 to 440) and the panel (340 to 760) have drag edges; arrows nudge, double click resets.
- **Right click edits.** Threads, plan steps, messages, files, tool tabs, sub-agents and artifacts each have a menu;
  the menu key and Shift F10 open it too.

## Rules that carry over

No middle dot characters anywhere (separators render as a gap). Every value is a token from
`desktop/src/theme.css` (`docs/brand/v2/tokens.json`). Light and dark are both checked for every screen. Fake binaries only in
tests. Backend behaviour follows `docs/plans/NOVA-V2-MASTER-PLAN.md`.

## Rebuilding the study

`src/build.py` inlines the sources into one page; set `PKGS` to a folder holding the unpacked `geist`,
`@phosphor-icons/core` and `@iconify-json` packages. `src/itest.cjs` drives the interactions with Playwright (70
checks). See `README.md`.

## Open for next round

Pilot creation and control; the Kit page without Pilot marks; Changes with staged and committed scopes wired to real
data; the thinking stream shown live token by token.
