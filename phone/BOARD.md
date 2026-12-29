# Nova on iPhone

APP: Linux x86_64, no local Xcode or simulator. Issue 650 accepts comments. Use the Mac workflow for simulator evidence.

| Part | Owner | Try | Evidence and next step |
|---|---|---|---|
| 01 Road | Integration | 3 | 24bc47b on Mac built both Rust slices and compiled Swift. Link failed on three res_9 symbols in netdev. Add libresolv. No pictures yet. Linux nova-link wasm build passed. |
| 02 Engine | Fixture | 3 | Both fixture tests pass on Linux and Mac, including the host witness for one reply on the private relay. Swift host walk pending. |
| 03 Bridge | Core | 2 | 2685328 passed both locked Rust walk tests on Linux in 17.04 s. Paired, sent, received and reopened. Rejected splice recovered without replay. |
| 04 App | Views | 2 | 3a27eae passed 12 Swift tests. Focus, replacement frames and typed question targeting each failed before the fix. Core typechecked on Linux. Await first Xcode build. |
| 05 Review | Independent critic | 1 | Static findings on stale rows, stuck frames, free answers and incomplete evidence addressed. No pictures yet. Next inspect four attachments and film. Two independent visual passes still required. |
