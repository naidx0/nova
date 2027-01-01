# Sessions brought over from other programs

## Sub-features
The list of old sessions, bringing some of them, going on in a copy, an agent that asks for them. The rules: [docs/bring.md](../../../../docs/bring.md).

## How to get to it
"Import sessions" in the menu of the list, at its foot, in an empty list, or the yes to an agent that asks: `tool use_tool {"tool": "bring", "arguments": {"find": "checkout"}}`.

## Driving it with `nova-try.sh`
Logs that you made up go into the data folder of the try, never into a real home: there Nova looks for `.claude/projects/<any>/<session>.jsonl` and
`.codex/sessions/rollout-<session>.jsonl`. How a line looks: `claude` and `log` in `crates/nova-host/tests/bring.rs`. They belong to the user that Nova
runs as, and nothing in that folder is opened to others, or the engine does not start.

The list goes only to a line that watches: say `{"watch":{"since":null}}` first, then `{"get":{"id":5,"get":"sessions"}}`. Then `Act::Bring` for a row, with
its own `id`, `agent`, `session`, `folder` and `size`.

What to look at:
- `sha256sum` and the time of every made-up log before and after. All the same.
- Kill the engine with a log of 30 MB on its way, `nova start`, look: not here. Bring it again: here, whole, and `clearing` in `nova.db` is empty.
- A second line that does something small all the time meanwhile: how long its longest wait was.

## Gotchas
- Not proven by it: how the real Claude Code and the real Codex make a copy, and the window, which `left::bring::` drives.
