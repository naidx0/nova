# desk-list

No 10x that a person with up to 2,000 sessions would clearly feel, beyond the step the memory lane already has. Two cheap 10x fixes on narrow paths, one felt 5x.

Rerun: `bin/one cargo run --release --locked -p nova-desk --example hunt` (uncommitted, in .). Trial fixes: `hunt/hacks.patch`, not applied. Middle of 5 to 50 readings, mostly within 10%; sizes 100 / 2,000 / 20,000 sessions.

## 1. `@` in the box: 5x, not 10x
- Cause: `nova-desk/src/names.rs:261` `to_name` sorts everything and builds a full list entry for every match, then keeps 8.
- When: at least once per letter while the `@` list is open.
- Today: 0.49 / 7.1 / 81 ms. Trial: 0.14 / 1.4 / 17 ms (measured). Same offers for five searches at 2,000.
- Felt: a hitch per letter at 20,000; at 2,000 most of a 120 Hz picture.
- Fix: rank first, build entries only for the best 8. Could break order among equals. Risk low. Sure.

## 2. "In progress" in the Inbox: 13x to 1,250x
- Cause: `control.rs:118` `all_at_work` searches a list inside nested loops, about cubic in those at work.
- When: 1 to 3 times per Inbox redraw (by reading), so on agents' steps while it is open.
- Today, 40 / 200 / 1,000 at work: 0.52 / 8.7 / 544 ms. Trial: 0.04 / 0.10 / 0.43 ms (measured), same result at 40 at work.
- Felt: nothing at 40; stutter from about 200, which is rare.
- Fix: a set of who works and a map of who is under whom.
- Could break: row order. Risk low. Sure of the cost.

## 3. Names of changed files: 250x per call, small in sum
- Cause: `names.rs:583` `file_called` goes through all sessions twice, also for files that are no drawing.
- When: about 4 calls per shown file, up to 6 files, per draw of a "changed files" row (`window/src/talk/rows.rs:1782`).
- Today per call: 2.4 / 25 / 300 µs. Trial: 0.1 µs (measured). By calculation 0.6 ms per row at 2,000, 7 ms at 20,000.
- Fix: return early when the path is no drawing. Risk low. The row itself was not timed.

## The step that is being built already
- My numbers before your message: 1.6 ms at 2,000 and 30 ms at 20,000 with none put away; 0.16 and 1.7 ms with nine of ten put away.
- Helpers of a session that is put away are still walked: 14 ms at 20,000.
- Safe part: a working helper inside a program is in no list. Skipping `stale` for it gave 3.4 µs at every size.
- Traps for all others: `touched` orders `threads()` (new tab, Find), rows of equal rank and the day of a folder.

## Red on `next`
`storm::after_any_storm_the_desk_equals_a_fresh_one` fails with `--release` (10,000 rounds): "every session stands somewhere". Same four mismatches without my changes. The other 748 passed with all trial fixes. Debug checks (`lists_fit`) were not run.

## Fine already (2,000 / 20,000)
- Nothing new: 2 µs. A letter in the box: 7 µs. 40 list rows: 17 µs.
- Find, a letter: 0.18 / 3.5 ms. New tab, `talks_named`: 0.35 / 5 ms.
- Find open during a step: up to 2.6 / 45 ms.
- `tells`, each picture: up to 0.08 / 2 ms.
- Switching tabs: 0.17 to 1.6 / 1.7 to 31 ms; same sorting, not covered by the step fix.
- Opening from the kept list, once: up to 4.8 / 86 ms.
- 10,000 letters on each of two computers: 3 ms.
