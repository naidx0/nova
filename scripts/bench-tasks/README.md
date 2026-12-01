# bench-tasks

Starter tasks for `scripts/bench-agents.mjs`: small, self-contained, offline, each done in under a minute by hand.

Each task folder holds `work/` (what the agent gets, copied fresh for every run), a hidden check (`check.mjs` or
`check.py`, run by the bench in the run folder after the agent is done; the agent never sees it) and `solution/` (the
files a correct fix produces, used by `scripts/bench-agents.test.mjs` to prove each check fails before the fix and passes
after it). `tasks.json` lists them: `id`, `fixture` (the folder to copy, relative to this file), `prompt`, `check` (a
shell command; `{task_dir}` and `{work}` are filled in), optional `timeout_s`.

Checks need `node` and `python` on PATH.
