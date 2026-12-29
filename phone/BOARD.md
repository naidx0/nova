# Nova on iPhone

APP: Linux x86_64, no local Xcode or simulator. Issue 650 accepts comments. Use the Mac workflow for simulator evidence.

| Part | Owner | Try | Evidence and next step |
|---|---|---|---|
| 01 Road | Integration | 4 | ee21cb526 linked with libresolv. Mac job 52482136693 passed 12 tests and the simulator walk, 1 pairing, 1 turn. [Film](https://raw.githubusercontent.com/naidx0/nova/phone-out/ee21cb526/walk.mp4#t=88). Fixture invitation. Camera, Face ID and device Keychain unverified. |
| 02 Engine | Fixture | 6 | d480928 passed all four fixture tests, 18 road tests and the wasm build. Swift host walk passed twice through 10,000 words. One transient control error during concurrent builds. |
| 03 Bridge | Core | 4 | 273a008 passed 18 Rust unit checks and 3 encrypted walks including fetching a matching picture and thumbnail. Host walk started new work, answered from Home, cleared Inbox and opened a diff among six sessions. |
| 04 App | Views | 5 | 842e5a6ae compiled in Xcode 26.6. Mac 52489633414 could not install NovaWidget because CFBundleVersion was absent. Set both versions and verify processed plists. 25 host Swift tests pass including haptics and returning from the widget after unlock. |
| 05 Review | Independent critic | 4 | No 842e5a6ae screenshots produced. Read-only review flagged offscreen controls and unenforced frame budgets. 82d8eb2 adds bounded scrolling and checks after the matrix. Next review all pictures including Computers and manual pairing. |
| 06 Measurement | Integration | 1 | d480928 adds a 10,000 word stream with a slow control. Inspect frame-probe.json on phone-out for launch, cadence and gaps. No speed claim yet. |
