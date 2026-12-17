# Round 2 work in progress

Apply in this order from the repo root, each `python wip-round2/<script> .`. Each script asserts every replacement
matched exactly once and writes nothing if one does not.

1. `p13.py`: content-hash `rev` (core `routine_rev`, `may_resume(t, asked)`, `routine_runs.rev`, `start_routine_run`,
   `routine_run_rev_of_thread`, string `ResumeIntent.rev`; shell `answer` and `claim`; rewritten version test).
2. `p14.py`: effective access (`only_looks(t, r)`, `RoutineRow.looks` and `pilot_reads_only`, `on_computer` through
   `placement` + `ask_pilot_on`).
3. `p12.py`: `Ask::Planned(Plan { rev, last })` revalidated in `claim`; `p12.py . mutant` leaves the check out, to watch
   `a_planned_start_starts_nothing_once_a_run_or_an_edit_came_between` fail.
4. `nit.py . test` (Allow NIT tests, constants and the changed fixture), run it to fail, then `nit.py . fix`.

Docs (CORE-API.md, USING.md) for 1 to 4 are not written yet. Delete this folder before the branch merges.
