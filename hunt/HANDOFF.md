# Hunt: the phone page

Base: `next` at 76b8f4328. Measuring code only, never to be joined. **The numbers are in `REPORT.md`. This is how it stood before them.**

## What is here
- `crates/nova-road/src/cost.rs`: a made-up account (nine of ten sessions settled, three at work) in the phone's own desk, and one
  pass of the loop in `worker.rs`. `Bench` at the end of `src/worker.rs` gives it to JavaScript. Compiled for wasm, never run to an end.
- `crates/nova-road/examples/cost.rs`: the same natively, by sessions, length of talk and of answer, with bytes sent. Never compiled:
  it was still in the queue. `cargo run --locked --release -p nova-road --example cost`
- `hunt/bench.worker.mjs` takes the place of `worker.mjs`: real wasm and desk, no network. `server.mjs` serves the built page with it
  and with a pretend passkey. `bench.cjs` and `all.cjs` drive the real `client.mjs` in Chromium. `load.cjs`: first visit on a slow line.

## To run
```
rustup target add wasm32-unknown-unknown     # clang and the wasm-bindgen CLI 0.2.130 (release file on GitHub) are needed too
python3 crates/nova-road/phone.py            # 2 min 18 s of cargo here; output: <target>/road-web
export ROOT=<target>/road-web NODE_PATH=$(npm root -g)
node hunt/all.cjs sessions; node hunt/all.cjs talk; node hunt/all.cjs answer; node hunt/load.cjs
```
`all.cjs sessions` was tried once and gave no numbers: it hung waiting for the worker's `ready` until the time limit ended it.
Likely cause, not confirmed: the worker awaited a fetch before it set `onmessage`, so the first message was lost. That is changed in
this commit and only checked for syntax. Next suspect: `Cost::new` panics in wasm (nothing prints a panic there); the native example
would say so. Also check that the view says `"reach":"Here"`, else the page shows another state than meant.
Chromium refuses CPU throttling for workers ("only supported for pages"): worker times are at full speed, only the page is slowed.

## Measured
Size of the built page (`phone.py`, then `gzip -9` and node's brotli of each file). The wasm has the small bench code in it.

| | plain | gzip | brotli |
|---|---|---|---|
| `nova_road_bg.wasm` | 6,485,777 | 2,339,362 | 1,763,679 |
| of that, data section | 709,432 | about 307,000 | |
| all files | 6,814,185 | 2,506,896 | |

The wasm is 93 % of what goes over the air. `nova-desk/src/words.bin` is 830,490 bytes in the source, more than the whole data
section, so it is probably not in the wasm: check. How the real site compresses is unknown.
By arithmetic alone, at 50 kB/s the gzip wasm takes about 47 s.

## Causes seen by reading, cost NOT measured, strongest first
1. **Each change makes the whole picture again, and one changed session sends all sessions.** `worker.rs:196` calls `with_saved` after
   every event that is drawn. `tab.rs:870` `view` makes a JSON value of every session, settled ones too (`tab.rs:892`), and of every
   row of the open talk (`:896`). `news` (`tab.rs:973`) compares top keys and splices only `rows`; `threads` goes whole when one
   session differs. It is then written, parsed (`worker.mjs:34`) and cloned to the page, and on the list page `draw.mjs:159` writes
   it as JSON once more. This runs for each streamed piece, each step of any session and each letter typed. The page takes a new
   picture only when it has drawn the last, so pieces merge and a slow phone draws less often instead of queueing.
   Possible fix: splice `threads` as `rows` is; keep the made value of what did not change; send settled ones only when opened.
2. **A streaming answer is made anew with each piece.** `tab.rs:985` reads all of the Markdown (`talk.rs:154`) and sends the HTML of all
   parts. `kit.mjs:192` writes the row as JSON for its stamp. The page itself replaces only the part that changed
   (`answer` in `talk.mjs`), so the DOM is not the problem. Grows with the length of the answer.
3. **When the line is lost the whole list is written.** `nova-desk/src/lib.rs` `bye` calls `keep_host`, which writes all rows of the
   computer as one JSON piece if anything changed; `dispatch.rs:16` awaits its encryption and a strict IndexedDB write. A phone
   that sleeps loses the line often. `all_there` does the same after a list that was read anew.
4. **First visit.** The wasm is asked for only after the passkey (`worker.mjs:80`), modules load in waves, and `sw.js:18` loads every
   file again with `cache:"reload"`, so the wasm may be loaded twice. Later visits come from the cache.
5. Every letter typed is an `edit` and a full picture (see 1). Saved pieces are decrypted one after the other (`storage.mjs:55`).
6. `talk.mjs:593` asks the places of rows while one reads further up, and all rows stay in the page. An open talk asks for 100 items,
   so only one that was scrolled far up is long.

## Fine by reading, not measured
The talk keeps rows by key and does not replace the list; the list page draws five settled sessions at first; clocks run only for
what is in sight.

## Nothing is ruled out by a number yet. Next, in order
1. Native example: time and bytes at 100 / 2,000 / 20,000 sessions, talks of 40 / 400 / 4,000, answers of 1 to 200 kB, and `bye`.
2. The same in Chromium with `all.cjs`, for the parse, the clone, the page and scrolling.
3. A hack of `news` that splices `threads`, and one that caches the made sessions: the ceiling of 1.
4. `load.cjs`, then count whether the wasm is loaded twice; try `modulepreload` and an early fetch of the wasm.
5. What the 5.7 MB of wasm code is made of (`twiggy` or a build with names), and what leaving parts out gives.
6. Memory with 20,000 sessions, and a real sleep and return over a relay (`examples/day.rs`).
