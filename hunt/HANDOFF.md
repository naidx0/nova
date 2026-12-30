# Hunt: rendering in `window/`. Handover

**Out of date: since then all of it was built, run and measured. Read `REPORT.md`.** What follows is how it stood before.

**There is no measured number of any cost yet.** The window's tests have never finished compiling on Linux, and nothing in
`window/src/hunt.rs` has been compiled or run. All causes below are only read in the code. Do not report one before it is measured.

## Known by running it
- Check 1 (`cargo check --release --locked --tests` in `window/`): the kit and nearly all crates compile on Linux. It took 2 min 52
  on 4 cores, cold. Only `nova-windows` failed (no `sys` on Linux), so it got a stand-in.
- Check 2: `nova-windows` passed with its stand-in. `nova-pages` failed for one missing `use HashMap` in `linux.rs`, now added.
  `nova-window` itself was not reached. No check has run since, so expect more errors there.

## Setting up
- The toolchain that `window/` pins (nightly-2026-12-13). For `Screen::hunt_scene` a Vulkan driver in software:
  `apt-get update && apt-get install -y mesa-vulkan-drivers`.
- To read the kit: check out `github.com/stencil-hq/tern` at b95936d4132c6ff8bd33cd3e0d81c36a9e714685, outside of the tree.
- `hunt/check.sh` compiles, `hunt/run.sh <test>...` builds and runs. `hunt/stub.py` wrote the first stand-ins; its result was
  edited by hand since, so do not run it again over that.

## What is in the tree, for measuring only
- Stand-ins for Linux: `crates/nova-windows/src/linux.rs`, `crates/nova-pages/src/linux.rs` (no page ever opens),
  `window/src/pages/seat_linux.rs`; small `cfg` changes in both `lib.rs`, `control/settings.rs`, `pages/mod.rs`, `start.rs`.
- `window/src/start.rs`: times each `area.draw` (by its number), `nova.turn()` (10) and all `fit` (11) into `hunt::adds`. That
  array has 12 places: check that there are no more than 10 areas and that the names in `NAMES` are in their order.
- `window/src/tests.rs`: `hunt_frame`, `hunt_scene`, `press_quick`.
- `window/src/hunt.rs`: counts allocations of the thread; per picture time, style, layout, restyled, laid out. Ignored tests:
  - `hunt_talk`: rows 100, 2000, 10000 (`HUNT_SIZES`).
  - `hunt_answer`: a growing answer of 2, 20, 100 KB, by kind (`HUNT_KIND`): paragraphs, one paragraph, lines, one list, one table,
    one code, steps with code. Also a key in the box, its end, a return to its tab.
  - `hunt_list`: 100, 2000, 20000 sessions (`HUNT_SETTLED`), a new tab, and Find with letters and arrows.
  - `hunt_file`: .md, .rs, .csv, .json of 10, 100, 1000 KB: until it stands, a picture for nothing, the wheel, a key.
- Its `step` counts the scene in the time. In software that may include work of the driver: read it apart.

## Suspected, only read, strongest first
1. **A growing answer that is one open block** (long list, table, paragraph, code). `talk/rows.rs:194` `show`: plain words within
   `FADES` of the last reading are only added to the line. Else `view.append`, which in the kit (`lib/markdown-view/src/lib.rs`,
   from about 1960 to 2070) parses the open tail twice (before and after) and builds its last block anew. Then `sets(.., 0, ..)`
   (`talk/rows.rs:366`) asks all parts, not only the new ones, and with a table `words::columns(text)` reads the whole text.
   Would grow with the length of the block at each reading, so with its square over the answer. Code is cut into parts of 64
   lines (`PART`, `talk/rows.rs:159`), so a long code block may be fine.
2. **The list at the left with very many sessions**: `left/mod.rs`. It is virtual over 40 lines, but `draw` makes the key of every
   line anew on List, Tabs, Computers, Control or a shown Thing, and `fit` calls `desk.put_by()` (`nova-desk/src/list.rs:480`),
   which collects and sorts all that is settled, but only while the list waits for lines (`left/mod.rs:267`): so while one scrolls
   through what is settled, not at every picture.
3. **A talk of many rows**: `talk/mod.rs` about 762 to 793. A growing last word restamps one row. Any other news goes over the ids of
   all rows, and binds those near again.
4. **Find**: `find/mod.rs`. `hits()` works all out anew in `draw`, for each arrow (`now` in `step`) and on scrolling near the end.
   With nothing typed it sorts all sessions by when they were touched.
5. **A long Markdown file**: `files/words.rs`. `more` runs once a picture until all is set and calls `rows::sets` for its new
   parts; `fit` goes over the headings by halves. It is not virtual: every part stays in the document.

## Read and looks right, not measured
- Hidden and covered windows draw nothing and look four times a second (`start.rs`, `pace.rs`).
- Talk and the list at the left are virtual. Old tests already hold that a long talk opens with no more laid out than a short one,
  and that a still picture lays out nothing.

## Next, in order
1. `hunt/check.sh` until it is clean. Then one old test as proof that the harness runs on Linux.
2. `hunt/run.sh hunt::hunt_answer hunt::hunt_list hunt::hunt_talk hunt::hunt_file`, about a minute each (cut sizes if more).
3. Old measuring tests, all ignored: `canvas::measures::how_long_a_picture_takes` (up to 5000 things),
   `canvas::measures::how_long_the_window_stands_still`, `changes::tests::a_long_change_is_scrolled_in_time`,
   `changes::tests::many_files_open_in_time`, `terminal::tests::how_long_a_picture_takes`, `files::tests::what_200_turns_with_things_cost`,
   `tests::what_thirty_at_work_cost`, `helpers::tests::what_the_list_costs_while_five_write`.
4. Not looked at: decoding of pictures, reading of CSS at run time, blocking calls on the window's thread, resizing, select all.
5. For each hot place a quick hack to see the ceiling, the same readings again, then the report. If nothing is 10 times, say so.
