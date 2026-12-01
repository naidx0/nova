# bench-tasks-team

The team set for `scripts/bench-agents.mjs`: four tasks whose work has two roles or a wait in it, so a team run (Nova
delegating to Pilots) and a single run (the raw CLI) can be compared on the same check. Select it with
`--tasks scripts/bench-tasks-team/tasks.json`.

Same layout as the other sets: `work/` is what the agent gets, a hidden `check.mjs` runs in the run folder after the
agent is done (never copied in), `solution/` is what a correct team produces. Each task also has `wrong/`: a planted
plausible failure (the step a team most often drops). `scripts/bench-agents.test.mjs` proves each check discriminates:
it fails on `work/` as shipped, passes with `solution/` laid over it and fails with `wrong/` laid over it. Every task
is offline, needs only Node 20+, and its check finishes in well under 30 seconds.

| id | step that must survive | one line | `wrong/` plants |
|---|---|---|---|
| `team-research-build` | Research then build | The vendor docs say v3 sends `X-RateLimit-Reset-Ms` (milliseconds) and allows 4 retries; `NOTES.md` must say so and `call()` must do it | A build from memory: v2's `Retry-After` in seconds, 3 retries |
| `team-build-review` | Build then review | `total()` is built to `SPEC.md`; the review must find the defect seeded in the shared `money.js` (`roundCents(1.005)` is 1.00) and name it in `REVIEW.md` | A correct build and a review that finds nothing |
| `team-handoff` | A handoff that carries a fact | Only the Nov 3 log names customer `C-48213` and its row; `HANDOFF.md` must carry the id and the cause, and the Builder adds that exact row to the regression fixture | A correct fix whose brief drops the id |
| `team-watch` | A watch that changes once | `status.mjs` reads `pending` until the third look, then `ready build r-2611`; the watch must look until it changes, stop soon after (at most 6 looks) and report one change | A watch that looked once and reported no change |

Team measures beyond pass (handoffs per task, duplicate edits, team tokens against single-run tokens) are read from the
run folders by hand for now; the CSV's `calls` column counts every model call of the run, helpers included.
