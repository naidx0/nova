# Hunt: the phone page. What was measured

Base `next` at 76b8f4328. Measuring code only, never to be joined. All data is made up.

**There is one win of 10x and more, and it is on the path that runs most: each streamed piece makes everything again.**
It grows with the number of sessions. With 100 sessions the work shrinks as much, but nobody would feel it.

## How it was measured
- **Machine**: Linux, 4 cores, Chromium by Playwright, 390 x 844. "Old phone" is this machine slowed 6 times. No real phone was used.
- **Native**: `cargo run --release --locked -p nova-road --example cost -- sessions|talk|answer <sizes>`, 9 readings.
- **Wasm slowed for real**: `node hunt/wasm.cjs <sessions> <talk> <answer> 6`, 5 readings. The engine runs in the page and not in a
  worker, because Chromium slows only a page. The slowing comes in slices, so the ceilings are 20 at a time, divided.
- **The whole page**: `node hunt/all.cjs sessions|talk|answer|skips|stream`, 7 readings. In `stream` the worker waits at full
  load after each piece of work, by the ratio of one fixed piece of work in the slowed page and in the worker (6.2 to 6.9). In the
  other modes the worker is at full speed.
- Numbers are the middle, with least and most in brackets. No network and no real agent is in these runs.
- Two assumptions, not measured: 20 pieces a second, and nine of ten sessions settled. How many sessions a real person has is not known.
- The setup of the hunter before was wrong: the made-up account had no main agent and its talk had a hole, so the desk showed one
  row and no owner. That is mended. The hang did not come back after the change of `onmessage` that was already there.

## 1. Each event makes the whole picture again
`worker.rs` `run` calls `tab::with_saved` after every event it draws. `tab.rs` `view` makes a JSON value of every session, settled
ones too, and of every row of the open talk. `news` compares all of it and copies. `threads` goes whole when one session differs.
The desk already says what changed (for a piece it is `Show::Rows` alone), but `dispatch` uses only a note of them.

**How often**: for each piece of an answer, each step of any session, each letter. The host sends each piece as it comes
(`nova-host/src/lib.rs` `grow`), without gathering. While the page draws, pieces merge.

One turn of the worker, wasm slowed 6 times, ms (talk of 100 items, answer of 1 kB; the row of 100 sessions has a talk of 40):

| sessions | a piece | ceiling | a step elsewhere | ceiling | bytes of a step | ceiling |
|---|---|---|---|---|---|---|
| 100 | 26.5 (21..39) | 2.4 | 20.8 (20..36) | 1.7 | 32,878 | 373 |
| 500 | 72 (67..85) | 1.2 | 79 (78..83) | 1.2 | 162,737 | 373 |
| 2,000 | 201 (191..215) | 1.1 | 275 (245..359) | 2.8 | 627,951 | 373 |
| 20,000 (talk of 40) | 1,660 (1,629..1,681) | 1.1 | 2,203 (2,157..2,254) | 34 | 6,140,549 | 373 |

Native at 100 / 2,000 / 20,000 sessions: a piece 1.2 / 25.1 / 291 ms, a step 1.4 / 35.2 / 435, a letter 1.1 / 23.6 / 297. At 2,000,
22.6 ms of a piece's 25.1 are the sessions (the part timed alone) and 0.08 the rows.

By rows of the open talk, 100 sessions, a piece: 1,000 items 104 ms (98..106) slowed, ceiling 1.2. Native 7.6 ms at 1,000 and 129 at
10,000. A talk opens with 100 items, so only one that was scrolled far up is that long.

**What a person sees**, `all.cjs stream`: 20 pieces a second for 5 s, one step elsewhere each second, 100 readings:

| | piece to picture, ms | 19 of 20 within | pictures in 5 s | worker busy | page busy |
|---|---|---|---|---|---|
| 100 sessions, today | 44 (36..74) | 54 | 105 | 39 % | 63 % |
| ceiling | 34 (26..65) | 50 | 105 | 7 % | 75 % |
| 500 sessions, today | 127 (95..183) | 161 | 74 | 82 % | 62 % |
| ceiling | 33 (16..46) | 37 | 105 | 7 % | 71 % |
| 2,000 sessions, today | 346 (209..519) | 456 | 25 | 96 % | 38 % |
| ceiling | 46 (29..105) | 98 | 105 | 7 % | 92 % |
| 100 sessions, answer of 20 kB, today | 86 (58..147) | 129 | 97 | 70 % | 80 % |
| ceiling | 36 (28..129) | 77 | 105 | 6 % | 84 % |

So the work of the worker for a piece falls by 11 to 180 times from 100 to 2,000 sessions, but the wait that a person sees falls by 1.3 times at 100 sessions,
4 at 500 and 7.5 at 2,000. The rest is the page itself, about 25 ms a picture.

**The ceiling is a hack** (`tab::quick_*`): only the row that grew, or its last part, or the one line that changed, is made. It does
not look for anything else that could have changed, so a real fix will be somewhat slower.

**Fix**: use the `Show`s of the desk to say which parts of the picture are to be made again, and keep the others as they were. Send
`threads` as a splice, as `rows` is sent already.
**Risk**: medium. What the desk does not name would stand there old. A check in tests, that the kept picture equals `view` made anew
after each event, covers that. **Sure**: very, of the cause and the numbers. Less of how many sessions people have.

**#675** changes one line within `view` (`"made"`), `run`'s neighbours in `worker.rs` (errors, `begin`) and `client.mjs` around the
start. It does not touch `news`, `with_saved`, the loop, or the block in `live` that takes the splice. A fix meets it in `tab.rs`
`view` and in `live` (one line beside), so small conflicts at most.

## 2. All of a streaming answer is made and sent again
`tab.rs` `news` reads the whole Markdown of the row for each piece (`talk::read`), and all parts go to the page.

With 100 sessions, a talk of 100 (of 40 at 1 kB), wasm slowed 6 times: a piece at 1 / 10 / 50 kB costs 26.5 / 42 / 74 ms. When only its row is made
(fix 1 alone) 2.4 / 9.4 / 34. When only its last part is made 1.1 at each. Bytes at 50 kB: 124,072, and 736 after. Native at 200 kB:
8.5 ms and 496,309 bytes.

After fix 1 this is what is left, and it can fall 9 to 31 times more from 10 kB on. A person feels it only in very long answers.
**Fix**: keep the finished parts and read from the last safe end on. **Risk**: medium: a list, a table or a block of code that goes on,
and a link that is defined later, change what stood above. **Sure**: of the numbers yes. The hack cuts at the last empty line and is
not right for those.

## 3. The first list comes oldest first
`nova-store/src/lib.rs` `rows` gives `ORDER BY rev`, and `say_rows` in `nova-host/src/lib.rs` sends 200 a frame. The sessions that somebody
wants to see come last. **Arithmetic, not a run**: `node hunt/list.mjs`, made-up rows, at 50 kB/s: 500 sessions 3.7 s, 2,000 sessions 14.7 s,
with eight times of work each 8.6 and 34.3 s. The newest 20 alone: 0.1 to 0.3 s.

**How often**: once for each phone and computer. Later the phone asks only for what changed, also after the host began anew (read in
`from`, not run). So it is rare, and by the rule **no win of this hunt**. **Risk**: medium to high, because going on after a break in the
middle (`Half::of_rows`) counts on that order.

Packing would give 4.7 to 9 times. But `the_relay_sees_sizes_but_the_road_does_not_shrink_repetition` in
`tests/simulated/company.rs` forbids it, it seems on purpose: sizes would tell the relay something of the words. Not proposed.

## Measured, and no 10x
- **First visit** on fast 3G (`node hunt/load.cjs 4G`, one reading each, so no spread): form usable after 3.1 s, from the press to the
  first picture 15.7 s, nearly all of it the wasm (2.38 MB gzip). The service worker does load all files a second time: 5,052,179 bytes
  instead of 2,506,841. Its line was not slowed in this test, so what the second load costs in time is not known. Asking for the wasm
  while the person types the digits would hide much of the wait. Easy and low risk, but once for each phone. Slow 3G was not run: by
  arithmetic about 48 s for the wasm.
- **The line is lost**: 2,000 sessions: 34 to 38 ms to write the list, 5.3 ms (2.3..6.5) to seal it, 9.7 (7.6..11.3) to store it, all
  slowed 6 times (`node hunt/save.cjs`; the writing is one reading in each of two runs). Fine.
- **Back after sleep**: the four turns that follow cost 5.6 / 24 / 122 ms native at 100 / 500 / 2,000 sessions. About eight times that on
  an old phone (estimated), so 1 s at 2,000. It is cause 1 again. The way over a real relay was not run.
- **Rows out of sight left out** (`content-visibility`): a piece in a talk of 1,000 from 122 ms (110..141) to 63 (53..72), the first
  drawing from 763 to 198. Twice for a piece, nothing at 100 items, and more slow frames in scrolling (17 against 7 of 60). Dropped.
- **A letter**: 187 ms (183..190) of the worker at 2,000 sessions, but the letter stands in the box at once and does not wait for it.
  It costs battery only, and goes with cause 1.
- **The page for each piece**: 25 to 31 ms painted at 100 items. The largest piece of script is asking for `scrollHeight`, 12 ms (`node hunt/where.cjs 100 100 1000`,
  with the profiler on, 30 pieces). After fix 1
  this is the next thing (page busy 92 %), at best 2x.
- **Memory** of the wasm: 2.9 MB at 100 sessions, 18 at 2,000, 149 at 20,000. The page 2.7 MB, at 10,000 items 14.9 MB and 92,660 nodes.

## Not measured
A real phone, Safari, the real road with its encryption, slow 3G, a visit of the whole app from its saved state, and a talk of 10,000 in
slowed wasm (it ran out of time; natively it is in cause 1, and in the unslowed worker a piece took 321 ms).
