# Hunt: rendering in `window/`. Report

One win of 10 times: **an answer that is one long list or table**. The rest is fine, rare, or not to be proven here.

Measured on Linux, 4 cores, release build without LTO, no graphics card (`hunt/run.sh` builds, `hunt/all.sh` runs). The whole
window builds and runs there. Times are what the window's thread works for one step: input, style, layout, building the scene.
What the card does is not in them. Two runs of the same thing differ by up to 15%, now and then more. A real computer gives
other times; the ratios should hold.

## 1. A long list or table that is still being written

**Cause.** `window/src/flow.rs:21` lets words go up to 30 times a second. Each time `show` (`window/src/talk/rows.rs:194` on `next`, `view.append`) has
the kit read its last open chunk again and build it anew (`lib/markdown-view/src/lib.rs`, `append`). For the kit a whole list or
table is one chunk, also a list with blank lines or code between its steps. So each step costs as much as all that is there, and
the whole answer its square. About one step in 12 to 18 is worse: `closed()` in `nova-desk/src/words.rs` ends an open mark, the
next text does not go on from there, and `set_source` builds the whole view. That is not the main cost: 36 of 635 steps.

**How often.** 30 times a second while such an answer is in sight. How many answers are such a list, and how long, nobody has
counted. An answer of paragraphs, short lists, code and small tables is quick already.

**One step near the end** (middle of the last tenth, 13 bytes a step, 26 to 52 at 20 KB; lowest and 90 of 100 behind it), and
with the hack: lists and tables in parts of 4 items, as long code already stands in parts.

| What | KB | today, ms | hack, ms | times | nodes laid out |
|---|---|---|---|---|---|
| steps with code | 2 | 7.1 (0.5..7.5) | 3.1 (parts of 8) | 2 | 878 to 281 |
| steps with code | 8 | 33.8 (1.3..76.5) | 2.9 (0.9..3.7) | 12 | 3599 to 86 |
| steps with code | 20 | 104.7 (97..113) | 7.2 (6.2..8.3) | 15 | 8895 to 120 |
| one table | 2 | 6.1 (5.8..6.6) | 2.3 (parts of 8) | 3 | 1221 to 231 |
| one table | 8 | 26.6 (22.6..29.4) | 2.2 (1.8..2.5) | 12 | 4682 to 122 |
| one table | 20 | 65.1 (60..71) | 4.0 (3.7..9.9) | 16 | 11599 to 152 |
| one plain list | 8 | 13.0 (0.8..14.4) | 1.5 (0.6..1.9) | 9 | 1603 to 35 |
| one plain list | 20 | 35.1 (31..38) | 3.8 (3.3..4.2) | 9 | 4016 to 59 |
| a mixed answer | 8 | 1.5 (0.6..2.3) | 1.5 | 1 | 29 |

Allocations a step at 20 KB: steps with code 155,033 to 2,744, table 164,854 to 3,518.

**The whole answer**, all steps together: steps with code of 8 KB 11.5 s to 1.4 s of work (635 steps), of 20 KB 19.2 s to 1.6 s
(395 steps). A table of 20 KB 13.5 s to 1.4 s. Of the thread at 30 steps a second: 8 KB 54% to 6%, 20 KB 146% to 12%.

**At 100 KB** (a word more, no hack run): a table 308 ms, 48,674 nodes. One paragraph 28.7 ms, a plain list 5.3 ms for a plain
word and 151 ms for a new line.

**What a person feels.** From about 8 KB on, pictures are left out while it writes. From about 20 KB on the window cannot keep up:
words come in jerks, and a key or the wheel waits up to 0.1 s, as it is the same thread. Reckoned from the times, not looked at.

**The fix.** Do in `write` for lists and tables what `open_code` does for code: what is whole stays in its own view, and only the
last few items are built anew. The parts have to look like one (numbers, gaps, one width for each column), or the kit learns to
keep the items of an open list, which is cleaner and means one more vendored crate.

**Risk: medium.** With the hack three old tests of `talk::` are red in 3 of 3 runs, and green without it:
`no_word_of_an_answer_moves_while_the_rest_of_it_comes`, `nothing_jumps_when_a_table_or_code_closes`,
`who_reads_further_up_is_left_there_while_words_come`. The hack ignores widths and gaps, so that is expected, and it is what a real
fix has to solve. It may cost some of the win: one width for all columns means that a wider cell lays out all rows. Of the 465
tests of `talk::` that are not ignored, 461 were green with it. The fourth red one, of a diagram, was green in 3 of 3 runs alone.

**How sure.** Of the cause and today's numbers: very. Of 10 times from 8 KB on after a real fix: fairly. Under 2 KB it is 2 to 3.

## 2. Code that is still being written: smaller parts

`PART` is 64 lines (`rows.rs`). 20 KB of code, a step near the end: 11.3 ms with 64, 6.6 with 16, 3.8 with 8. All steps: 5.3, 2.9
and 2.2 s. It is 2 to 3 times and not 10, for one number, and it never came over 16 ms. Risk low. Worth it only beside the first.

## 3. Very many sessions that are not settled: dropped

`Desk::tells` (`nova-desk/src/notice.rs:193`) goes over all awake sessions, twice a picture (`calls.rs:106`, `alerts.rs:189`). Each
change of the list sorts all of them anew (`Desk::take`, `nova-desk/src/lib.rs:3598`; which part of it is the dear one was not
measured).

| | 100 | 2,000 | 20,000 | 20,000, all but 50 settled |
|---|---|---|---|---|
| a picture for nothing, ms | 0.02 | 0.10 | 2.1 | 0.02 |
| a key in the box | 0.7 | 1.1 | 9.1 | 0.7 |
| one is done | 1.2 | 3.2 | 42 | 1.3 |
| a new tab | 5.3 | 8.5 | 49 | 5.2 |
| a letter in Find | 2.4 | 5.1 | 41 | 23 |

It is 10 times at 20,000 open sessions, which hardly anybody has, and nothing one feels at 2,000. No win by the rule of this hunt.

## Measured and fine

- **A talk of 10,000 rows**: a word more 1.2 ms (0.6 with 100 rows), a key 1.3 (0.6), the wheel 1.5 (0.9), its tab 9.1 (5.1). The
  same nodes are laid out with 100 rows and with 10,000. Until all of it is there: 142 ms, once.
- **The caret alone**: 0.3% of a core, nothing laid out, also beside a talk of 400 rows (0.5%). Thirty lights at work: 1%.
- **A hidden window**: 8 KB came in 10 s for 17 ms of work and one picture. The first picture after: 37 ms, once.
- **A picture of 24 million points**: one picture of the window with about 28 ms of its own work, once, and about 90 ms in the
  driver in software, which says nothing about a card. Then 0.02 ms.
- **A canvas of 5,000 things**: moving 80.9 ms, with 500 things 79.4. Nearly all of it is the card in software, 0.4 ms is ours. Only
  what is in sight counts.
- **Files of 100 KB and 1 MB** (code, CSV, JSON): the wheel 1.5 to 2.9 ms, the same for both. Markdown of 100 KB: a key 4.6 ms.
- A long change scrolled: 3.3 ms, 99 of 100 under 4.1. Many files open: 147 ms, once. A terminal that writes without end: 0.8 ms.
- **An answer that ends** is built once more as a whole: 103 ms for 20 KB of steps with code, 55 for a table. Once an answer.

## Not proven

- Anything of a graphics card, and what a real Mac or Windows computer needs.
- The 1.2 s of the first picture in `hunt_file` are likely the driver in software that starts: the same for 10 KB and 1 MB. The
  scene was then made warm in the test, and `hunt_file` was not run again.
- Resizing with a long table, and select all.

## The commands

```
hunt/run.sh                                                          # builds
hunt/all.sh "HUNT_SIZES=2,8 hunt::hunt_stream"                       # today
hunt/all.sh "HUNT_FIX=1 HUNT_ITEMS=4 HUNT_SIZES=2,8 hunt::hunt_stream"  # the ceiling
hunt/all.sh "HUNT_STEP=52 HUNT_SIZES=20 hunt::hunt_stream"           # one HUNT_KIND at a time: over a minute else
hunt/all.sh "HUNT_PART=16 HUNT_STEP=26 HUNT_SIZES=20 hunt::hunt_stream"  # code
hunt/all.sh hunt::hunt_answer hunt::hunt_talk hunt::hunt_list hunt::hunt_file hunt::hunt_still   # HUNT_SETTLED=1 for the list
hunt/all.sh "HUNT_PNG=<a picture> hunt::hunt_picture" "HUNT_SIZES=5000 canvas::measures::how_long_a_picture_takes"
```
`HUNT_LIMIT` is how many seconds one may take (60). A kind with a space in its name has to be set outside: `export HUNT_KIND="one table"`.
