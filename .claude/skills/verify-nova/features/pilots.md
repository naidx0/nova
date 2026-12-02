# Pilots

A Pilot is an agent with a name, a face and its own permission; a person sees their Pilots in Settings > Pilots and in
the sidebar, makes a new one from New Pilot, opens one's settings, and talks to it in its DM.

## Sub-features

- `pilots-list` lists every Pilot on Settings > Pilots, with New Pilot in the header.
- `pilots-new` opens the New Pilot form from the header button.
- `pilots-detail` opens one Pilot's settings (its tabs, Remove).
- `pilots-dm` opens a Pilot's DM from the sidebar or its settings.

## How to get to it (user POV)

- Settings > Pilots (`open settings:pilots`).
- The sidebar's Pilots group, its add button (`sb-pilots-add`) and each Pilot's row.
- The first run, which makes the first Pilot.

## Driving it with verify-nova

Preconditions:

- `connect claude` and `pilot Ada` (seed): one Pilot exists, so the list is not empty.

- **List.** `open settings:pilots`, `wait new-pilot`, `wait 300`, `shot 01-pilots-light`, `theme dark`, `wait 300`,
  `shot 02-pilots-dark`. Settings opens as a sheet over the app on Pilots; Your Pilots lists Ada (Idle, Claude Code,
  its model, Full access) with New Pilot at the right.
- **New Pilot.** `theme light`, `click new-pilot`, `wait 500`, `shot 03-new-pilot-light`, `theme dark`, `wait 300`,
  `shot 04-new-pilot-dark`. The New Pilot dialog opens with a suggested name, Look, Colour, Access (Full access, Auto,
  Accept edits), Model, and Create Pilot and Cancel.
- **Whole journey.** `run .claude/skills/verify-nova/scripts/pilots.txt --run pilots-1`: exit 0, four shots.
- **Store.** `store.json` has Ada's DM thread from the seed and nothing else.

## Gotchas

- `pilot <Name>` makes a Claude Pilot with Full access; give the permission as a last word (`pilot Bo ask_first`,
  `act_then_tell`, `read_only`) when a journey depends on it. The Pilot's id for `work`, `channel` and `dm:` is its
  name in lower case for a one-word name.
- A Pilot's tools run through `seqd` beside the app; doctor fails when it is missing (`build` copies it).
- New Pilot is a dialog over the app, not a Settings page; Cancel closes it. Creating one is the real path for
  `pilots-new`: fill the name with `type` (the field has focus) and `click` Create Pilot's handle, then check the new
  Pilot in `store.json` and the sidebar.
