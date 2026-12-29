# Nova on iPhone

APP: Linux x86_64, no local Xcode or simulator. Issue 650 accepts comments. Use the Mac workflow for simulator evidence.

| Part | Owner | Try | Evidence and next step |
|---|---|---|---|
| 01 Road | Integration | 4 | ee21cb526 linked with libresolv. Mac job 52482136693 passed 12 tests and the simulator walk, 1 pairing, 1 turn. [Film](https://raw.githubusercontent.com/naidx0/nova/phone-out/ee21cb526/walk.mp4#t=88). Fixture invitation. Camera, Face ID and device Keychain unverified. |
| 02 Engine | Fixture | 6 | d480928 passed all four fixture tests, 18 road tests and the wasm build. Swift host walk passed twice through 10,000 words. One transient control error during concurrent builds. |
| 03 Bridge | Core | 4 | 273a008 passed 18 Rust unit checks and 3 encrypted walks including fetching a matching picture and thumbnail. Host walk started new work, answered from Home, cleared Inbox and opened a diff among six sessions. |
| 04 App | Views | 6 | da4eb6cd0 passed the entire iPhone 17 Pro Max functional walk. [Film](https://raw.githubusercontent.com/naidx0/nova/phone-out/da4eb6cd0/walk.mp4#t=42) and [Home](https://raw.githubusercontent.com/naidx0/nova/phone-out/da4eb6cd0/15-Sessions.png). iPhone 17e Night timed out querying Stop after the tap. Both looks at maximum text still open. Shut down the unused simulator between sizes. |
| 05 Review | Independent critics | 5 | Inspected 29 pictures and both films. Both critics saw transcript overlap, tall composer and floating toolbar hiding rows. [Before](https://raw.githubusercontent.com/naidx0/nova/phone-out/da4eb6cd0/small-night/07-Steer.png). 9bf1200 separates composer from transcript, groups controls below the field at large type and checks reply bounds. Verify again. |
| 06 Measurement | Integration | 2 | da4eb6cd0 recorded 21,364 ms from test launch, 9,073 ms from app init, 805 missed display callbacks in 14.62 s at 60 Hz. Slow control detected 25. Try lazy paragraphs, reuse stable text and optimize Swift. Keep the original budgets. Device measurement outstanding. |
| 07 Startup and streaming | Core and screens | 1 | c3ab9f7 saved list red then green, before the live endpoint. 27 Swift tests and full Swift host walk pass, plus Rust phone and road, wasm link. 36636b4 joins the composer. a25d7f8 adds signposts, empty launch control, counters for completed row and block evaluations, slow film. Verify on Mac after bcf2ad636. Same acceptance thresholds. |
