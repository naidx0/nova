# Nova on iPhone

APP: Linux x86_64, no local Xcode or simulator. Issue 650 accepts comments. Use the Mac workflow for simulator evidence.

| Part | Owner | Try | Evidence and next step |
|---|---|---|---|
| 01 Road | Integration | 4 | ee21cb526 linked with libresolv. Mac job 52482136693 passed 12 tests and the simulator walk, 1 pairing, 1 turn. [Film](https://raw.githubusercontent.com/naidx0/nova/phone-out/ee21cb526/walk.mp4#t=88). Fixture invitation. Camera, Face ID and device Keychain unverified. |
| 02 Engine | Fixture | 5 | e774f51c2 failed before pairing. A dropped request ended the fixture after the unit tests. Reproduced on Linux, isolated the test launcher and socket writes in d480928. Check the next Mac run. |
| 03 Bridge | Core | 4 | 273a008 passed 18 Rust unit checks and 3 encrypted walks including fetching a matching picture and thumbnail. Host walk started new work, answered from Home, cleared Inbox and opened a diff among six sessions. |
| 04 App | Views | 4 | 0b24a2b adds native new work, Inbox, Home answers, file import, counts widget and Live Activity. Keyboard dictation. Verify permissions, text sizes, file selection and App Group on iPhone. |
| 05 Review | Independent critic | 3 | [Before](https://raw.githubusercontent.com/naidx0/nova/phone-out/ee21cb526/02-Sessions.png). Looked at all four e774f51c2 frames and film. Every frame in the app was the unlock error. Repeat with d480928, then two fresh critics. Camera and Face ID need hardware. |
| 06 Measurement | Integration | 1 | d480928 adds a 10,000 word stream with a slow control. Inspect frame-probe.json on phone-out for launch, cadence and gaps. No speed claim yet. |
