# Linked computers

Settings > Devices lists the computers a person's Pilots can run on: this one (with its work folder and whether Pilots
run here) and any linked computer or server, and Add links another one by a pairing code or over SSH.

## Sub-features

- `dev-list` shows this computer and every linked one.
- `dev-add` opens the Add a computer card from the header's Add.
- `dev-folder` asks for this computer's work folder while it has none.
- `dev-pair` links a second computer by its code (two machines).

## How to get to it (user POV)

- Settings > Devices (`open settings:devices`).
- Profile's Computers row and its Add a device button, which open Devices.

## Driving it with verify-nova

Preconditions:

- None beyond the baseline: a fresh world knows only this computer.

- **List.** `open settings:devices`, `wait devices-add`, `wait 300`, `shot 01-devices-light`, `theme dark`, `wait 300`,
  `shot 02-devices-dark`. Settings opens as a sheet on Devices: where Pilots run, the Available list with This
  computer ("Needs a work folder", Choose folder), Map and List, Add, and Mailbox.
- **Add.** `theme light`, `click devices-add`, `wait devices-add-card`, `wait 300`, `shot 03-add-device-light`,
  `theme dark`, `wait 300`, `shot 04-add-device-dark`. The Add a computer dialog: Link a computer or Link a server,
  a field for a code or a join link, Show my code instead, Connect and Cancel.
- **Whole journey.** `run .claude/skills/verify-nova/scripts/computers.txt --run dev-1`: exit 0, four shots.

## Gotchas

- `dev-pair` needs a second machine (or a second app on its own world and a peer network): one run cannot prove it.
  Report it as not reachable in one run.
- The work folder button opens the system's folder dialog, which the driver cannot answer; leave `dev-folder` at its
  ask.
