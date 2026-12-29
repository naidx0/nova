# Nova on the iPhone

**A person walks away from their desk, and their agents stay in their hand.** They see who works and who waits, answer with a thumb, start new work on any of their computers, and it feels like an app Apple would be proud of.

Native SwiftUI, Swift 6, iOS 26. No React Native, no web view for our own screens, no server of ours in between.

## How it is made

The desktop app keeps everything a window knows and decides in `crates/nova-desk`: no drawing, no files, no sockets, no clock. `crates/nova-link` and `crates/nova-road` (iroh, encrypted, straight between devices) bring it to the person's computers. A phone page in the browser (`crates/nova-road/web`) already uses parts of it.

So the app is a thin SwiftUI skin over the same Rust core: one xcframework, typed Swift, state pushed in small changes. **Every decision stays in Rust, once.** A rule written a second time in Swift is a bug.

## What a person can do

1. Pair once by the code that "Add a device" shows on the computer, by camera or by link. Face ID before it opens.
2. "Needs you" first: every question and every permission, answered with one press.
3. All sessions on all computers, always with the name of the computer. Read along live: words stream, steps with their reason, pictures the agent looked at, diffs, tables.
4. Write, steer, stop, attach a photo, dictate. Start a session: which computer, project, agent, model.
5. Nova, their own agent, one swipe away. The Inbox: read, answer, clear.
6. A Live Activity and a widget for what works and who waits. The limits of the plans at a glance.
7. Without a connection it shows what it last knew, says so, and sends what was written once it is back. Exactly once.

## How it looks

Nova's own look (`DESIGN.md`, `window/src` for the colours, signs and the face; Night and Ultra dark) in the grammar of iOS: its navigation, glass, haptics, Dynamic Type, VoiceOver. Few words, plain English, no middle dots, no long dashes. Movement follows the finger at 120 Hz and can be interrupted at any point.

## Reached when

From a fresh checkout one run of `phone/ci.sh` builds the app, starts a real Nova engine with pretend agents beside the simulator, pairs with it, and shows as tests, pictures and films: read along, answer a permission, send, steer, stop, start a session, clear the Inbox, lose the connection and come back.

- First real picture under 1 s after a cold start.
- No missed frame while an answer of 10,000 words streams.
- Every screen on a small and a large iPhone, in both looks, at the largest text size, looked at by a fresh critic who found nothing more to mend.
- `phone/README.md` says what is left for the day a developer account is there: signing, notifications from outside, TestFlight.
