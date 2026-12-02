# New thread

A person picks the model new chats start on in Settings > Chats, opens New from the sidebar, types and sends; the
thread starts on that model, works in the default folder, and after its first turn gets a short name of its own in
the header and the sidebar.

## Sub-features

- `nt-default` Settings > Chats > Model saves the default model for new chats (the menu filters as you type).
- `nt-start` New's chat box names the model the thread will start on.
- `nt-folder` a thread with no folder works in the default one (`Agent Work`; inside the run's world under a debug
  profile).
- `nt-name` after the first turn, the header and the sidebar row show a short generated name, not the typed words.

## How to get to it (user POV)

- Settings (the gear at the sidebar's foot, `open settings:threads`) > Chats > Model (`threads-model`).
- New in the sidebar (`nav-slot-0`; it also opens a Thread / Channel menu, which `key escape` closes), then the chat
  box (`composer-new-box`).

## Driving it with verify-nova

Preconditions:

- `connect claude` and `connect codex` (seed): both signed in, so the menu has a model that is not the first choice.

- **Default.** `open settings:threads`, `click threads-model`, `wait model-menu`, `type luna`, `key enter`. The Model
  row reads GPT-6 Luna; `store.json` `settings` has `settings.main` with
  `"default_model":{"provider":"codex","model":"gpt-6-luna"}`.
- **Start.** `click settings-back`, `click nav-slot-0`, `wait composer-new-model-name`, `key escape`, `shot`. The box
  should name GPT-6 Luna.
- **Send and name.** `click composer-new-box`, `type fix the login redirect on the signup page`, `send`, `wait 12000`.
  The header and the sidebar row read `Fix login redirect signup` (Claude names in sentence case, Codex in Title
  Case); `store.json` thread 1 has that title and `project` inside the run's world; `spawns.jsonl` has the run's
  `--model` and a second, cheap session (`--model haiku`) that named it.
- **Whole journey.** `run .claude/skills/verify-nova/scripts/new-thread.txt --run nt-1`: exit 0, seven shots.

## Gotchas

- Fails on its point today (product bug, 2026-12-02 at 0b20761): the default is saved, but New was already built when
  `connect` ran and nothing re-reads its model when Settings saves one, so the box still says Opus 5.5 Medium and the
  thread runs on Claude (`threads.agent` `claude`, `--model default`). The script still exits 0: read shot
  `05-new-on-default-light` and `store.json`, not the exit code, for `nt-start`.
- Settings is a sheet over the app: `open new` under it draws New behind the sheet, so close it with `settings-back`.
- `connect` must come before anything reads New's model; the step tells open chats a provider was added, as Settings >
  Providers does.
- Codex has no shot-mode turn table of its own beyond the canned answer; a Codex-run thread still gets a Title Case name.
