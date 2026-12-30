# Wire between engine and window: what was measured

Not to be joined. Base is `next` at 76b8f43, and all file:line below are of that. Run it with `hunt/run.sh`.

Lines: **good** 60 ms, 100 Mbit. **loss** the same with 1% loss. **slow** 60 ms, 1 Mbit. **bad** 300 ms, 5% loss, 1 Mbit.
Middle of five seeds, spread in brackets, none where all five are equal to 1%. Times are on Tokio's own clock below a simulated
line with an endless buffer, bytes are counted below QUIC with ACKs and retries. "Ceiling" is measured with a hack unless it says
estimated. Real lines were not touched. Loss here is random; Wi-Fi hides most of its loss, so **loss** is kinder to BBR than
life may be. One session is 854 B on the wire, 20,000 are 17.1 MB.

## 1. Everything waits behind the first list. 9 to 16x, but once for each new device

**Cause.** One queue, first in first out, for each window (`frame.rs:54`, `:168`). `say_rows` (`nova-host/src/lib.rs:930`) puts the
whole list into it at once, so each reply and each talk stands behind all of it. Above 8 MiB, about 9,800 sessions, the engine
also stops reading what the window sends (`lib.rs:909`, `frame.rs:154`): a message typed then does not even arrive.
**How often.** First connect of a new device only. A cut or a reopened window asks for changes only (see "fine").

Asked for when the first part of the list is there, 2,000 sessions (`more::replies`):

| Line | Small reply, now | Replies first | Newest talk open, now | Replies first |
| --- | ---: | ---: | ---: | ---: |
| good | 1,461 ms | 165 ms | 1,564 ms | 269 ms |
| loss | 3,450 (1,928 to 5,356) | 214 (102 to 735) | 3,718 (2,114 to 5,676) | 326 (208 to 1,067) |
| slow | 12,654 | 1,407 | 13,562 | 2,321 |
| bad | 60,069 (50,362 to 64,973) | 5,787 (1,127 to 7,642) | 64,288 (55,823 to 69,115) | 10,234 (2,166 to 14,096) |

At 100 sessions nothing: the list is one frame. At 20,000 a small reply takes 16.0 s good, 59.7 s loss, 139 s slow, 689 s bad.
The hack only halves that, because the stop at 8 MiB still holds. With that gone it should be like 2,000: about 1.4 s on slow
(estimated, near 100x).
**The newest sessions also come last** (`ORDER BY rev`, `nova-store/src/lib.rs:475`): on slow the newest row is there after 14.1 s at 2,000 and
140 s at 20,000, while the first rows are there after 1.5 s. Newest first gives 9x and 90x (estimated from the first rows).
**Felt.** One pairs a second computer, sees old sessions only, presses the newest and nothing opens for 1.6 s at best and a minute at worst.
**Fix.** A second queue in `Line` for the parts of a list, taken only when nothing else waits, and the list put in part by part, newest first.
**Risk** medium: `Half` resumes a broken list by the order of `rev`, and changes of rows must not overtake the list.
**Sure** of the cause and the numbers: high.

## 2. The 64 KiB send window. 9x at 20,000 sessions, 3x at 2,000, and only without loss

`nova-road/src/dial.rs:58`. Whole first list, now and with 4 MiB: good 1,792 to 544 ms at 2,000, 16,334 to 1,813 ms at 20,000.
No gain on slow (14.1 s both), nor on bad; on loss 3.8 to 2.4 s with overlapping spreads. A long talk (110 KB): good 148 to 70 ms, loss 221
to 218, bad 3.4 to 3.2 s. A file of 3 MB on good: 4,957 to 2,844 ms.
**The comment there is right.** With replies first, a reply on slow waits 1,407 ms with 64 KiB and **8,398 ms** with 4 MiB (bad: 5.8 and
42.9 s). So a larger fixed window alone must not come. It has to follow the measured rate, and only together with 1.
**How often:** first connect, large files. **Risk** medium. **Sure:** high.

## 3. BBR in place of CUBIC, when a line loses packets. 7 to 50x with 1 and 2, but the library calls it experimental

| On loss | Now | BBR and 4 MiB |
| --- | ---: | ---: |
| List of 2,000 | 3,776 ms (2,370 to 6,395) | 537 (517 to 541) |
| Reply behind 20,000, replies first | 59,667 (54,080 to 62,383) | 1,200 (1,171 to 1,224) |
| File of 3 MB, one piece asked at a time | 12,799 (10,859 to 15,881) | 2,922 (2,772 to 2,988) |
| The same, four at a time | 12,970 (11,928 to 14,330) | 1,078 (988 to 1,103) |

On bad the list of 2,000 goes from 67.9 to 25.4 s. But at 20,000 with replies first it is worse, 696 to 854 s. On slow a little worse
(4%). A talk is 221 to 70 ms.
**Felt:** large files and lists on a lossy line. Words are fine without it.
**Risk** high: `noq-proto` says "Experimental! Use at your own risk", and random loss is its best case. **Sure** in the simulation, low for life.

## 4. A file from another computer holds up words. 4x to 5x on slow, no 10x

`PIECE` is 128 KB (`nova-host/src/place.rs:53`), 175 KB on the wire, one at a time. While 3 MB come, words are late by 746 ms on slow (p95 1,378),
3.8 s on bad (p95 8.2), 43 ms on good. Replies first, pieces of 16 KB and a window of 16 KB: 166 ms on slow (p95 249) and the file takes as long.
With the window left at 64 KiB 564 ms. The small window makes good three times slower, so this too needs one that follows the rate.
**How often:** each large picture or file one opens from another computer, up to 32 MB. **Risk** medium.

## 5. A running command sends its output again. 5x in bytes, 10x in delay only in a corner

`PRINTS` (`nova-agents/src/talk.rs:36`), whole items in `tell` (`nova-host/src/lib.rs`). The programs cut at **4 KB**, not 6,000 letters
(`nova-agents/src/words.rs:275`). And a window gets it **only for sessions it has open**: what 10 or 50 print unseen costs it nearly nothing (their rows do: section 8 and Limits).
20 s, a line of 120 new bytes 4 times a second, beside a session where words come (`more::prints`):

| Open of printing | Bytes, 4 KB tail | Bytes, only what is new | Word late p95, slow | bad |
| --- | ---: | ---: | --- | --- |
| 0 of 1 | 74 KB | 74 KB | 2 ms | 305 ms |
| 1 of 1 | 387 KB | 123 KB | 18 to 2 ms | 932 to 372 ms |
| 1 of 50 | 445 KB | 181 KB | 29 to 2 ms | 590 to 558 ms |
| 4 of 10 | 1,322 KB | 268 KB | 128 to 6 ms | **8,358 to 405 ms** |

(10 of 10 and 50 of 50 open do not happen; one reading on slow: p95 4.4 and 9.7 s.) One open command takes 120 kbit/s of a line. On good nothing is felt.
In frames like `Grow` it would be about 11x fewer bytes than now (estimated). Here on the same computer: 4 KB in place of 120 bytes costs 36 ms of
processor in 20 s with ten commands. Nothing.
**Felt** only with several panes that print on a very bad line. **Fix:** send what was added, or let a far window use `Up::Prints(false)` with `Get::Prints`,
which the phone has already. **Risk** low. **Sure:** high.

## 6. No compression. 3 to 4x, no 10x

First list 1.80 MB to 467 KB: slow 14.2 to 3.7 s, bad 67.9 to 18.0, good 1.85 to 0.65 s. A talk 111 to 40 KB: slow 926 to 377 ms.
Each frame was deflated alone. The test `the_relay_sees_sizes_but_the_road_does_not_shrink_repetition` is about safety, so that is for the lead.

## 7. A page of a talk carries what commands said. 2.6x

68 of 111 KB of a page are `out`. Slow 926 ms to about 360 (estimated from bytes). Near #669.

## 8. The hidden small window holds a second full line. 2x, all day long

**Cause, read and not run** (the window does not build on Linux). `makes` (`window/src/over/mod.rs:183`) opens it one second after the start, out of sight, on
unless the person turned it off. It is a whole `Nova` with a folder and a list of its own, and `roads` (`window/src/devices/mod.rs:207`) links it with every other
computer without asking whether it is the small one. So it watches the whole list there too (`w.watches`, `nova-host/src/lib.rs:1988`).
**Measured** with a second desk that opens nothing beside the first, five minutes, five seeds, MB an hour both ways (`more::seconds`). Spread under 2%:

| Work there | One window | With the hidden one | The hidden one alone |
| --- | ---: | ---: | ---: |
| Nothing | 0.1 | 0.1 | 0 |
| 5 sessions, a step each 15 s | 3.8 to 6.1 | 7.1 to 11.7 | 3.3 to 5.6 |
| 20 sessions, a step each 15 s | 13.8 to 22.6 | 27.0 to 45.0 | 13 to 22 |
| 20 sessions, a step each 5 s | 33.3 to 54.8 | 65.1 to 107.9 | 32 to 53 |

The first number of each is a session with 3 hours of work behind it, the second one with 40. The claimed 26 MB an hour at twenty sessions lies inside that.
A second line that is open but does not watch costs nothing that can be measured. On slow and loss the same bytes.
**First connect:** it fetches the list a second time. 2,000 sessions on slow: the first window has its list after 27.4 s and not 14.2. On good, loss and bad no difference in time
beyond the spread, only the bytes double.
**Felt:** nothing on a good line. On 1 Mbit the two together take up to 240 kbit/s, a quarter of it, and it counts on a phone's hotspot.
**Fix:** while a large window is there, the small one gets what that one hears, or links with other computers only when it comes up or stands alone.
It must still have a list at once when the shortcut brings it (catching up takes 0.4 s on good, 1.2 on slow), and it has to call when it is alone (`alerts::turn`).
**Risk** medium. **Sure** of the bytes: high. Of the cause: from reading only.

**Behind it, and larger:** each change between thinking and running sends the whole row again: name, first line, last line and up to 192 hours of work (`Times::hours`,
`nova-model/src/times.rs:18`). A row with 40 hours costs 1.7 times one with 3. Only what changed would be some 250 B with all around it: with the second line gone as well about 7 MB
an hour in place of 108, 15x (**estimated, not measured**). It runs whenever sessions work on another computer. The next thing I would measure.

## Fine, leave it

- Words: 0 to 2 ms late on good, loss and slow. A minute of words is 220 KB.
- Idle: 1.1 KB in 30 s. A rename: 932 B and one crossing, also with 20,000 sessions.
- Cut of 5 s in a long answer, words again after: good 386 ms, loss 831 (790 to 1,026), slow 635, bad 2.0 s (1.5 to 3.9). 35 to 49 KB. Nothing lost.
- Window opened again, nothing new: 136 KB, good 401 ms, slow 1.2 s, the same at 100, 2,000 and 20,000. 100 new ones: 1.9 s on slow. The 115 KB in it are the open
  talk, which comes whole again. One reading each, on good and slow.
- 20 helpers with 40 steps each in 10 s: 569 KB, done after 12.0 s on good, 12.2 on slow and 12.6 on bad.
- `Down::Waits`: 510 B a letter, 51 KB at 100. Only its size was measured, not how often it goes.
- On this computer (real time, `more::here`): the first list takes 1, 22 and 212 ms at 100, 2,000 and 20,000 sessions.
  With a desk behind it 2, 39 and 1,724 ms. That is the driver of the test, which calls `Desk::take` after each frame; the window does it once a picture.
  It is still a hint for the lane of the window: the cost of one `take` grows with the list.

## Limits

In 1 to 7 the engine's own clock went by real time and not by the virtual one, so the sign of life that each working session writes every 15 s is missing there. For
one session that is nothing. For the 50 in section 5 it is some 70 KB in 20 s (estimated) on top of what stands there, with and without the fix. Section 8 has it.
No real network, no relay, no installed app, no Windows or Mac. Data is made up; real sessions may be larger or smaller than 854 B. "Late" counts only words that arrived
within the 26 s, so on bad it is too kind. Processor times are of a cloud machine with 4 cores.
