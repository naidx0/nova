# Context handoff

A person changes the agent in the picker partway through a thread. Before the send, the box says quietly that the
thread will be handed over. The send draws one divider over the message, "Context handoff", from-model, an arrow,
to-model, and the new agent answers knowing what happened before. Hovering the divider says what was handed. Pressing
it opens the handed text read-only, in a popover hung from the divider.

## Sub-features

- `ch-hint` the box says "Context handoff to <model> when you send" while the picker points at another agent.
- `ch-divider` the send draws the divider over the message; the stored rows settle it as delivered or failed.
- `ch-reveal` hover says the turns and tokens handed and what was left out; a press opens the handed text.
- `ch-failed` a handoff that did not happen says why in one sentence and offers Send again.
- `ch-meter` the context meter restarts on the new agent (empty until its session reports).
- `ch-back` back on the first agent, it gets only what it missed; the second divider reads the other way.

## How to get to it (user POV)

- A thread made from New: the model chip under the box opens the picker; another agent's rail tab, then one of its
  models.
- The same picker in any thread whose turns are its own (not a channel, a Pilot's chat or a group of agents).

## Driving it with verify-nova

Preconditions:

- `connect claude` and `connect antigravity` (seed): the world links the fake ACP agent as `agy`, which reads as
  Antigravity and offers Fast 1 and Deep 2. `connect` asks each agent for its models, as a finished sign-in does.
- The fakes answer in shot mode. Claude's turn edits `Export.tsx` and runs `npm test`.

- **A turn on Claude.** `click nav-slot-0`, `type ...`, `send`, `wait 12000`, `shot 01-claude-turn-light`. The answer
  with "Worked for 1s, 1 edit, 1 command".
- **Pick Antigravity (`ch-hint`).** `click composer-new-model`, `click model-menu-tab-Antigravity`,
  `wait model-menu-row-Deep 2`, `shot 02-picker-light` (Fast 1 and Deep 2 listed), `click model-menu-row-Deep 2`,
  `wait switch-hint`, `shot 03-hint-light`. "Context handoff to Deep 2 when you send" sits over the box.
- **Send (`ch-divider`, `ch-meter`).** `type ...`, `send`, `wait 9000`, `shot 05-handed-light`, `theme dark`,
  `shot 06-handed-dark`. "Context handoff  Opus 5.5 -> Deep 2" over the message, Antigravity's answer under it, and
  the context meter empty.
- **Reveal (`ch-reveal`).** `click switch-line-2`, `wait switch-handed-2`, `shot 07-open-dark`, `theme light`,
  `shot 08-open-light`. "Handed 1 turn, about N tokens." and the handed text (turn 1's ask, answer, command and file)
  above the divider, which stays where it was. `key escape` closes it.
- **Small window.** `window 720 480`, `shot 09-small-light`: the divider, the message and the answer, nothing clipped.
- **Store.** `evidence/store.json` has a `context_handoff` row right before the second `user` message and a
  `context_handoff_state` row with `"state":"delivered"` after it. Both name the same `run`.
- **Whole journey.** `run .claude/skills/verify-nova/scripts/context-handoff.txt --run ch-1`: exit 0, 44 of 44 steps,
  nine shots, `store.json` as above.

## Gotchas

- A thread made from New is a chat of the person and its agent. The picker's pick moves the chat's agent, and its
  sends are that chat's turns. The handoff happens there as in any thread of its own.
- Without `connect`, an ACP agent lists no models ("No models") until something asks it. Gemini CLI is never listed;
  Antigravity is the Google entry.
- The world's paths are absolute, so the handed text's "Files changed" names the run's world folder. Do not attach
  these local shots anywhere public. CI's script world has only fake Claude and Codex and sets the theme itself, so a
  pull request's `shots` block names `tests/fixtures/shots/context-handoff.txt` (the same journey on Codex, no `theme`
  steps), never this script.
- `ch-failed` cannot be reached from the real app with the fakes on purpose (a message too long to hand off is about
  96k tokens, and `type` enters one key at a time). Scene `201gf` and the shell tests cover it.
- `ch-back`: picking `model-menu-tab-Claude Code`, then `model-menu-row-Opus 5.5`, and sending draws the second
  divider, "Deep 2 -> Opus 5.5". The fake Claude opens fresh (no `--resume` in `spawns.jsonl`), so its handed text is
  rebuilt from every turn.
