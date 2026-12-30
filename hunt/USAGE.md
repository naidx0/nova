# The change for the Usage page

Two commits on top of `next`, joined into this branch and clean by themselves. The head of them is the second parent of the merge.
Linux, 4 cores, release without LTO. `usage_cost.rs` (`parts`, `index`, `cut`, `small`) and `rest_cost.rs` (`j_question`) measure it.

**Taken:** other SQL for `begins`, which needs no index, and an index on `answers(talk, at)` made only once a known session of Grok is
read on. Whoever has no Grok keeps the file as it is. An index for everybody was measured and left: the file grows by about 60 %, the
first read of 170,000 answers takes 4.4 to 4.6 s and not 3.9 s, of 500,000 15.5 to 15.7 s and not 14.4 to 14.8 s. One new answer costs 0.01 to 0.02 ms either way.

## The whole question, one line more in the logs
Old and new by turns, three rounds of nine readings, middle of each round.

| Answers | Before | After | Written by calls, before | After |
| --- | --- | --- | --- | --- |
| 20,000 | 25, 26, 27 ms | 20, 18, 16 ms | 24 KB | 24 KB |
| 170,000 | 304, 301, 305 ms | 95, 101, 99 ms | 239 MB | 24 KB |
| 500,000 | 1248, 1323, 1394 ms | 288, 284, 295 ms | 1.5 GB | 24 to 65 KB |

About 1.5, 3 and 4.6 times. With 20 ms more for each fsync, at 170,000: 392 and 180 ms.

## The parts
| Answers | `begins` before | After, an old answer is there | One turn of Grok before | After | The one turn that makes the index |
| --- | --- | --- | --- | --- | --- |
| 20,000 | 9.9 ms | 0.04 ms | 2.8 ms | 0.10 ms | 12 ms |
| 170,000 | 223 ms | 0.26 ms | 34 ms | 0.17 ms | 131 ms |
| 500,000 | 1101 ms | 3.9 ms | 148 ms | 0.12 ms | 310 ms |

When no answer is old enough all are gone through: 13 ms at 170,000 and 25 ms at 500,000 (`e_usage`, "plain").

## Room and cuts
- The 1.5 GB are written into one temporary file again and again. The file itself was at most 17 MB (5.9 MB at 170,000).
- With 4 MB for temporary files and 170,000 answers the page has **no numbers at all today**: "The disk is full, so Nova could not
  save", nine of nine times. After the change nine of nine answers come.
- Making the index takes 14 MB of temporary room at 500,000 answers, 5 MB at 170,000, and is done while a log is read, never at the start.
- Without room for it: the turn of Grok goes in all the same and all answers are gone through, as before. It is tried again the next time.
- Killed 80 times in the middle, 40 of them with a slow disk: each file whole, no answer lost, the next turn went in.
- The code of before reads and writes a file with this index (`index`, run with the old code).
