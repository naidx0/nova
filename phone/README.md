# Nova for iPhone

Swift 6 and SwiftUI on iOS 26. The app uses the same Rust desk as the desktop window. Swift sends typed actions and applies row changes. The Rust worker owns the encrypted roads and the desk. The iPhone keeps the device record in Keychain.

## Make a development build

Use the existing checkout on the phone branch. From its root on an Apple silicon Mac with Xcode 26, the iOS 26 simulator runtime, rustup and XcodeGen, run the following commands.

```sh
bash phone/check-ios.sh
(cd phone && xcodegen generate --spec project.yml)
open phone/Nova.xcodeproj
```

The script creates a static XCFramework for arm64 iPhones and simulators. The project, framework and Info.plist are generated. Regenerate after changes to the Rust library, headers or project spec. Use the Nova scheme. For local work with the pretend computer, use the walk below. Never connect personal accounts in a test.

## Native appearance

New installs open in Black. The appearance menu also offers Night. The two-computer picture walk shows both looks at the system default size. The iPhone 17e walk uses Black and the timed Pro Max walk uses Night. The app follows Dynamic Type through XXX Large at the root. Larger accessibility categories stop at that size. VoiceOver, button sizes, contrast, reduced motion and reduced transparency remain independent of this cap.

The desktop `window/src/tokens.css` supplies colors and corner radii. SwiftUI supplies the type scale, materials, motion and platform controls. After changing the palette, run `python3 phone/tokens.py --write`. After a change to the desktop icons, run `python3 phone/check-assets.py --sync`. CI checks that both exports still match the desktop. The new-chat, computer and status signs are template vectors, so iOS can draw them at the requested size and contrast.

## Run the checks

Run commands from the repository root. A Linux computer can run the first four checks with Swift 6, Rust from rust-toolchain.toml and a C toolchain.

```sh
bash phone/Tests/check.sh
cargo test --locked -p nova-phone
cargo test --locked -p nova-road --features relay-test --example phone
bash phone/host-walk.sh
```

The host walk links the production Swift adapter and C module directly to Rust. A throwaway computer runs a real Nova host and pretend agent beside a private relay. The walk opens a session, types in two edits, sends and waits for a completed reply. A separate check asks the host to count turns and relay traffic. This exercises no UIKit, camera, biometrics or device Keychain.

On the Mac, run the simulator walk in an empty output directory.

```sh
export OUT="$(mktemp -d)"
bash phone/ci.sh
```

For a quick look use `NOVA_GROUP=pictures`. It pairs two isolated computers by link, checks a dozen sessions in three projects, searches for a chat and captures a streaming reply, a permission, a mixed Inbox, Usage, Settings, a new chat and both ends of a long answer. The names in the simulator model picker are fixture data. No model provider is contacted. The full walk also checks the QR reader independently. Set `NOVA_FILM=1` only when a recording is requested. The default local invocation runs all groups. On GitHub, look for the Black captures under `<commit>/pictures`, Night under `<commit>/pictures-night` and the remaining runs under `<commit>/small` and `<commit>/large`. For the same four views in both themes compare 15 Sessions, 05 Stream, 13 Inbox and 23 NewChat. The latter includes the timing reports. Check all three outcomes in `phone-out/latest.json`.

The simulator walk builds the Rust library with Cargo's release profile and Swift with Xcode's Release configuration. Only the temporary simulator test build adds `NOVA_WALK`. The pictures job runs the unit tests with testability on. The `NovaWalk` scheme runs the other jobs with testability off. Compare the executable size and dependency list in `linkage.txt`. It still requires both loopback URLs to bypass device authentication. Ordinary builds and physical devices have no such path. The Pair tap fetches the invitation in memory. Vision decodes a generated QR image without displaying or storing it. The six digits stay separate. On a phone, enter them from the computer after scanning. The test still has to pair over the encrypted road. Keep invitations, profiles and raw result bundles out of published artifacts. Verify the commit in phone-out/latest.json before reading the matching log, pictures and any requested recordings. The walk checks streaming, approval, steering, stopping, offline delivery, starting work, Home answers, Inbox clearing and a diff. Both simulator sizes run at their default text size.

### Reading the timing results

The regular run records frame-probe.json for 10,000 words. Compare launchToFrameMS (includes test launch overhead) with firstFrameMS (app init to first display callback after unlock). The regular walk uses a fresh simulator Keychain service and a protected folder to restart from the same desk. The unpaired reference is empty-0.json. The launch tables split time before Swift entry, from entry to the app probe, then from the probe through the first picture. Compare empty-1.json through empty-3.json with paired-1.json through paired-3.json. Each paired sample must record the Release configuration, PreviewLoaded and SavedRowAppeared before display. Read the in-process difference alongside the difference from the XCTest launch request. The latter also includes simulator process launch. A saved list should appear less than 500 ms after the empty control. The original end-to-end one-second limit also applies.

Compare stream.missedPerSecond against idle.missedPerSecond over the first 16 seconds. The stream also includes any additional time to completion. Longest-gap work records only instrumented spans, so unattributed time can include scheduling, layout and drawing. The separate control.missed detects a deliberate 200 ms pause. The keyboard, entering a chat, returning to the list and finishing the reply have separate one-second samples. Check for gaps over 33 ms in each and for any missed callback in the stream. Display callbacks cannot prove GPU presentation.

After the QR check, the scan walk receives 2,000 distinct messages on the open desk, scrolls back, and returns to the latest message. Compare pictures 28 and 29 in `small/scan`. The file `scroll.json` reports the 95th percentile of main-thread CPU time per display interval while scrolling (target under 8 ms). It also reports the time between callbacks, which includes waiting for refresh and host delays. An interval over 33 ms fails the run even if CPU time is low. The relay interruption halfway through a 10,000-word answer is a separate test in the Rust phone example. See GOAL.md for the full acceptance criteria.

## Before TestFlight

- Register explicit bundle identifiers with the developer team. Set up signing and provisioning for the app and any extensions. Verify Release excludes the simulator fixture.
- Test Face ID, fallback authentication, background privacy, camera pairing, Keychain persistence and local network permission on physical iPhones. Test the smallest and largest supported screens with VoiceOver, accessibility text sizes and Reduce Motion.
- For notifications from outside the app, establish a privacy-preserving APNs delivery path, request permission in context, enable the push entitlement and verify device registration and revocation. Keep private content off the lock screen. Do not embed provider credentials. A developer account alone does not provide push delivery.
- Provision group.app.nova.phone for the app and widget extension. Counts are refreshed in the foreground. The activity marks data stale after three minutes. Share only the minimum display state. Session details and approvals are opt-in in Settings. An authenticated press must match a current one-use offer in the app process. Confirmations require an engine receipt. A cold process cannot approve. Exercise both actions, expired requests, device lock, background suspension and unconfirmed delivery on a device.
- Review dependencies, required-reason API declarations, privacy disclosures, icons and encryption export compliance. Archive a signed Release build, validate it, and arrange a separate authorized TestFlight upload. This workflow makes no release.
