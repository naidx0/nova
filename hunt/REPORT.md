# desk-chat: the open talk

One 10x a person can meet: a long table that streams. The rest is rare. Linux, release, shared machine, middle values.

Run through `bin/one`:
- A: in `.`: `cargo run --release -p nova-desk --example open_talk -- <mode>`
- B: `hunt/desk-chat/stream/target/release/stream` (copied from the window's `rows.rs`, on the real kit; without Nova's styles, sorting, painting)

## 1. A streaming table is built again for each fragment
- **Cause:** `window/src/talk/rows.rs:976` `write`: a table is one piece, so the kit parses, builds and lays out all of it again, up to 30 times a second.
- **Today** (B): 5 rows 0.5 ms; 50 rows 2.0; 200 rows 7.1 (21% of a core); 1,000 rows 37 (over a core). Paragraphs up to 40 KB: 0.05 or less. Lists of 200 points: mean 1.2 to 3.4.
- **Ceiling (estimated):** about 0.5 ms at any length: 14x at 200 rows, 4x at 50.
- **Felt:** probably uneven scrolling from about 200 rows. At 50, nothing.
- **Fix:** split the open table every 32 rows or so and rebuild only the last part, as `open_code` (:162) does for code. Join it when whole.
- **Could break:** column widths, header, sorting, selection. Risk medium. Cost sure, ceiling not built.

## 2. `words::drives` is quadratic with Windows file links
- **Cause:** `crates/nova-desk/src/words.rs:2134` reads everything before each `](C:\...` link again; run on the whole answer per fragment (`rows.rs:977`).
- **Today** (A `text`, a link per 186 letters): 10 KB 0.12 ms, 100 KB 8.0, 1 MB 740. Mac links: 0.006, 0.057, 0.6.
- **Ceiling (estimated from Mac links):** 20x, 140x, 1,200x.
- **Felt:** nothing at 10 KB; 24% of a core at 100 KB, which is rare.
- **Fix:** carry the code state along in one pass. Could break links inside code. Risk low. Sure.

## 3. A message said into running work rebuilds the whole talk, twice
- **Cause:** `crates/nova-desk/src/chat.rs:1533`: when `late` changes, `refresh` covers everything.
- **Today** (A `steer`; at the next step / when read, ms): 1,000 loaded 0.34/0.65; 10,000 7.7/15; 100,000 1,775/3,534. An ordinary step: 0.2 at most.
- **Ceiling (estimated):** over 100x at 10,000.
- **Felt:** a dropped picture at 10,000, which is rare: a talk opens with 100.
- **Fix:** refresh only from the places whose lateness changed. After #669, same file. Could break the order of late messages. Risk medium. Cost sure; quadratic part not located.

## 4. Rows far from the end
- **Cause:** `chat.rs:732` `place` searches from the end.
- **Today** (A `rows`, 30 rows at the top, µs, talk/Nova's): 1,000 22/67; 10,000 189/621; 100,000 7,320/25,057. At the end 8/12.
- **Ceiling (estimated):** 24x to 50x at 10,000.
- **Felt:** nothing up to 10,000. **Fix:** use the place the slot has. Could break rows without a place. Risk low. Sure for messages; Nova's folds have another cause.

## The claimed jump (`find.rs:156`): true, but 4.5x
It asks for 100 at a time, one after another. A `jump`, pretend engine, real waits, one run each.


- 5,000 items back today: 50 trips, 3.0 s at 60 ms, 15 s at 300 ms.
- 100 first, then 500: 11 trips (not 15), 0.7 s and 3.3 s.

Desk's own work: 18 ms at most. The engine cuts an answer at 512 KB, so big items need more trips. Worth doing for remote computers. Risk low.

## Already fine
- Fragment into an answer of 0 to 4 MB: 1.1 to 1.3 µs in the desk.
- Older page: 53 µs (100 loaded), 347 (10,000), 5,473 (100,000).
- Switching long talks: 9 to 91 µs. A step: 8 to 65.
- A letter typed: 5 µs; 360 in a 100 KB draft; 100 files add 5.

Not measured: `through.rs`, `hops.rs`, `same.rs`, real Mac or Windows pictures.
