# Nova on iPhone

APP: Linux x86_64, no local Xcode or simulator. Issue 650 accepts comments. Use the Mac workflow for simulator evidence.

| Part | Owner | Try | Evidence and next step |
|---|---|---|---|
| 01 Road | Integration | 4 | ee21cb526 linked with libresolv. Mac job 52482136693 passed 12 tests and the simulator walk, 1 pairing, 1 turn. [Film](https://raw.githubusercontent.com/naidx0/nova/phone-out/ee21cb526/walk.mp4#t=88). Fixture invitation. Camera, Face ID and device Keychain unverified. |
| 02 Engine | Fixture | 6 | d480928 passed all four fixture tests, 18 road tests and the wasm build. Swift host walk passed twice through 10,000 words. One transient control error during concurrent builds. |
| 03 Bridge | Core | 4 | 273a008 passed 18 Rust unit checks and 3 encrypted walks including fetching a matching picture and thumbnail. Host walk started new work, answered from Home, cleared Inbox and opened a diff among six sessions. |
| 04 App | Views | 7 | edf50c4c7 passed the iPhone 17 Pro Max walk. [Visible reply](https://raw.githubusercontent.com/naidx0/nova/phone-out/edf50c4c7/10-Reconnected.png). Slow export was 69.31 s instead of 72 s and used shell time too early. Anchor to video metadata, render a fixed cadence, test other sizes independently and retain all failures. |
| 05 Review | Independent critics | 7 | Reviewed all 19 edf50c4c7 pictures, regular and slowed films. Composer clears the answer. cd88b83 and 9490c09 simplify rows, questions and Inbox. 29 host Swift tests pass. Need new film, sizes, both looks and fresh reviews. |
| 06 Measurement | Integration | 3 | [edf50c4c7](https://raw.githubusercontent.com/naidx0/nova/phone-out/edf50c4c7/frame-probe.json) recorded 200 live frames of data, 29 missed callbacks vs 12 control, 0 finished message redraws and 19 repeated paragraph bodies. 4119.7 ms from init vs empty 2133.8 ms. 6687.9 ms from test launch. Reuse closed views without lazy eviction. Timing remains red. |
| 07 Startup and streaming | Core and screens | 1 | c3ab9f7 saved list red then green, before the live endpoint. 27 Swift tests and full Swift host walk pass, plus Rust phone and road, wasm link. 36636b4 joins the composer. a25d7f8 adds signposts, empty launch control, counters for completed row and block evaluations, slow film. Verify on Mac after bcf2ad636. Same acceptance thresholds. |
