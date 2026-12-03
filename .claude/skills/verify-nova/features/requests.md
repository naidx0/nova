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

- `connect claude`, `pilot Bo ask_first` (seed): a Pilot whose own permission is Ask first.
- `work bo Add left-pad | ASK Bash npm install left-pad` (seed): Bo starts a chat of its own in the world's `work/`
  folder; the fake asks to run `npm install left-pad` with Bash.
- Home's "Pilots decide" off: `open home`, `wait home-autonomy`, `click home-autonomy`, `wait 500`. A fresh world has
  it on, and while it is on every Pilot is on full autonomy: its run approves every step on its own whatever its own
  permission, logging "approved on its own", and saved guardrails do not apply (`apply_setup` in
  `crates/seq-shell/src/live.rs`). Nothing waits then, so Home keeps the switch beside its quiet line. With it on the
  install never reaches Needs you, the run ends at once and `wait sb-working` times out.

- **Running.** `wait sb-working`, `wait 4000`. The sidebar's foot shows the working line.
- **Home.** `open home`, `wait home-needs`, `wait 500`, `shot 01-home-needs-light`, `theme dark`, `wait 500`,
  `shot 02-home-needs-dark`. A card asks to run `npm install left-pad`, naming Bo.
- **Working line.** `theme light`, `click sb-working`, `wait sb-working-menu-working-0`, `wait 500`,
  `shot 03-working-light`, `theme dark`, `wait 500`, `shot 04-working-dark`. The line says how many need the person; its menu lists Bo's run,
  which opens the chat. A tool ask is answered on Home or in the chat, not in the sidebar inbox.
- **Answer.** `click sb-inbox-0-yes` (Accept) or `click sb-inbox-0-no` (Decline) when the ask is a request row; then
  Bo's chat says ` ask 0 Bash: allow` after an Accept and ` ask 0 Bash: deny` after a Decline (the fake runs
  nothing).
- **Whole journey.** `run .claude/skills/verify-nova/scripts/requests.txt --run req-1`: exit 0, four shots (Windows 11,
  2026-12-02: Home's card reads Bo, Bash: npm install left-pad, with Allow, Deny and Later; the sidebar foot says 1
  needs you).

- **Both modes.** `run .claude/skills/verify-nova/scripts/autonomy.txt --run auto-1`: exit 0, twelve shots. With the
  switch off, Ada (Full access) pushes with no card and only Bo (Ask first) waits in Needs you; Ada's page has no
  "Always ask before" line, Bo's does; Main's "Ask before" card shows only once the switch is off. Settings opens as a
  sheet over Home: `key escape` closes it before the next Home click.

## Gotchas

- `work` takes the Pilot's id (`bo`), not its name. Its prompt's ` | ` starts a new line; the first line is the
  chat's title, and only the person's own words should carry the fake's `ASK` line.
- The inbox lists requests first, then live runs (`sb-inbox-live-<n>`); a run's tool ask may show as a live row that
  opens the chat rather than a request with Accept and Decline. Check a shot before clicking `sb-inbox-0-yes`.
- `req-memory` needs a Pilot run that writes memory; the fakes have no switch for that yet, so it is not scripted here.
  Report it as not reachable with the fakes rather than proving it another way.
