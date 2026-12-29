# Nova on iPhone

APP: Linux x86_64, no local Xcode or simulator. Issue 650 accepts comments. Use the Mac workflow for simulator evidence.

| Part | Owner | Try | Evidence and next step |
|---|---|---|---|
| 01 Road | Integration | 4 | ee21cb526 linked with libresolv. Mac job 52482136693 passed 12 tests and the simulator walk, 1 pairing, 1 turn. [Film](https://raw.githubusercontent.com/naidx0/nova/phone-out/ee21cb526/walk.mp4#t=88). Fixture invitation. Camera, Face ID and device Keychain unverified. |
| 02 Engine | Fixture | 6 | d480928 passed all four fixture tests, 18 road tests and the wasm build. Swift host walk passed twice through 10,000 words. One transient control error during concurrent builds. |
| 03 Bridge | Core | 4 | 273a008 passed 18 Rust unit checks and 3 encrypted walks including fetching a matching picture and thumbnail. Host walk started new work, answered from Home, cleared Inbox and opened a diff among six sessions. |
| 04 App | Views | 9 | [f84203055 Home](https://raw.githubusercontent.com/naidx0/nova/phone-out/f84203055/15-Sessions.png) and [film](https://raw.githubusercontent.com/naidx0/nova/phone-out/f84203055/slow.mp4). Regular Pro Max passed through the last of 10,000 words. New build condenses the idle composer, keeps Copy under newest reply, places work first and reserves toolbar space. |
| 05 Review | Independent critics | 9 | Reviewed pictures from all five scenarios and film samples. Two large walks hit Allow under glass, small Night missed Dock colours, small Ultra came back halfway down the list. 68b3504 checks tap centers between bars, scrolls both ways. Recheck those four and inspect the new films, split when over limit. |
| 06 Measurement | Integration | 5 | f84203055 launch 9128 ms, init to display 6417 ms vs empty 1260. Gate 1373, invitation 4267, core 130, content 382, display 265. 188 callbacks missed vs 13 control at 60 Hz. Zero repeated finished rows or closed paragraphs out of 199. Still red. Measure again after fetching the test invitation at scan time. Keep 1 s, 300 ms over empty, ratio and frame checks. |
| 07 Startup and streaming | Core and screens | 2 | 65cb720 preserves saved order on reconnect. Host walk and four encrypted walks passed. Road suite passed across runs with four isolated retries. Check real paired cold launch separately from the first-pair fixture. |
| 08 Live Activity | Integration | 1 | 8e42d31 short commands only with explicit opt-in and authentication. One-use offer, engine receipt or unconfirmed delivery. Critic flagged missing computer and empty step, added a regression test. Physical lock screen, Island, app group, suspension and stale actions remain unverified. |
