# Nova for iPhone

**This checkpoint has a tested Swift desk adapter and specifications for the first round trip. There is no
runnable app yet.** The next milestone is a message typed in the simulator and answered by a pretend agent
in the real Nova host over the encrypted road. Paths below start at the Rust workspace containing `phone/`.

## What ran

| Revision | Command | Result |
| --- | --- | --- |
| `23273b6d` | `OUT=$(mktemp -d) bash phone/ci.sh` | Exit 0 on an arm64 Mac. This script only inventories the machine. |
| `c1b2ee4a` | `bash phone/check-ios.sh` | Failed building `nova-road` for `aarch64-apple-ios-sim` before Swift type checking. |
| `a7191a53` | `bash phone/Tests/check.sh` | Failed before the adapter existed, with no module named Nova. |
| `d4b193c2` | `bash phone/Tests/check.sh` | Exit 0 on Linux, five XCTest cases passed. The checked inputs are unchanged in the merge. |

The Swift script builds a temporary Swift 6 package from `App/Desk` and the desk tests alone. It exercises row
splices, missing versus null fields, invalid ranges, typing ahead of acknowledgements, a deleted session and a
refused edit. It uses invented frames. It does not exercise the Rust producer, `AccessTests` or the UI. Neither
new Rust test has run. No simulator has launched the app. There are no screenshots, films or performance results.

The Mac had three CPU cores, 7 GiB of memory, Xcode 26.6 (17F113), Apple Swift 6.3.3 and iOS 26.2, 26.4 and
26.5 runtimes. Both iPhone 17e and iPhone 17 Pro Max were available on 26.5. Resolve device IDs at run time.
Cargo and rustup were on PATH. XcodeGen and ffmpeg were absent. Use a text project spec with a reproducible
generator or a package with an app and UI test target. `simctl io` can capture screenshots and recordings.
Put evidence in `$OUT`, with no identity records or invitation data.

## First two build obstacles

1. The workspace glob `crates/*` includes the new `nova-phone` package. Its manifest is in the merge, its
   lockfile entry is missing. Run `cargo tree -p nova-phone --depth 1`, inspect the lockfile diff and commit it.
   Keep the locked checks. The crate has only a module comment in `src/lib.rs`. Its test imports the future
   `nova_phone::Phone`.
2. The earlier Mac build reached `apple-native-keyring-store 1.0.3` and failed because the `protected` feature
   is required on iOS. The dependency chain runs from `nova-road` through `nova-keys` to `keyring`. The desktop
   path selects keyring on every platform except macOS. Keep `Identity`, `Device`, `Road` and the `KeyStore`
   trait on iOS. Gate the desktop-only `nova-keys` dependency, `SystemStore`, `control` module and their imports
   and exports out of the iOS build. Check test references to `control::Temporary`. Supply the record through
   Swift Keychain callbacks, with an in-memory store for tests. A failed read must never become an empty store.
   This proposed fix has not been built. Run the simulator build again to find any further issues.

`phone/check-ios.sh` was a probe. Its final line expects a missing `App/Invitation.swift` and passes the test
source to the same compiler invocation as the app. Move the tests to the XCTest target when the project exists.

## The boundary between Rust and Swift

Keep one `nova_desk::Desk` for all computers. It already knows about drafts, pending acts, acknowledgements,
permissions, projects, models, reconnects and row identity. Swift owns presentation, gestures, text being edited,
local authentication and Apple integrations. Build `nova-phone` as a static library, package simulator and device
slices in one XCFramework, and expose a small C module behind the typed Swift API. This keeps the same decisions
on each device without a web view or an intermediary service. The bridge and packaging are still to be written.

- Start with `crates/nova-phone/tests/walk.rs`. It describes a local relay, a real `nova_host::Within`, an
  in-memory key store, pairing, a new talk, a reply and reopening the same desk without a new code.
  Run `cargo test --locked -p nova-phone --test walk`. Use `crates/nova-road/src/worker.rs` as the reference for
  ordering, timers, focus and backpressure. Its JavaScript storage and browser endpoint stay on the web.
- Give each outgoing peer a stable road name using its endpoint ID. Keep a separate `nova_link::connect_to`
  connection per road. Pair through `Device::pair`, reuse the returned first stream, restore outgoing grants with
  `Device::road` and retry interrupted confirmations with `resume_pair`. Feed each `Down` to the right desk road.
  Drain `Desk::take()` in order. Persist each urgent `Out::Keep` durably before the following `Out::Say`. A failed
  write must stop that send. Call `leave()` on shutdown. Keep the profile protected on disk and out of backups.
- Share the Rust projections in `nova-road/src/tab.rs` and its sibling modules. Currently `tab` and its normal
  dependencies are gated to wasm. A native feature can expose the same actions and row builder. `tab::news`
  replaces Markdown text with HTML for the browser. Split out its sparse diff before that conversion and send
  native rows with `text` intact. Check `reading.rs`, `dispatch.rs` and `tab.rs` for the literal road `"web"`
  and first-computer assumptions. Resolve each route from the session. Add per-session computer and reach,
  the computer list, Nova's thread ID, plan usage and questions outside the open talk. Use `tab::Inbox` for Inbox
  state and actions. Preserve browser behaviour and its tests.
- `tab::with_saved` has a bounded reading copy for the last conversation, separate from the durable desk pieces.
  Keep the cached view visibly offline until the host answers. Test a queued message through loss, restart and
  reconnection, then count it at the host. The desk owns the outbox.

## Proposed transport and existing Swift types

The Rust test calls this interface. Implement it before wrapping it for Swift.

```rust
Phone::open(root: PathBuf, relay: Option<String>, keys: Arc<dyn nova_road::KeyStore>,
            show: impl Fn(&str) + Send + Sync + 'static) -> io::Result<Phone>
Phone::press(&self, serial: u64, message: String) -> bool
Phone::drawn(&self)
```

Open and join the runtime off the main thread. Copy callback bytes before returning to Rust. Keep the callback
context alive until shutdown joins. Decode the UTF-8 envelope as `DeskFrame` off the main thread, apply it in
order to `@MainActor PhoneDesk`, then call `drawn()` once. Keep at most one unacknowledged frame, coalescing
changes while it is in flight. A malformed frame needs an explicit recovery path and a full resync.

```json
{"ack":0,"paired":true,"pairing":false,"note":null,
 "view":{"reach":"Here","current":"a","draft":"","running":false,
         "threads":[{"id":"a","name":"Harbour lights","state":"idle","computer":"Studio"}],
         "computers":[{"n":0,"name":"Studio","words":"Connected","reach":"Here"}],
         "rows":{"from":0,"gone":0,"fresh":[{"id":"r","text":"Back at the gate","md":true}]}}}
```

IDs above are illustrative. Use the actual serialized IDs from the desk. Omission preserves the last value.
An explicit null clears `current`, `nova` or `model`. Replace exactly `gone` rows starting at zero-based `from`.
`App/Desk/Projection.swift` defines the subset decoded today. Compare it with real Rust output before adding UI.
`PhoneDesk(send:)` takes a closure returning the accepted serial or nil on refusal. Start with ack 0 and number
accepted presses from 1. Acknowledge even a declined action and explain it in `note`. This acknowledges a press
at the local desk. A host acknowledgement is separate.

`App/Desk/Command.swift` covers some of `tab.rs`'s tagged actions. Examples are
`{"action":"edit","thread":"a","was":"","text":"Hello"}` and
`{"action":"send","thread":"a","text":"Hello"}`. A choice carries the original thread, ask ID and index.
Check those at the desk when the press arrives, including notification actions. Extend the bindings for
`pair(link,digits)`, `active(reading)`, computer, project, agent, model and Inbox actions. The proposed photo
commands are `photo(thread,data)` with a bounded base64 JPEG and `detach(thread,n,name)`. For a preview send
`small(thread,files)` with row and file pairs. For the original send `look(thread,file,request)`. Match the
`small` and `copy` replies to the same session and request. These extensions have no implementation yet.

## Prove one round trip

1. Add `crates/nova-road/examples/phone.rs` with a test module for `examples/phone/tests.rs`. Register the
   example with `required-features = ["relay-test"]`, as for `day`. Reuse `examples/day.rs` for the private relay
   and test window, and `examples/travel/visit.rs` for host setup. Use fresh temporary data, pretend agents and
   memory keys only. Disable direct IP transports for the relay assertion. Run
   `cargo test --locked -p nova-road --features relay-test --example phone`.
2. Build that example with `cargo build --locked -p nova-road --features relay-test --example phone`. Start a
   fresh instance per walk. Its first stdout line should be the loopback control URL on an ephemeral port.
   `GET /invite` returns `relay`, `link` and `digits` in memory with `Cache-Control: no-store`. Never print the
   body or put it into launch arguments, files or screenshots. `GET /proof` returns only counts and path facts
   (`paired`, `sent`, `relay`, `up`, `down`). Implement `POST /pause`, `/resume` and `/quit`. Keep the fixture
   endpoint and any test authentication substitute out of production.
3. Create the Swift 6 target `Nova`, XCTest and XCUITest targets. Make `Tests/AccessTests.swift` pass using
   `Invitation`. The desktop shows a native `nova://join/#` link or a QR with an HTTPS page and the same fragment.
   The fragment has 64 hex characters, a period and 32 hex characters. Extract it locally. The six ASCII digits
   are entered separately and never saved. Use Face ID before opening the desk and cover it when backgrounded.
4. Connect a SwiftUI `HomeView(desk:addComputer:)` to `PhoneDesk`. Start with the list, talk and composer.
   `Walk/PhoneWalk.swift` expects the runner to receive `NOVA_FIXTURE` containing only the loopback control URL.
   The simulator harness needs to obtain the invitation privately, then exercise the real pairing path. The test
   taps `pair`, opens a button labelled with both `Harbour lights` and `Studio`, types `say Back at the gate`
   into `message`, taps `send` and requires a separate `reply.` element labelled `Back at the gate`. Check the
   host witness as well. Implement this in `phone/ci.sh` so a clean checkout can run it in one command.

## Beyond that walk

Show Needs you first. Add questions and permissions, streaming steps with reasons, pictures, diffs and tables,
steer, stop, photo, dictation, new sessions on a chosen computer and project with agent and model, a swipe to
Nova, Inbox read/reply/clear, plan limits, allowed lock-screen actions, a widget and a Live Activity. Use
`DESIGN.md`, `window/src/tokens.css` and `assets/fonts/Geist.ttf`. The two looks are Night and Ultra dark
(proposed preference `ultraDark`). Respect Dynamic Type, VoiceOver and reduced motion.

Record the full walk including a permission, steering, stopping, a new session, clearing the Inbox and a real
connection break and return. Inspect every screen at both sizes in both looks with an independent reader.
Measure cold launch to the first real picture under one second and count missed frames during a 10,000-word
stream. Include a deliberately slow control. No performance claims follow from the five adapter tests.
Finish `phone/README.md` with the remaining signing, entitlement, device and distribution checks.
