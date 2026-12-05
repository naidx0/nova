# Requests and Needs you

When a Pilot working alone needs a yes (a command it wants to run, a memory it wants to write, an invitation), the ask
waits for the person: on Home under Needs you, and in the sidebar's inbox, opened from the working line at the
sidebar's foot. The person answers there without opening the Pilot's chat.

## Sub-features

- `req-home` shows each waiting ask as a card under Needs you on Home.
- `req-inbox` opens the sidebar inbox from the working line, each request with Decline and Accept, then the live runs.
  It opens only while a request waits (a friend's or a computer's ask). A Pilot's tool ask is not one: with only
  that waiting, the line opens its menu of live runs instead (rows `sb-working-menu-working-<n>`).
- `req-answer` answers a request in place (Accept or Decline), and the Pilot's run goes on or stops.
- `req-memory` lists a Pilot's memory writes as requests the person accepts or declines.

## How to get to it (user POV)

- Home (`open home`), the Needs you section.
- The working line at the foot of the sidebar (`sb-working`), which opens the inbox (`sb-inbox`) while a request
  waits, else its menu of live runs (rows `sb-working-menu-working-<n>`).
- The Pilot's own chat, where the ask also shows.

## Driving it with verify-nova

Preconditions:

- `connect claude`, `pilot Bo` (seed): a Pilot.
- `work bo Add left-pad | ASK ExitPlanMode Add left-pad to the project` (seed): Bo starts a chat of its own in the
  world's `work/` folder; the fake asks to leave its plan. Full auto: a tool call of the person's own run never asks
  (`ApprovalHub::request_why`), so the ask is the agent's own, which waits in every run.

- **Running.** `wait sb-working`, `wait 4000`. The sidebar's foot shows the working line.
- **Home.** `open home`, `wait home-needs`, `wait 500`, `shot 01-home-needs-light`, `theme dark`, `wait 500`,
  `shot 02-home-needs-dark`. A card asks for the plan's go-ahead, naming Bo.
- **Working line.** `theme light`, `click sb-working`, `wait sb-working-menu-working-0`, `wait 500`,
  `shot 03-working-light`, `theme dark`, `wait 500`, `shot 04-working-dark`. The line says how many need the person; its menu lists Bo's run,
  which opens the chat. A tool ask is answered on Home or in the chat, not in the sidebar inbox.
- **Answer.** `click sb-inbox-0-yes` (Accept) or `click sb-inbox-0-no` (Decline) when the ask is a request row; then
  Bo's chat says ` ask 0 ExitPlanMode: allow` after an Accept and ` ask 0 ExitPlanMode: deny` after a Decline (the fake runs
  nothing).
- **Whole journey.** `run .claude/skills/verify-nova/scripts/requests.txt --run req-1`: four shots: Home's card names Bo
  and the plan's go-ahead, and the sidebar foot says 1 needs you. Rewritten for full auto 2e and not yet rerun.

## Gotchas

- `work` takes the Pilot's id (`bo`), not its name. Its prompt's ` | ` starts a new line; the first line is the
  chat's title, and only the person's own words should carry the fake's `ASK` line.
- The inbox lists requests first, then live runs (`sb-inbox-live-<n>`); a run's tool ask may show as a live row that
  opens the chat rather than a request with Accept and Decline. Check a shot before clicking `sb-inbox-0-yes`.
- `req-memory` needs a Pilot run that writes memory; the fakes have no switch for that yet, so it is not scripted here.
  Report it as not reachable with the fakes rather than proving it another way.
