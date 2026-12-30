# A step of an agent does not sort the list anew

Clean commits on `next` at fec3b18, head c5334be16478eed34750da7e66edb47f33ec3bc0. They are the second parent of a merge on this branch that took none of their files, so the
head can be fetched from here and a branch made of it. Not pushed under a name of its own.

## Draft for the description

10WH (10x Win Hunt)

A window sorted its whole list of sessions at nearly every step of every agent, because "reads" had become "runs". Now it does so only when
something that a list is made of is another one. In a recorded turn of 45 rows that is 2 times and not 22.

One step, middle of three runs, all sessions still in the list: 200 sessions 170 us to 4 us, 2,000 sessions 2.0 ms to 4 us, 20,000 sessions
47 ms to 5 us. A whole turn is 7 to 10 times less work.

It also mends a fault that the many sorts hid: "1 failed" stood at a session though the person had said something new there since.

Most people feel nothing of it. With some thousands of sessions that nobody put away it takes a hitch out of words that stream.

## Numbers

Linux, 4 cores, release without LTO, the same machine, versions by turns, three processes each. Middle of the three, least and most of all
readings in brackets. "First" is e9da317, "both" also has c5334be. `cargo run --release -p nova-desk --example steps 2000 none` (or `away`).

| sessions | | before | first | both |
|---|---|---|---|---|
| 200, none put away | one step | 170 us (160 to 230), 85 KB | 4 us, 4 KB | 5 us |
| | a turn of 45 rows | 3.9 ms (3.9 to 4.5), 2.0 MB | 0.58 ms, 0.3 MB | 0.59 ms |
| | 20 helpers, a step each at once | 0.23 ms, 125 KB | 0.03 ms, 44 KB | 0.03 ms |
| | the same with a new time, within a program | 0.23 ms | 0.23 ms | 0.03 ms |
| 2,000, none put away | one step | 2.0 ms (1.8 to 3.0), 504 KB | 4 us, 4 KB | 4 us |
| | a turn of 45 rows | 43 ms (41 to 45), 10.9 MB | 4.7 ms (2.8 to 5.7), 1.1 MB | 4.8 ms |
| | 20 helpers, a step each at once | 2.5 ms, 544 KB | 0.03 ms, 44 KB | 0.03 ms |
| | the same with a new time, within a program | 2.5 ms | 2.6 ms | 0.03 ms |
| 20,000, none put away | one step | 47 ms (41 to 51), 6.3 MB | 5 us, 4 KB | 5 us |
| | a turn of 45 rows | 1,060 ms (967 to 1,083), 138 MB | 105 ms (58 to 110), 13 MB | 106 ms |
| | 20 helpers, a step each at once | 59 ms, 6.3 MB | 0.03 ms, 45 KB | 0.03 ms |
| | the same with a new time, within a program | 60 ms | 60 ms | 0.03 ms |
| 200, 9 of 10 put away | one step | 63 us, 47 KB | 4 us, 4 KB | 4 us |
| | a turn of 45 rows | 1.6 ms | 0.33 ms | 0.34 ms |
| 2,000, 9 of 10 put away | one step | 195 us, 92 KB | 4 us, 4 KB | 4 us |
| | a turn of 45 rows | 4.5 ms | 0.64 ms | 0.64 ms |
| 20,000, 9 of 10 put away | one step | 2.5 ms, 494 KB | 5 us, 4 KB | 5 us |
| | a turn of 45 rows | 54 ms | 5.7 ms | 5.7 ms |

Helpers that have a session of their own cost the same as those within a program, but with a new time they still sort: they stand in lists.
Single readings of 4 us went up to 50 us.

**From when one can feel it.** A picture at 60 a second has 16.7 ms. On this machine a step alone goes over that at roughly 10,000 sessions
that nobody put away (between the two sizes, not measured there). On a processor four times slower, by plain multiplication and not measured,
2,000 cost 8 ms, half a picture, and 20,000 with 9 of 10 put away 10 ms. Below that it is only less work for the processor.

**The phone** has the same desk, as WebAssembly, so it is spared the same sorts. How long they take there was not measured.

## What the lists read of a session

Of `mark` they read only whether it works, asks, is fresh, seen, idle or stopped: `sign` gives `Works(_)` and `relist`, `listed`, `regroup`
(`rank`, `works`), `trouble`, `helped_one_settled` and `nova` never look into it. `Rows` counts and sorts by the same.

| read | by | makes the list stale |
|---|---|---|
| `mark` without its kind of work | all of them | yes |
| `touched` | the order of all lists | yes, but for a helper within a program that works before and after (second half) |
| `settled`, `pinned`, `from`, `workspace`, `group`, `name`, `limit`, `waits`, a command behind it, `times.later`, `without`, `waiting.held` | `listed`, `regroup`, `differ` | yes, as before |
| begin of the last stretch in `times.last` | `trouble` | moves only when the mark goes between works, asks and rests (`Times::note`), so yes |
| `line` | `halted`, only at rest | not by itself, as before; a session that works is never halted |
| `copy` | `fares`, only at rest | not by itself, as before |
| `inside`, `with`, `kind`, `routine`, `made`, `account` | who stands where | not by themselves, as before |
| the last wish in a talk | `trouble` | no, and that was the fault. It does now |

Two things hung on the many sorts without being in a list, and are kept: what one looks for is looked for again when the kind of work
changes (`finds`), and jobs and messages of helpers are looked at again (`told`).

## Tests

`crates/nova-desk/tests/listed.rs`: the count over the recorded turn (22 before, 2 now), the right `Show` for each kind of work and for whoever
is helped, the order in what runs for sessions, helpers with a session and helpers within a program, the search, the failed helper, and a
storm. After each event the desk equals one beside it that makes its lists every time, and in every second round also one just opened.
400 rounds of 60 events pass, 40 run by default without a release build.

Mistakes made on purpose: a new time of what works forgotten (order test and storm red), asking taken for working (storm red), the search
left out (search test red).

All of `nova-desk` 805 passed, 10 skipped. All of `nova-road` 156 passed, 1 skipped. Formatting clean, clippy says nothing of these lines.

## Not proven

A real window or phone, and how it feels. Real accounts. The slow processor is a multiplication. The letters of the slim list are not in the
storm. On `next` a new line alone does not look for the words again; that is as it was.
