# Hunt for 10x: memory of the engine and the desk

Base: `next` at 76b8f43. Measuring code only, not to be joined. Pretend data only.

## State, plainly
**No number about Nova exists yet.** Everything below is READ in the code, not measured. The queue ended before any measurement ran.
- `crates/nova-desk/examples/held.rs`: BUILT without errors (release). Never run, so its output is unchecked.
- `crates/nova-host/examples/held.rs`: NEVER COMPILED. Expect small errors.
- `mod noisy` at the end of `crates/nova-agents/src/codex.rs`: the one build FAILED with 4 errors (E0433, E0599, at least one about
  `Uuid::new_v5`). Likely cause, not confirmed: `-p nova-agents` alone leaves out uuid features that other crates turn on.
  The try with `--features uuid/v4,uuid/v5` was still waiting when it was stopped.

## Commands
Release, always `-p`. One measurement at a time on the machine, each about a minute.
```
cargo run --release --locked -p nova-desk --example held
cargo run --release --locked -p nova-host --features nova-host/pretend --example held a    # then b, c, d
cargo test --release --locked -p nova-agents --features uuid/v4,uuid/v5 --lib noisy -- --ignored --nocapture
```
Desk example: a counting allocator. A) 0/200/2,000/20,000 sessions: held, peak, bytes per session against JSON, bytes allocated per
changed row, `take()` with nothing new, closing. B) a talk of 100 to 100,000 items: held, a streamed word into answers of 1k/20k/200k
letters, 4 KB of command output, what stays after leaving (at once, a minute, an hour). C) 60 talks of 1,000 items opened and left, with
and without tabs. D) 20 rounds of work in 50 sessions.

Host example: the engine is a child of the example, so its counts are its own (allocator, SQLite, resident memory). `a` at rest and with
20 windows for 0 to 20,000 sessions. `b` allocations per event (rename, open, turn, commands, streamed words, prints, flood). `c` days:
50 sessions x 6 rounds, one session of 600 turns, one turn of 500/3,000 commands. `d` windows that do not read. `c` waits for the
pretend agent's idle end of 5 s; split `b` or `c` if they are too long.

## Suspected, by reading only
1. **A Codex command that prints a lot** (`nova-agents/src/codex.rs`, `item/commandExecution/outputDelta`, about line 1233). For every
   piece, `words::said` (`words.rs:278`) goes through ALL that is held (up to `KEPT`, 32 KB) letter by letter in `bare`, allocates a copy,
   and the `Call` is cloned. `talk.rs` `call` (about 339) then puts most of these aside, because it tells at most every 250 ms (`PRINTS`).
   So nearly all of that work is thrown away. Fix would be: keep only the raw text, and make `said` when it is told or ends. Must keep:
   the last piece is told when the command goes quiet or ends, `behind` commands, order against words. Ceiling unknown until `noisy` runs.
   `noisy` counts what it costs now against only keeping the text and one `said`. That least cost is slightly too low for long runs: it
   leaves out four `said` a second.
   How large and how frequent Codex's real pieces are is unknown, and decides whether a person can feel it.
2. **OMP previews** (`omp.rs` about 900, `progress`): each preview holds all the output so far and goes through `said` whole, so the cost
   may grow with the square of the output. Depends on how much OMP itself caps, which was not checked. No measuring code yet.
3. **First list for a window** (`nova-host/src/lib.rs` about 1105, `Up::Watch`): all rows as `Vec<Row>` under the core lock, then all
   encoded and queued. Peak = rows + JSON, per window. Host part `a`.
4. **A command that prints rewrites its whole item** (4 to 6 KB) in store, JSON and wire each time (`nova-host/src/turn.rs` `call`/`put`,
   `nova-store/src/write.rs` `put_item`). Limited to about 4 a second, so perhaps small. Host part `b`.
5. **Desk, one changed row**: `put` clones the row (`nova-desk/src/lib.rs` about 1257), then `take()` runs `relist`/`regroup` when
   stale. Desk part A.
6. **Closing a window or leaving a host** writes the whole list (`keep_host`/`list`, about 3525). Desk part A.
7. **Window that stopped reading**: `nova-link/src/frame.rs` ends its line at 8 MB of news (`BEHIND`), but one answer has no bound of its
   own. Host part `d`.
8. A new connection for each search (`finds()`), and what stays of `workers` after a session ended. Host parts `b`, `c`.

## Looks fine by reading, not proven by a number
- One encoding of news is shared by all windows (`Out(Arc<[u8]>)`).
- Desk lets go of talks: 12 kept after leaving, 40 for tabs, beginnings after 60 s (`CHATS`, `IN_TABS`, `LEFT`).
- Memory of the brain's SQLite is let go after use (`nova-brain/src/lib.rs:463`).
- Terminal history is in compressed blocks, 100,000 rows at most. Program lines, complaints and command output have limits.
Nothing is ruled out by measurement.

## Next steps, in order
1. Run the desk example. Check that its numbers make sense before using them.
2. Make `noisy` build, run it. It is the quickest proof for suspicion 1. Then look at real piece sizes in `tests/seen`.
3. Make the host example build; run a, b, c, d.
4. For what stands out: at least 5 readings with middle and spread, a quick hack that skips the work to prove the ceiling.
5. Optional: `NOVA_LONG_TALK=100000` with `a_long_talk_keeps_every_message_in_its_inbox_in_order` (`nova-host/tests/big.rs`) prints the
   peak of a large import; terminal history.
6. Report under 600 words: per candidate title, file:line, trigger and how often, numbers by size with command, ceiling (proven or
   estimated), what a person feels, fix in two sentences, what could break, risk, how sure. Then what is fine, with numbers.
   If there is no 10x, say so. No build of the fix.

Not ours: #653 first picture, #654 flaky tests, #657 activity bubble, #659 signs over Remote Desktop, #669 cost of a long turn in
`chat.rs`, #670 Linear, #671 open-a-folder list, #673 closing unused tabs.
