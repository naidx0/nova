# Wire between engine and window: where the hunt stands

> Measured since: `REPORT.md` has the numbers and takes the place of this page.

Not to be joined. Base is `next` at 76b8f43.

## Measured
Nothing. The build queue never reached this code, so there is not one number of mine. The measuring code has **never been
compiled**: expect small errors at first. Numbers below marked "sum" are arithmetic, not readings.

## The code
- `crates/nova-road/tests/simulated/wire.rs`, three ignored tests: `sizes` (bytes of one word, lists, a page of a talk, waiting
  letters, with and without deflate), `works` (60 s of words, a command that prints, 20 helpers, a 5 s cut in a long answer),
  `accounts` (first connect, open a long talk, idle, cut, one rename, reopen after 0 / 1 / 100 / 5,000 changes).
- `hunt/run.sh` runs all. `WIRE_SIZES`, `WIRE_LINES` (lan good far loss slow bad), `WIRE_WAYS` (base window deflate both bbr
  bbrdeflate), `WIRE_FIRST=1` stops after first connect and the talk.
- Hacks only for ceilings, off by default: `SQUEEZE` in nova-link frame.rs (deflates each frame over 1 KB alone), `SEND` and `BBR` in
  nova-road dial.rs. `SLOTS` in simulated/net.rs is 4096 and not 128, or the simulated line itself drops what a large window sends.
- `noq-proto` needs `default-features = false`, or cargo wants a crate that is not in the lock file.

## Causes, from reading only. Best guess first
1. **First list on a fast line is held to 64 KiB per round trip.** nova-road/src/dial.rs, `.send_window(64 << 10)`. Sum: about 1.1 MB/s at
   60 ms and 0.44 MB/s at 150 ms, whatever the line can do. 20,000 sessions at a guessed 800 bytes are 16 MB, so about 15 s at 60 ms.
   The comment there says why it is small: a megabyte in flight buries the next reply on a slow uplink. A fix must keep that, for
   example a window that follows the measured rate. No gain is expected under loss, where congestion control is the limit.
   It is rare: the desk saves its list (`list` in nova-desk/src/lib.rs) and a reopened window asks only for changes.
2. **No compression.** nova-link/src/frame.rs `Out::words` is plain JSON. Hits first connect and opening a talk on slow lines.
   Careful: `the_relay_sees_sizes_but_the_road_does_not_shrink_repetition` in simulated/company.rs forbids shared compression history on
   the road. So it is a decision about safety, not only speed. Deflating each frame alone would pass that test but can still leak
   through sizes when secret and foreign words share a frame.
3. **A running command sends its whole output again.** Up to 6,000 letters (`OUT`, nova-host/src/turn.rs:42) up to 4 times a second
   per session (`PRINTS`, nova-agents/src/talk.rs:36), as a whole item (`tell`, nova-host/src/lib.rs). Sum: about 24 KB/s, of which maybe
   a few hundred bytes are new. Only the phone says `Up::Prints(false)`, a desktop window on another computer gets it all. A few
   such commands could fill a 1 Mbit line and delay words. Fix: send only what was added, as `Grow` does.
4. **A page of a talk carries what commands said although it is folded.** `Up::Open` in nova-host/src/lib.rs sends 100 items with
   `Call::out`, oldest first, in parts of 128 KiB. Not checked whether the desk needs `out` before a press. Issue #669 is near this.
5. **Lists sent whole each time**: `Down::Waits` for every change and every reconnect (`say_waits`, nova-host/src/brain.rs), with no limit
   on how many (`waiting`, nova-brain/src/lib.rs:820). Also `Down::Jobs`. Matters only with hundreds of waiting letters.
6. **Many helpers**: rows go out whole up to 4 times a second (`tell_held`). `short_times` helps only a frame with one row.
7. **The list comes oldest change first** (`rows` in nova-store/src/lib.rs, `ORDER BY rev`), so on a slow first connect the newest sessions
   arrive last. Resuming after a break depends on that order (`Half::of_rows`).

## Looks fine from reading, or settled in docs/delay.md
- After a cut or a restart only changes are asked for, also in the middle of a list or a talk (`Since`, `Half`).
- docs/delay.md measured (not by me): 787 fragments and 213,227 bytes both ways in a minute at 60 ms, so about 270 bytes a fragment.
  Large beside a word, small beside a line. Same place: cut 550 ms, restart 677 ms, middle of five at 60 ms.
- One owner frame is encoded once for all owner windows (`send`, nova-host/src/lib.rs).

## Next steps
1. Make it compile, run `sizes`, then `works` on `good`, then `accounts` with 100 and 2,000.
2. Check the control: the printed bytes at 2,000 sessions must be near rows times row size from `sizes`.
3. 20,000 sessions, then the ceilings (last line of `run.sh`), five readings with other seeds (`Net::new(71, ..)`), middle and spread.
4. For the send window also measure a word or a press while the list still comes, on `slow`: that is what the small window protects.
5. For 3, compare bytes sent with bytes new, with 1 and 5 commands on `slow`, and what it does to the delay of words.
6. Try `accounts` on the local pipe: its cost on this computer was not looked at, only the frames are the same.

Overlaps: the only open pull request on 30 December was #675 (small mends). By its text it touches nothing here.
