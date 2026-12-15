# Team files

A team file holds a person's Pilots, the channels they are in and their routines, so the set can be handed to someone
else or to another profile. The core writes and reads one (`crates/core/src/teamfile.rs`): export writes
`<team name>.nova-team.json`; import reads one, makes a plan that lists every Pilot with its instructions and the name it
will get, and writes only when the plan is confirmed. In the app, **Settings > Pilots** has **Export team** and
**Import team** beside New Pilot (`native/scenes/src/pages/settings/team_file.rs`, through `Api::team_export`,
`Api::team_plan` and `Api::team_import`).

## The file

```json
{
  "nova_team": 1,
  "name": "Studio",
  "pilots": [
    {
      "name": "Scout",
      "role": "Researcher",
      "instructions": "Cite every claim.",
      "agent": "claude",
      "model": "sonnet",
      "head": "circle",
      "routine": { "prompt": "Check the news.", "at": { "time": "09:00", "weekdays": [1, 2, 3, 4, 5] }, "paused": true }
    }
  ],
  "channels": [{ "name": "Launch", "pilots": ["Scout"] }]
}
```

`nova_team` is the format version and comes first. A file from a newer version is refused. Pilots are sorted by name
and channels name their Pilots by those names, so the same team always writes the same bytes. A routine wakes every
`every_minutes`, `on` an event (`app_start`, `thread_done`, `pr_opened`, `ci_failed`, `error_spike` or `new_email`, nothing else) or `at` a time of day, and `"paused": true`
is required: a team's routines arrive paused.

## What a Pilot carries

Generated from `teamfile::FIELDS`; a test fails when a field of a stored Pilot is missing here.

<!-- fields -->
| Field | In the file | Why |
|---|---|---|
| `id` | no | made again from the name where it lands |
| `name` | yes | a taken name comes in as Name-2 |
| `role` | yes |  |
| `job` | yes |  |
| `color` | yes |  |
| `head` | yes |  |
| `agent` | yes | by name; the profile's default when this computer cannot run it |
| `model` | yes | by name; the agent's default when this computer cannot run it |
| `effort` | yes | by name, with the model |
| `routing` | yes |  |
| `routine` | yes | always paused in the file and where it lands |
| `routine.prompt` | yes |  |
| `routine.every_minutes` | yes |  |
| `routine.on` | yes | app_start, thread_done, pr_opened, ci_failed, error_spike or new_email, nothing else |
| `routine.at` | yes |  |
| `routine.at.time` | yes |  |
| `routine.at.weekdays` | yes |  |
| `routine.at.since` | no | when it was set on this computer |
| `routine.enabled` | no | written as paused |
| `routine.project` | no | a folder on this computer |
| `routine.since` | no | when it was set on this computer |
| `routines` | no | older routines that watch sources by path or address |
| `device` | no | a computer |
| `approval` | no | access: the importing profile's own choice applies |
| `tools` | yes | by name; a connector's tool only when the importing profile has that connector |
| `created_at` | no | set where it lands |
| `pilot_uid` | no | portable identity across your computers |
| `mark` | no | its drawn look, picked again where it lands |
| `permission` | no | access: the importing profile's own choice applies |
| `ask_before` | no | access: the importing profile's own choice applies |
| `sandbox` | no | a sandbox on this computer |
| `spend_cap_month_usd` | no | money is set by the person who pays |
| `skills` | yes | by name; a skill the importing profile does not have is left out |
| `paused` | no | a Pilot arrives ready; its routine arrives paused |
| `voice` | yes |  |
| `voice.reply_words` | yes |  |
| `voice.cite` | yes |  |
| `voice.asks` | yes |  |
| `voice.tone` | yes |  |
| `instructions` | yes | at most 4000 characters (600 before; an older file reads unchanged); shown in full before the import is confirmed |
| `done_when` | yes |  |
| `rules` | yes |  |
| `memory` | no | what it may remember |
| `review` | no | names another Pilot by its id on this computer |
| `(fields a newer build wrote)` | no | this build cannot say what they do |
<!-- /fields -->

Never in a file: memory, chats, runs, keys and tokens, sign-ins, devices and computers, friends and people, access
modes, and any home folder.

## What import refuses

A file is a stranger's input. It is read straight into typed fields, and refused, with one sentence that names what is
wrong and nothing written, when it:

- is larger than 1 MiB, nested too deep, or has more than 64 Pilots, 64 channels or 64 Pilots in one channel;
- has a field this build does not know, or one given twice. A field that would make a Pilot run a command or reach a
  server (`command`, `url`, `server`, `mcp` and the like) has its own sentence;
- has something shaped like a key (the detector the run log uses, `proof::scan_secrets`), a home folder
  (`/Users/<name>/`, `/home/<name>/`, `C:\Users\<name>\`), or an invisible or direction-changing character in any text;
- has no name, no Pilot, a channel with no name or no Pilot, a routine that is not paused, two Pilots of one name,
  or a channel naming a Pilot the file does not have.

Export runs the same checks, also refuses the exporting profile's own home folder, and never writes a file larger
than import reads.

## What import does

- Nothing already there is replaced. A Pilot whose `@` name is taken comes in as `Scout-2`; a channel as `Launch (2)`.
- Imported Pilots carry no access of their own: the importing profile's choice applies to them.
- An agent this computer cannot run is swapped for the profile's default agent, with its default model when that is the
  same agent; a model it cannot run, for its own agent's default model. The sheet names those Pilots. A connector's
  tool with no such connector here, or a skill not found here, is left out and listed.
- It is one transaction: all of it or none of it, also when the app stops halfway.

## The sheet

Import team shows the plan before anything is written. First what differs from the file: the plan's notes in order
(a Pilot moved to a default model among them) and each left-out tool or skill with its Pilot. Then each Pilot by the
name it gets (and its name in the file when that one is taken), with every carried-in field that changes what it does,
says or runs on, whole: role, job, agent, model and effort, when to hand it work, instructions, done when, each rule,
its voice, its skills, the routine prompt with when it runs (tagged paused), and its tool list ("Any tool (no
list)": no tool limit, as a Pilot made by hand; "No tools" when every tool it listed was left out; an empty list is no limit, as the core reads it). The model is named,
the agent's default by name when the Pilot has none; an agent with no model list shows the agent alone. The file's own
words inside the app's sentences (the team's name, a Pilot's name in the file, and in a left-out line the Pilot by
its name in the file and the tool) are set in quotes, the first pair whose closing mark the words do not hold (“ ”, then ‘ ’, then « »). Only its colour and mark, which are looks, are not drawn. Then each channel
with its Pilots. Import hands the core the plan that sheet drew (each sheet holds its own); Cancel and closing write
nothing. One file dialog is open at a time, and the sheet covers every window, so one sheet is open at a time. A
refused file, a refused export or a profile that changed while the sheet was open shows the core's sentence, and
nothing is written (a refused file's sentence stays on Settings > Pilots until the person leaves the page); a profile whose store cannot be read or written says
`say::UNREACHABLE`, never the database's words. Export writes `<file>.part` and renames it; the team is named for the file.
