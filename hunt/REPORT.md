# Background work of the engine: measured

Linux, 4 cores, 15 GB, release without LTO, files in the cache of the system, pretend data. Code of `next` at 76b8f43.
One measurement at a time. `middle (lowest to highest)`, at least five readings, except where one run is named.
All of it: `hunt/run.sh`, or one part: `hunt/run.sh e_usage`. The tests are in `crates/nova-host/tests/rest_cost.rs`.
"Written" is what the calls wrote. How much of that reaches the disk was not measured.

**In short: at rest the engine is fine, there is no 10x there. One question is not fine: that of the Usage page.
It has a real 10x for whoever has much, and most of it is one line of SQL that nobody had suspected.**

## 1. The Usage page: one question builds an index of all answers, and throws it away
`nova-store/src/logs.rs:395` (`begins`), called at `nova-host/src/logs.rs:106`. To say since when an agent is known, SQLite
joins `answers` with `talks`. `answers` has no index by talk, so SQLite builds one for this one question
(`SEARCH answers USING AUTOMATIC COVERING INDEX`), and from some size on writes it into a temporary file again and again.
After that `used` (same file, 406) goes through all answers to add up 90 days.

**How often:** on opening the page, after turns that end while it is open, and once a minute while somebody works and it is open.
Never while it is closed, and never at rest. **Who:** `begins` only costs whoever has Claude Code (the only one with `keeps`), and by
reading the code only for about the first 60 days with Nova: then `since` is older than 90 days. That is everybody new. `used`
costs everybody, always. Answers are never deleted from `logs.db`, so it grows.

`e_usage`, the parts alone:

| Answers known | `begins` today | written by it | `begins` asked in another way | with an index (talk, at) | `used` today | read sums by quarter of an hour |
| --- | --- | --- | --- | --- | --- | --- |
| 10,000 | 4.65 ms (4.50 to 5.15) | 0 | 0.34 ms | 0.01 ms | 3.63 ms | 0.05 ms |
| 50,000 | 29.0 ms (28.6 to 30.3) | 0 | 2.24 ms | 0.07 ms | 19.6 ms | 0.27 ms |
| 170,000 | 188 ms (188 to 206) | 241 MB | 12.6 ms | 0.66 ms | 55.1 ms | 0.91 ms |
| 500,000 | 965 ms (932 to 1064) | 1.5 GB | 24.6 ms | 3.05 ms | 223 ms | 2.62 ms |

The whole question from a window and back, `a_logs`, seven readings:

| Logs | Nothing new, today | One line more, today | With `begins` asked in another way (measured) |
| --- | --- | --- | --- |
| 100 MB, 8,500 answers | 12.3 ms (11.9 to 14.0) | 16.2 ms (13.8 to 18.5) | one line more: 10.0 ms (9.3 to 19.0) |
| 2 GB, 170,000 answers | 316 ms (302 to 380), 240 MB written | 318 ms (312 to 381), 241 MB written | one line more: 113 ms (105 to 164), 0.05 MB written |

10,000 short logs of helpers with 100,000 answers (`h_files`): 230 ms (216 to 353), 53 MB written.

**Ceiling.** The other SQL alone: 2.8 times quicker at 2 GB (measured), and nearly nothing written. With sums as well: all parts of
the question but `begins` and `used` took 12 to 13 ms at 2 GB, and the sums 1 to 3 ms, so about 15 ms instead of 318: **about 20
times (estimated from measured parts)**. At 100 MB nobody feels either.
**What a person feels:** with much history the numbers come a third of a second late, over a second at 500,000 answers. While
they work with the page open one core works that long each minute and after turns. The rest of Nova does not wait for it.
**The fix:** `EXISTS (SELECT 1 FROM answers WHERE at < known.since AND talk IN (SELECT id FROM talks WHERE agent = known.agent))`, which
gave the same answer in the measurement. As a second step sums by talk and quarter of an hour, kept beside the answers.
**Risk:** first step low, no change of the file. Second step medium: answers are changed and moved between talks later (`ON CONFLICT`),
prices change, the price depends on the speed of an answer, and helpers count only until some moment.
**How sure:** very sure of the cause and of step one. Fairly sure of the ceiling of step two, which was not built.

## 2. Grok: one more turn goes through all answers
`nova-store/src/logs.rs:291` (`there`). `b_grok`, one turn more of a known session, and the same with an index by talk:

| Answers known | Today | With an index |
| --- | --- | --- |
| 2,000 | 0.22 ms | 0.02 ms |
| 20,000 | 2.61 ms (2.59 to 3.15) | 0.04 ms |
| 200,000 | 37.6 ms (37.2 to 38.8) | 0.04 ms |
| 500,000 | 110 ms (107 to 120) | 0.05 ms |

A factor of 900 and more, and still **no win of its own**: only who uses Grok, only when its log is read (Usage page open, or every
10 minutes), and then a tenth of a second in the background at most. The one case that would be felt: a first read of many sessions
of Grok that have both files (`updates.jsonl` and `usage.json`) beside 200,000 answers, about 37 ms each, so 1,000 of them some 40 s
(estimated, once in a life). An index on `answers(talk, at)` cures this and `begins` together. Its price: 9.2 MB grow to 14.4 MB at
170,000 answers, made once in 95 ms (295 ms at 500,000). What it costs each new answer was not measured. Risk low.

## 3. The round of the inbox: dropped
`nova-host/src/brain.rs:505` and `:603`. The second one, not in the handover, reads and parses every row **while the engine is held**.
Every 2 minutes with a window, every 10 without. `g_round`:

| Sessions | All rows, engine held | All rows of the list | CPU of one round, about |
| --- | --- | --- | --- |
| 100 | 0.17 ms | 0.22 ms | 5 ms |
| 2,000 | 3.86 ms (3.83 to 4.76) | 3.62 ms | 25 ms |
| 20,000 | 46.8 ms (46.6 to 47.8) | 44.0 ms | 150 to 215 ms |

Somebody who asked the engine a tiny thing all the time waited 0.45 ms in the middle with and without rounds. With rounds at 20,000
sessions the longest waits were 64 and 63 ms, then about 45 ms, one or so for each round. So: one hitch of some 50 ms in two minutes for
very few people, and nothing at 2,000. No 10x that anyone feels. Others already work on these reads, so nothing is proposed here.
A new inbox reads 20,000 sessions in about 13 s, once. #677 changes `from_agents`, so this would also collide.

## 4. A terminal that rests: nothing on Linux, open on Mac and Windows
`nova-host/src/jobs.rs`, `quiet` and `keep`. `d_programs`, one run of 15 s each, after 15 s of rest:

| Programs on the computer | One look at all | 15 s without a terminal | 15 s with one that rests |
| --- | --- | --- | --- |
| 86 | 0.69 ms (0.59 to 1.49) | 1.5 ms of CPU | 11.7 ms of CPU |
| 586 | 17.7 ms (16.2 to 19.3) | 2.1 ms of CPU, 13 wakeups | 54.5 ms of CPU, 45 wakeups |

That is 25 times the rest without a terminal, and still 0.4 % of one core. No win here. Mac and Windows ask the system in quite other
ways: Windows opens each program (`nova-agents/src/runs.rs:949`) and reads the table of all ports each time. **Only a real Windows and a real Mac can say**:
run `d_programs` there. Its helper `uses` reads `/proc`, so that part has to be written for them first.
From about 3 % of a core on it would be worth it.

## Measured and fine
- **The whole engine at rest**, one window, 250 s, two rounds of the inbox in it (`i_long_rest`, one run each).
  100 sessions and 20 MB: 10 ms of CPU a minute (0.02 % of a core), 0.3 MB read, 2 KB written.
  20,000 sessions and 2 GB: 95 ms a minute (0.16 %), 8.3 MB read, 2 KB written, nearly all of it the two rounds.
  At most 15 to 19 programs or threads begun a minute on the whole computer, no matter whose. Wakeups of that run do not count: the
  counter lost threads that had ended, and is mended since. The run did not include `gh`, updates or a real agent.
  It was built with the feature `pretend` but had none of the pretend agents, whose test files cost about 2 % of a core at rest. Another
  lane saw 20 ms in 60 s for the real engine, which fits.
- **Logs are read once.** At 2 GB neither a restart (309 ms) nor one line more read the 2 GB again: 257 MB went through the calls in each, the
  same as with nothing new, and nearly all of it was the temporary index of 1. With the other SQL 10 MB are left. Confirmed.
- **The first read of the logs:** 100 MB in 0.14 s, 2 GB in 4.2 s and four questions, once.
- **The look at the logs every 10 minutes:** ten of them took 93 ms at 2 GB with nothing new, 9 ms each.
- **The walk through the folders:** 2,000 files 1.4 ms, 10,000 files 25 ms. **Places:** 1.3 ms at 2,000 files.
- **`Get::Spent`:** 1.6 ms at 1,000 turns, 14 ms at 10,000, 71 ms at 50,000.

## Not measured
- `gh`: read in the code are one program each 90 s for the cards and one more for each round of the inbox, with a window. What one start costs
  needs the real program and the net.
- Battery itself, updates, servers, routines that are due, dreams of the memory, mail. Files that are not in the cache of the system.
- Real people's sizes. How many answers a real `logs.db` has decides how much 1 is worth: `SELECT count(*) FROM answers`.

## What I would do
Step one of 1, now: one line of SQL. Then ask how large real accounts are before building the sums. Leave the rest.
