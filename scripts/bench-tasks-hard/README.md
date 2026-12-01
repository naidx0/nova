# bench-tasks-hard

The second task set for `scripts/bench-agents.mjs`, for when the starter set no longer separates the arms: the raw
CLIs and Nova all finish about 100% of `scripts/bench-tasks/`. These twelve need several steps of real agent work (run
the tests, read two or three files, find the rule in a README or AGENTS.md, check an edge case) and a strong model at
low effort fails some of them. Select the set with `--tasks scripts/bench-tasks-hard/tasks.json`.

Same layout and format as the starter set: each folder has `work/` (what the agent gets), a hidden `check.mjs` or
`check.py` (run by the bench in the run folder after the agent is done, never copied in) and `solution/` (the files a
correct fix produces; `scripts/bench-agents.test.mjs` proves every check fails on `work/` as shipped and passes with
`solution/` laid over it). Every task is offline, needs only Node 20+ (`node --test`, built-ins) or Python 3 (stdlib,
`unittest`), and its check finishes in under 30 seconds. The work folder holds the visible tests a developer would
have; the hidden check adds the cases the prompt and the README imply. Where the prompt says a file must not change,
the check compares it byte for byte with the shipped copy.

| id | language | one line | skill it tests |
|---|---|---|---|
| `js-csv-parser` | JS | Make a line-splitting CSV reader follow RFC 4180: quoted line breaks, `""` escapes, BOM, other delimiters, empty fields, unicode | Parser edge cases from a spec |
| `js-cross-module` | JS | `placeOrder` ignores the new stock that pure `reserve` returns; the fix must also be all-or-nothing across lines, as the README says | A bug that spans two modules, found by reading the other module's test |
| `js-dst-schedule` | JS | Daily reminders at a local wall-clock time across DST changes in any IANA zone, with the gap, the repeated hour and leap days, from `Intl` alone | Time-zone computation with DST and leap years |
| `js-order-states` | JS | An order state machine that drifted from its README: wrong transitions, a plain `Error`, history written before validation, a 30-day refund window | A state machine checked against the whole table of hidden transitions |
| `js-flaky-queue` | JS | A concurrency-limited runner returns results in completion order; the random-delay test that hides it must become deterministic | Diagnosing and removing flakiness in an async test |
| `js-grepl-invert` | JS | Add `--invert` / `-v` to a small grep: parser table, short-flag clusters, help text, counts, the exit-code convention | A CLI flag that touches parsing, help and behaviour |
| `py-ledger-refactor` | Python | Split a monolithic `process()` into `parse_line` / `validate` / `apply` while its results and error messages stay identical, checked against a frozen copy on random ledgers | A refactor that must keep a public API exactly |
| `py-interval-set` | Python | Implement a half-open integer interval set (merge, split, operators, equality, repr) from the README | An interface from a spec with hidden property-style checks |
| `py-perf-dupes` | Python | A quadratic duplicate finder has to handle 150k lines inside a 12-second budget without changing its results | Fixing a performance problem |
| `py-metrics-convention` | Python | Add `parse_size` to a package whose AGENTS.md demands an exported name in a sorted `__all__`, an `Invalid<Thing>` error, doctests, a test module and a CHANGELOG line | Following a project's conventions found in its AGENTS.md |
| `py-report-pipeline` | Python | Duplicate categories in a report: the reader breaks its "values are stripped" contract, not the summariser that shows the symptom | Running the tests to find which of three files is wrong |
| `py-settings-error` | Python | "settings.ini not found" comes from a broad `except` over an unset `${VAR}`; the fix must keep "not found" for a missing file and surface parse errors | Recovering from a misleading error message |

## Held-out split

Four tasks carry `"split": "held"` in `tasks.json`: `js-csv-parser`, `js-dst-schedule`, `py-ledger-refactor` and
`py-interval-set` (two per language; each has separated the arms at least once in the Oct 29 runs, and none was the
subject of a fix). They are never tuned on: no prompt, harness or brief change is made to fix one of them, and no one
reads their run logs while designing a change. The bench prints their flips on their own ("Held-out flips"); a change
is adopted only when pass is not lower and no held-out task goes from pass to fail. The other eight are the `open`
split, the ones a change may be designed against.

Checks need `node` and `python` on PATH.
