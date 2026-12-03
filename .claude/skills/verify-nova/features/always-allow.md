# Always allow

An approval card's **Always allow** keeps a rule, so the same call is not asked again, after a restart too. The card
picks whom it covers: **Only <Pilot>** (the default) or **Every Pilot**, existing and new. Settings > Security lists
each rule under **Always allowed** with whom it covers and a Remove; after Remove the next such call asks again. A card
whose yes covers that call only (a credential read, a run another computer or person asked for, a workspace cap)
says why and offers no Always allow.

## Sub-features

- `aa-card` shows "Always allow for" with `q-scope-pick-<ix>-seg0` (Only the Pilot) and `-seg1` (Every Pilot) under
  the card's buttons; `q-third-<ix>` is Always allow, `q-once-<ix>` the one-call-only reason.
- `aa-scope` keeps the rule for the Pilot or for every Pilot: another Pilot's same call runs with no card.
- `aa-restart` holds the rule after the app starts again.
- `aa-list` lists it in Settings > Security (`rule-for-<i>:<whom>`, `rule-command:<command>`, `rule-remove-<i>`).

## Driving it with verify-nova

Preconditions:

- `connect claude`, `pilot Ada ask_first`, `pilot Bo ask_first` (seed), and Home's "Pilots decide" off (`open home`,
  `wait home-autonomy`, `click home-autonomy`): with it on every Pilot is on full autonomy and nothing asks.
- `--env FAKE_ASKS_FILE=$PWD/.claude/skills/verify-nova/fixtures/asks-rm-build.json`: the fake Claude asks to run
  `rm -rf build` on every turn, then says ` call 0 Bash: allow|deny`.
- `coding <pilot> <title>` and a message: in a new coding thread the card is item 2 (`q-third-2`).

Whole journey: `VERIFY_NOVA_ROOT=/tmp/vn run .claude/skills/verify-nova/scripts/always-allow.txt --run aa --env
FAKE_ASKS_FILE=...`: exit 0, thirteen shots (macOS, 2026-12-03). Ada's card offers Only Ada and Every Pilot; after
Every Pilot and Always allow, Bo's chat says "call 0 Bash: allow" with no card, also after the restart; the list shows
"This exact command", Every Pilot, `rm -rf build`; after Remove, Bo's card asks again, offering Only Bo.

## Gotchas

- The first `type` after `coding` can be lost before the chat box takes focus: the script types a line, `key
  shift-enter`, then the message it sends.
- In shot mode the fake reads only the person's words, and a group chat's prompt puts the author's name before them,
  so an `ASK` line does not reach its `^ASK` pattern: use the asks file.
- A checkout under a long path makes the approvals socket's path too long for macOS (104 bytes) and nothing can ask:
  set `VERIFY_NOVA_ROOT` to a short folder.
- Settings opens as a sheet: `key escape` closes it before the next thread's `type`.
