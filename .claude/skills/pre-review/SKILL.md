---
name: pre-review
description: "Review your own diff before you push it, for the bugs Nova's independent reviewers kept finding: a sibling entry point the fix missed, a fail-open on an unknown or error result, events that replaced polling and miss signals or trigger themselves, a cache or limit smaller than what it serves, indices not shifted when a list is spliced, tests that never drive the real path, lint traps only CI's clippy catches, and the CI failures a push keeps meeting (capture scene lists, Windows paths, secret scanners, streamed-text matchers, merge conflicts after a merge, images in the branch, flaky tests). Use it before every push and every pull request, after the tests are green and before asking for review."
---

# Pre-review

A reviewer reading your diff cold found each of these in one day's pull requests. Each section is a question to ask
of your own diff and a way to answer it with a command, not a feeling. Run it on `git diff origin/main...HEAD` before
every push and every pull request. Write down what you checked; the pull request's Verification section is where it
goes.

This is the read of the diff. `.claude/skills/verify-nova/SKILL.md` is the proof in the real app: run it too for any
change a person can see or a flow they drive. Section 6 says when the read is not enough and the app run is.

## 1. Every entry point, not just the one you fixed

Ask: which other paths reach the state I changed, and does each go through the fix?

- List every writer and caller. Grep the setter, the event and command names, and the table:
  `git grep -n 'end_turn\|run_group_turn'`, `git grep -n 'INSERT INTO <table>\|UPDATE <table>'`.
- List every process that writes the same rows: the app, `seqd`, the CLI, the MCP harness (`crates/seq-mcp`). A wake
  or cache keyed on a local write misses the other three.
- A guard in a router covers only what passes through it. Find what dispatches before it (merged tools, a second
  driver such as ACP mapping its own titles) and test one of those too.
- A filter in code after a query is not the query. If SQL matches only the first word, the rest never arrive.

Seen: #290 (tests called `end_turn`; the app ended turns through `run_group_turn` and the settlement handler, which
reset the list), #301 (merged thread tools dispatched before the seq router's guard; ACP mapped titles apart), #306
(loops woke on local writes; seqd, the CLI and the harness write the same rows), #304 (search matched the first word).

## 2. Unknown or error means no

Ask: what does my code do when the answer is missing, malformed or an error?

- Find every `unwrap_or`, `unwrap_or_default`, `.ok()`, `Err(_) =>` and `_ =>` in the diff. For each, say out loud
  what the default grants. A permission, a capability or "the queue is empty" must not be the default.
- A failed query is not an empty result. A failed watcher is not a quiet folder: it says so and falls back.
- Write the test with the error case: the reply that fails, the query that errors, the watcher that dies.

Seen: #301 (a failed or malformed caps reply meant writable), #306 (a failed eligibility query parked a loop forever
as if the queue were empty), #292 (a Windows watcher error unwatched silently).

## 3. Events that replaced polling

Ask: what signal does the old poll catch that the new event does not, and does my loop wake itself?

- Missed signals: writes from another process, sleep and wake, a wall clock jump, a deadline the loop forgot to put in
  `next_deadline`, an absolute deadline reset by an unrelated event. Name where each one comes in.
- Self-triggering: does the watcher see the loop's own DB writes? Does a read path call `notify`? Count passes in a
  test over idle time on a fake clock: the answer is a number, and it is near zero.
- "Due but blocked" must sleep until something changes, never spin at 1 ms.

Seen: #292 and #306 (a watcher fired on the loop's own writes, 946 passes a second; a read path called notify, 67 a
second; a 1 ms busy loop on due but blocked).

## 4. Caches and limits against the working set

Ask: is every cap at least what one screen or one run uses, and is it applied after the filter?

- Compare each new cap to the most a person can have in view: an 8-image LRU on a page that shows 12 thrashes.
- Never clear or evict an entry while it is on screen. An eviction queue must flush on its own, not when an unrelated
  view happens to draw.
- A SQL `LIMIT` before a filter in code drops matches. Filter in the query, or page until the filter is satisfied.

Seen: #307 (8 images for 12 shown, 16 thumbs under a 20-step run, a markdown cache cleared with entries on screen, an
eviction queue flushed only by another view), #304 (`LIMIT 50` before the multi-word filter).

## 5. Indices after a splice or prepend

Ask: what holds an index or position into the list I just changed?

- Grep every field that is an index into it: cursors, `len` snapshots, the active item, hover, live switches, scroll
  anchors, pending fixes. Each shifts by the inserted count or is rebuilt from an id.
- Prefer ids over indices across a rebuild. An anchor that points at a merged row moves to the row that absorbed it.

Seen: #304 (cursor len, `active_session`, `switch_live`, hover and `end_fix` not shifted on prepend; anchors on merged
rows), #290 (a saved row index applied to rebuilt rows).

## 6. Tests that drive the real path

Ask: would my test fail if the app's real entry point skipped my fix?

- Call what the app calls: the handler, the `Api` method, the event, not the inner helper the fix lives in.
- Use a specimen as big as the bug: two rows, a page and a half, a second process. One row proves nothing about order.
- Break the fix on purpose, run the test, see it fail, then put the fix back.
- When the change is a flow a person drives, run it in the real app with verify-nova. A real-app run found what the
  unit tests missed in #290 and #304.

## 7. Lint traps only CI catches

Nobody runs clippy on the Mac, and each trap below cost a CI round trip of about 20 minutes.
`node scripts/lint-traps.mjs` finds all but the last in the lines your diff adds; the pre-push hook runs it as advice
(`--strict` exits 1). Read its output and fix what it lists before you push. `--base <ref> --head <sha>` replays one
commit of an old pull request.

- A function reaching 8 parameters (`too_many_arguments`): a struct, or `#[allow(clippy::too_many_arguments)]`
  directly above, as the file's neighbours do. #302, #304.
- `&[x.clone()]` for a one-item slice (`cloned_ref_to_slice_refs`). Use `std::slice::from_ref(&x)`.
  Equality assertions borrow their operands too, so `assert_eq!(ids, [x.clone()])` has the same fix. #302, #454.
- A closure that only forwards, `|a, b| f(a, b)` (`redundant_closure`): pass `f`. #307.
- A `MutexGuard` in scope at an `.await` (`await_holding_lock`): copy the value out or close a `{ }` block around the
  guard. `drop(guard)` before the await does not satisfy clippy. #298.
- `gpui::ScrollWheelEvent` is deprecated: `gpui::ScrollEvent`. #293.
- An item after a module's first `#[cfg(test)] mod tests { }` (`items_after_test_module`), a `#[cfg(test)]` helper
  too: move it above the tests. A `mod`, a macro, `#[test]` or a crate's derive after it lets clippy pass. #307.
- `x % 3 == 0` (or `!= 0`) on an unsigned value (`manual_is_multiple_of`): `x.is_multiple_of(3)`. Clippy lints only a
  type it is sure of (a parameter, a typed `let`, a cast), so the scan flags only a name the file types unsigned; a
  loop variable passes. Clippy's nightly stopped linting literal divisors (rust-clippy #16585); stable still does. #315.
- A type clippy scores over 250 (`type_complexity`): each path, tuple or slice costs 10 per level of nesting, a
  `dyn Trait` 20, a fn pointer 50, so `RefCell<Vec<Box<dyn Fn(u64, &mut App)>>>` is 281. Name a part with `type`.
  An alias is not scored, nor an async fn's return or a trait impl's signature. #307.
- A `#[cfg(test)]` above the file's first one when a source-scanning test reads it only up to there: the code below
  drops out of the scan. The scan finds those tests itself (`find`, `split(..).next()` or `split_once` on
  `"#[cfg(test)]"`, in a fn that walks a folder or names the file), so `glide`, `decision_buttons` and `one_detector`
  count, not just `dm_panel_lines`. Move it below the first one or into the tests module. #307.
- Windows-only code that does not compile on Windows (a nested fn used outside its scope, a `cfg(windows)` import
  unused elsewhere). The scan cannot see this one: read every `#[cfg(windows)]` block in the diff as the compiler would,
  name each item it uses and where that item is defined. #292.

## 8. What CI keeps failing on

Each of these failed CI on one or more of #451 to #462 in a single day, and each was visible before the push. Check the
ones your diff touches.

- **Run the lint scan first.** `node scripts/lint-traps.mjs --strict` before every push, not after CI. #455 met
  `await_holding_lock` in CI after section 7 already named it.
- **Store migration.** Bump `SCHEMA_VERSION` in `crates/core/src/store.rs` and the single version pin and history
  in `crates/core/tests/store_migrate.rs` together. Run `node scripts/verify.mjs test sequence-core store_migrate`.
- **Removing an export.** Fetch and merge current main into the branch before removing it. Search the merged tree
  for new callers and build the consumer before pushing (`npm run build --prefix desktop` for desktop exports,
  `cargo build --workspace --locked` for Rust).
- **A new capture scene needs the scene list.** `desktop/test/capture.mjs` is counted by
  `scripts/verify-nova.test.mjs` (the number of light and dark loops and the sorted scene list). Add the scene there in
  the same commit and run `node --test scripts/verify-nova.test.mjs`. #460.
- **A merge of main into your branch.** When another pull request lands, files that hold lists (the scene list above,
  tool lists, CORE-API tables) conflict. Keep the union of both sides, keep every negative control, and rerun that
  file's test. Merge, never rebase. #451 after #460.
- **Capture in a small window.** The host asks for 1440 by 940, but a smaller window (1024 by 680) reproduced the
  #460 CI timeout here. A menu or popover opened on a partly visible element can scroll the transcript and
  close itself. Open without scrolling (`focus({ preventScroll: true })`), close only on scrolling the person does,
  and shoot once at 1024 by 680 before pushing. A capture that passes here and times out in CI is usually this. #460.
- **Windows paths.** CI's Windows job is the first real Windows run. Compare paths in canonical form: strip `\\?\`,
  compare drive letters without case, and treat an 8.3 short name (`RUNNER~1`) as the same folder only when it is the
  same file. Where a path must be relative (an artifact name), refuse drive and network (`\\host\share`) paths before
  resolving them; where it must be absolute (an output file), require the drive. Test both branches with the
  platform as a parameter, on the Mac. #460.
- **Secret scanners read history.** gitleaks scans every commit of the pull request, and a later commit cannot remove
  a finding without a force-push, which we never do. GitGuardian flags password-shaped literals even in tests.
  - In tests, write low-entropy placeholders such as `planted-pass` or `planted-token`. Never write a realistic
    password like `Winter2024!`, or a key-shaped string.
  - If a key-shaped string is the point of the test, add a `.gitleaks.toml` entry pinned to that file AND that exact
    line, in the same commit.
  - Run `gitleaks git --config .gitleaks.toml --log-opts=origin/main..HEAD` before pushing.
  - #453.
- **Streamed replies in tests.** Fake agents stream a reply word by word, and rows can split between any two words.
  Match on decoded text with `turn_said`, never on joined raw JSON bodies. #457, #462.
- **No images in the branch.** Before-and-after shots go on the never-merged `pr-shots` branch and into the pull
  request's table (#447 shows how). A squash merge would put PNGs in main. `git diff --stat origin/main...HEAD -- '*.png'`
  must be empty unless a doc links the image. #453, #456.
- **A red test your diff does not touch.** Before chasing it:
  1. Check whether it fails on main's recent runs, or on other pull requests in the same hour.
  2. Rerun only the failed job, once, after the whole run finishes.
  3. If it fails again, it is real: report it with the job link and the timing. Never loosen it.
  - Fixed so far: the terminal Find p95, the `context_handoff` tail race and the wake-turn matcher (#462).
  - Still watched: the `limit_hold` Windows timeout and `room_tests` reconnect.

## Done

Say in the pull request, under Verification, which sections applied and what you ran for each, with exit codes. A
section that did not apply gets one line saying why.
