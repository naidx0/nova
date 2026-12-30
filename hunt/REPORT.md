# Changes, git, files

One proven win far over 10x: a `node_modules` that git does not ignore. It goes into every turn and every look.
All on Linux (git 2.43). "Slow" = a `git` wrapper that sleeps 30 ms first, to stand for Windows; no real Windows was measured.

## Git processes today (1,000 files, one remote)

| Act | git | Linux | slow | where |
|---|---|---|---|---|
| Folder opened first time | 2 | 4 ms | 69 | repo.rs:111, settings.rs `now` |
| Agent program starts (look ahead) | 2 | 8 | 74 | lib.rs:285, turn.rs:1835 |
| Turn begins | 1 | 7 | 40 | lib.rs:290 |
| Step, first on a file / next | 2 / 1 | 5 / 3 | 71 / 36 | lib.rs:330-331 |
| Step of 3 files at once (Codex) | 12 | 32 | 428 | lib.rs:318-331 |
| Turn ends | 2 | 9 | 77 | lib.rs:345, 378 |
| Look, something changed | 20 | 45 | 692 | see.rs:158, 317 |
| same, with an unsent commit | 22 | 39 | 757 | same |
| Look, nothing new | 2 | 8 | 70 | see.rs:161, 176 |
| Session tab opened (branch) | 0 | - | - | place.rs `branch`, reads HEAD |
| Changes tab opened | look + 13, and `gh` | +23 | +454 | pull.rs:317, 338 |
| Branch list at the foot | 1 | 2 | 34 | out.rs:297 |
| "@" typed | 1 | 31 (20,000 files) | - | host tools.rs `files` |

Turn with 10 edits of 5 files: 18 git; about 200 more if its Changes tab shows (sum of the rows).

**How often a look runs** (window changes/mod.rs:350): only while a Changes tab is in sight. Then after each finished file edit, at a turn's end, when the session rests, when the window comes to the front, and after a press. Never two at once per tab; many collapse into one more. No tab in sight: none. So the look matters to who watches; begin and end hit everybody. Read from code, not measured in real use.

## Candidates

**1. One git per 64 untracked files, left-overs too** (repo.rs:340-345). Risk low, very sure.
`fresh` also holds what `is_left_over` has just thrown out, so `node_modules`, `__pycache__` and the like are asked again at every begin, end and look.

| begin | today | hack |
|---|---|---|
| node_modules 1,000 | 34 ms, 17 git | 8 ms, 1 |
| 5,000 | 146, 80 | 7, 1 |
| 20,000 | 532, 314 | 23, 1 |
| 20,000, and 20,000 tracked | 1,554, 314 | 35, 1 |
| 50,000 | 1,304, 783 | 44, 1 |
| 5,000, slow | 2,735, 80 | 41, 1 (67x) |
| look, 5,000, slow | 3,216, 93 | 494, 14 |

(20,000 and up: one reading each.) Same without a repository: 15,000 files 380 to 28 ms.
Feels: a message waits up to 2 s before the agent starts (host changes.rs:29), and a turn's end is held up to 20 s (:33). Sessions in one repository queue behind one lock.
Fix: take left-overs out of `fresh` first; then, above 64, read the list once.

*The other session's claim*: "at every look" is wrong for ordinary new files. They are asked about once, then sit in Nova's index: 5,000 cost 352 ms and 85 git the first time (hack 239, 7), then 14 ms and 1 git. They come back when the person's index changes; a plain `git status` rewrote it in my check.
Crossover, ms, chunks / whole list:

| new files | 1,000 tracked | 20,000 | 100,000 |
|---|---|---|---|
| 1 | 1.4 / 1.5 | 2.4 / 4.3 | 8.7 / 17.8 |
| 16 | 1.5 / 1.5 | 3.5 / 4.6 | 15.5 / 17.9 |
| 64 | 1.5 / 1.4 | 6.1 / 4.5 | 29.5 / 18.8 |
| 128 | 2.9 / 1.4 | 11.6 / 4.7 | 53.7 / 18.6 |

Their rule (whole list from the second chunk) is right. Could break: a file renamed only in upper/lower case on Mac or Windows; Linux cannot show that.

**2. One git (two if it existed) per changed picture** (see.rs:571-572, repo.rs:478). Each new look: 100 new pictures 187 ms, 115 git; 1,000: 1,675 ms, 1,015 git. Skipping it: 30 ms and 132 ms, 15 git. Real fix is one `cat-file --batch-check`, so one git more. Risk low, sure; rare.

**3. What a push would send, at each look** (see.rs:409, out.rs:136). It is 12 of 22 git; with `for-each-ref` (see.rs:175) 13, but that one stays as part of the key. Skipped: 39 to 22 ms; slow 757 to 348. **2x, not 10x.** The lock is held throughout.
Their list of inputs is nearly complete. Missing: `refs/replace` and `.git/shallow` (both changed `git log` in my check), and a tag named like the branch (`--short` then says `heads/work`). "Config" must include global and included files; settings.rs `Known` already watches them. Risk medium: an old answer offers a wrong push.

**4. A step that names no file** (lib.rs:318-331). Codex says "3 files" for a patch of several (codex.rs:1441), so the whole folder is looked at, then 1 to 2 git per file: 100 new files 310 ms, 105 git; 500: 1,536 ms, 505. Estimated after: about 6 git. Fix: hand over the paths, ask in one batch. Risk medium; usually few files.

**5. state.json rewritten and synced at each step** (lib.rs:409, repo.rs:39). With `core.autocrlf=true` each remembered turn holds the names of all changed files twice. After 50 turns, 1,000 untracked: 5.8 MB, step 16 ms; 5,000: 29 MB, 78 ms; 10: 93 KB, 3 ms. Estimated 5x to 25x at those sizes only. Fix: keep each map once. Risk medium (old files must still open).

## Already fine
- Begin, 1,000 / 20,000 / 100,000 files: 6 / 17 / 83 ms; step 4 ms at all sizes; look after one line 36 / 62 / 213 ms.
- 20 sessions beginning at once: 114 / 399 / 1,318 ms.
- One file, 50,000 changed lines: look 457 ms; 300 lines of it under 1 ms.
- 1,000 steps in one turn: 3 ms each, no growth to speak of.
- "@": 100,000 files 97 ms in all, a letter 0.04 ms.
- Copy of 20,000 files: made 425 ms, counted 76. `throw` left out as asked.
- Skills: read, not measured. Scanned when a program starts, capped at 8,192 entries.

## To repeat
`crates/nova-changes/tests/hunt.rs` in ., uncommitted (copy: scratchpad `changes/hunt.patch`):
`bin/one cargo test --release -p nova-changes --test hunt -- --ignored --nocapture --test-threads 1 b_left_over` (also `a_sizes c_ d_ e_ f_ g_ h_ i_ j_ k_`). `HUNT_ONE=1` = hack for 1 and 2, `HUNT_OUT=1` for 3 (both sit in `src/`: remove before building).
With HUNT_ONE 81 of 84 tests pass. The three: hunt.rs is not listed in all.rs; picture sizes are 0 in the hack; `out::to_see_what_goes_out...` is red here without the hack too.
