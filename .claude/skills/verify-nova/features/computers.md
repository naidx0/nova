# Linked computers

Settings > Devices lists the computers a person's Pilots can run on: this one (with its work folder and whether Pilots
run here) and any linked computer or server, and Add links another one by a pairing code or over SSH.

## Sub-features

- `dev-list` shows this computer and every linked one.
- `dev-add` opens the Add a computer card from the header's Add.
- `dev-folder` asks for this computer's work folder while it has none.
- `dev-pair` links a second computer by its code (two machines).
- `dev-account` links two computers signed in to one GitHub account, with no code.

## How to get to it (user POV)

- Settings > Devices (`open settings:devices`).
- Profile's Computers row and its Add a device button, which open Devices.

## Driving it with verify-nova

Preconditions:

- None beyond the baseline: a fresh world knows only this computer.

- **List.** `open settings:devices`, `wait devices-add`, `wait 500`, `shot 01-devices-light`, `theme dark`, `wait 500`,
  `shot 02-devices-dark`. Settings opens as a sheet on Devices: where Pilots run, the Available list with this
  computer, named "Desk PC" on Windows and "Studio Mac" on a Mac ("Needs a work folder", Choose folder), Map and List, Add, and Mailbox.
- **Add, first time.** `theme light`, `click devices-add`, `wait add-device`, `wait 500`, `shot 03-add-light`,
  `theme dark`, `wait 500`, `shot 04-add-dark`. A fresh world has not accepted the peer-chats notice, so the Add a
  computer sheet says it in one line over its two ways: Link a computer or Link a server, a field for a code or a join
  link, Show my code instead, Connect and Cancel. There is no Accept: the first press that links is the yes.
- **Whole journey.** `run .claude/skills/verify-nova/scripts/computers.txt --run dev-1`: exit 0, four shots.
- **Linked by account (two computers).** `pair .claude/skills/verify-nova/scripts/pair-1.txt
  .claude/skills/verify-nova/scripts/pair-2.txt --run pair-1` (SKILL.md, Two computers on one machine): exit 0, four
  shots per computer. In each window's Devices the other computer shows as connected and marked GitHub (shots 01 and 02).
  The first starts a coding thread with a Pilot named Ada. The second shows that thread in its sidebar (shots 03 and
  04 on the second).
- **Linked by code (two computers).** `pair .claude/skills/verify-nova/scripts/pair-code-1.txt
  .claude/skills/verify-nova/scripts/pair-code-2.txt --run pc-1`: exit 0. The first shows its code (shots 02 and 03)
  and the second's ask (04), lets it in and lists the second as connected (05, 06). The second types the code (01),
  previews "Link to ..." (02, 03), waits with the number (04), presses Link on the held row (05) and lists the first as
  connected (06, 07). Each `peers.json` lists the other computer in `devices` and nothing in `device_accounts`.

## Gotchas

- `add-device` is the Show my code instead button inside the sheet, so `wait add-device` marks the sheet's second
  step, not a separate screen.
- `dev-pair` (by code) needs two computers: one `run` cannot prove it; `pair-code-1.txt` and `pair-code-2.txt` do.
- Linking by account polls a gist every 30 s, and both computers may create one at first, so give `wait 45000` before
  waiting on `device-1-account`.
- The work folder button opens the system's folder dialog, which the driver cannot answer; leave `dev-folder` at its
  ask.
