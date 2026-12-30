# Store and its queries

**No everyday 10x found.** One for a window that was away (1), three that are rare or not felt.
Pretend data, Linux, warm cache. Sizes: 100 / 2,000 / 20,000 sessions (2,500 / 50,000 / 500,000 items, the largest 480 MB).

## Candidates
**1. Coming back to a talk sends all that was missed, not the last page.** `nova-store/src/lib.rs:482 open_thread`, sent by `nova-host/src/lib.rs:1159`.
Trigger: a window or phone was cut off while one talk went on:

| missed items | sent | engine |
|---|---|---|
| 100 (a page) | 60 KB | 0.18 ms |
| 1,000 | 604 KB | 2 |
| 5,000 | 3 MB | 10 |
| 20,000 | 12 MB | 50 |

Ceiling: 10x, 50x, 200x fewer bytes (measured sizes, no fix built). Felt on slow lines only: 3 MB at 1 Mbit/s is 25 s against 0.5 (sum).
Fix: when far more than a page changed, answer as for a new window (`anew`, exists).
Could break: reading place, kept history. Risk medium. Sure of the cost, not of how often. Near the wire hunter's part.

**2. Sessions found by name or page without an index, under the engine's lock.** `nova-store/src/tools.rs:113-176`, `nova-host/src/tools.rs:496`.
Trigger: agent tools that name a session. `named` 0.07 / 1.3 / 15 ms; `pages_at` 0.06 / 1.1 / 13; `called_like` 0.11 / 2.2 / 25.
Ceiling proven for the name query alone: 11.1 to 0.003 ms with an expression index (18 ms to make).
Felt: nothing (tool call 16-19 ms at 20,000). Risk low. Sure.

**3. Renaming a drawing reads every item, under the lock.** `at_work_on`, `nova-store/src/tools.rs:141`, from `follows.rs:83`.
5.8 / 18 / 131 ms. Fix: begin at the busy sessions (that query is 0.01 ms). Ceiling over 100x, estimated. Rare. Risk low. Sure of the cost.

**4. First start with existing sessions and no Inbox file: the first look waits for the whole intake.** `nova-host/src/brain.rs:500, 1008`.
First look 0.4 / 2.9 / 27 s; 8.9 s at 2,000 with 20 ms fsyncs. Later looks 7 / 24 / 200 ms, so about 100x (estimated).
It writes 7.5 GB for a 166 MB file; why is not known. 200 talks per transaction gave only 1.2x and no fewer bytes.
Once per computer. Fix: the look answers with what is there while `gather` goes on. Risk low. **#677 changes this file: wait for it.**

## Fine already
- fsyncs of nova.db: short turn 3, make/rename/settle 1, tool call 0.04, streamed words 0. Other files add 2 per turn. At 20 ms each a short turn takes 109 ms, not 36.
- Flat at all sizes: last 100 of a talk 0.11 ms, older 0.12, changed rows 0.001, new item 0.06, thing row 0.02.
- One-second save: rewrites the whole answer but stops at 256 KB. One answer 0.6 ms, 20 at once 14 ms (47 on the slow disk).
- Search at 500,000 items: rare word 0.04 ms, common 3.4, worst half word 88.
- Deleting 100,000 items: 1 ms to answer, then 6 s in the background, longest hold 2.5 ms (64 on the slow disk).
- `logs.db`, 300,000 answers: 0.008 ms per read; 55 for Grok, in the background.

## Not measured
Cold cache, Windows, real slow lines, the window's part in 1, log growth during a deletion.

## Again
In `.`, uncommitted: `crates/nova-store/examples/hunt.rs` (`fill`, `read`, `write`, `catch`, `delete`, `logs`; arguments in `run1.sh`, `run3.sh`), and `crates/nova-host/tests/hunt.rs` (`hunt::hunt`, `hunt::inbox`). Scripts and raw output (4 at 100 and 2,000 is lost): `hunt/`.

Open pull requests: #675, #676, #677. Only #677 overlaps (4).
