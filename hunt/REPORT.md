# Memory of the engine and the desk: what was measured

Base: `next` at 76b8f43. Pretend data. Linux, 4 cores, release without LTO, 16 units. A counting allocator in both examples. Middle, and
in brackets least and most. This branch is measuring code with three throwaway shortcuts, all off by default, not to be joined.

**In short:** neither the engine nor the desk leaks. There is no 10x in memory in use at rest. There are two real
10x in work and bytes per event: the desk makes its whole list anew for nearly every step of an agent, and a look into the Inbox reads
every session, twice, while others wait. Finished letters (section 3, asked for later) are no 10x in memory in use: 3x to 8x, the
most with letters of the greatest length. They are what a desk holds that nobody needs.

```
cargo run --release --locked -p nova-desk --example held -- s     # s: steps, a b: sizes and talks, n: nobody puts away, e: reading words
cargo run --release --locked -p nova-host --features nova-host/pretend --example held e   # a b c d e f g, HUNT_SHORT=1 for the shortcut
```

## 1. Desk: one step of one agent sorts every session that is not put away

`nova-desk/src/lib.rs` `put`: `stale` is set when `mark` differs, also from "reads" to "writes", and when `touched` differs, also of a
helper. Then `take` runs `relist` and `regroup`, which go through all sessions that are not put away, on the thread that draws.

**How often:** a real turn of 10 commands, 10 reads, 10 thoughts and 10 answers told 45 rows, and 21 of them sort the list, 1 by a new
time (engine part `g`). So about once for every second row, for each session at work. The steps of helpers come together, 4 times a
second at most.

| sessions not put away | a step today | with the shortcut | bytes today | with it |
|---|---|---|---|---|
| 200 | 171 us (162 to 217) | 4 us | 86 KB | 5 KB |
| 2,000 | 2.1 ms (1.9 to 2.9) | 4 us | 505 KB | 5 KB |
| 20,000 | 45 ms (42 to 50) | 5 us | 6.4 MB | 5 KB |

n=40. The ceiling is measured. After each kind of step the lists at the left, what runs and what needs the person were compared: the same
with and without. What counts is how many are not put away. When 9 of 10 are, 20,000 sessions cost 3.5 ms and 2,000 cost 0.29 ms.

**What a person feels:** at 200 nothing. At 2,000 a quarter of a picture at 120 Hz for each step, so a little smoother with several agents
at work. At 20,000 several pictures are lost for each step. I did not see it in a window, and a new Mac is quicker than this machine.

**Fix:** another kind of work is no reason to make the list anew, and neither is a new time of a helper within a program, which stands in
no list. A begin or an end of a turn still sorts (2.4 ms at 2,000), which is seldom enough.

**Risk:** low for the first half, medium for the second. The shortcut also skips helpers with a session of their own, whose order among
what runs goes by time: a fix must keep to `inside`. With the shortcut on all 48 and 749 tests of `nova-desk` (`--lib`, `--test all`)
pass, so none of them watches that order.

## 2. Engine: a look into the Inbox reads every session twice, once while it holds everybody up

`nova-host/src/brain.rs` `from_services`: `store.rows(0)` under the lock of the core, to find cards and servers, though both have an index.
`from_agents`: `finder.things()`, all sessions, to find those that changed.

**How often:** every 5 s while a window shows the Inbox (`AGAIN` in `nova-desk/src/came.rs`), else every 2 minutes with a window open and
every 10 without. That rhythm is read in the code (`window/src/control/mod.rs:1048`), not timed.

| sessions | asked for | with the shortcut | answer | with it | another window waits at most | with it |
|---|---|---|---|---|---|---|
| 200 | 3.0 MB | 0.4 MB | 5.6 ms | 3.2 ms | 1.6 ms | 1.4 ms |
| 2,000 | 24 MB | 0.8 MB | 21 ms | 7.2 ms | 6.3 ms (5.5 to 8.1) | 1.6 ms |
| 20,000 | 298 MB | 4.4 MB | 190 ms (184 to 193) | 26 ms | 60 ms (59 to 63) | 1.3 ms |

n=6. Without a look the other window waits 1 ms. The ceiling is measured: 30x to 68x in bytes, 4x to 46x in what others wait, 3x to 7x until
the answer. The peak at 20,000 is 43 MB more for a moment, and nearly none with the shortcut.

**What a person feels:** at 2,000 nothing, perhaps a little battery. At 20,000 a hitch of 60 ms every 5 s in words that stream.

**Fix:** ask for cards and servers by their index, and for sessions only those that changed since the last look (`rows` by `rev`). The look
for what was deleted stays at the start and after a failed look; while the engine runs a deletion is said already.

**Risk:** low for cards and servers. Medium for sessions: one whose look failed must be found again. `AskBrain::Pull` in the same file reads
all rows for one card, which `w.decision(id)` gives; seldom, but free.

## 3. Desk: finished letters keep their words, and a window that begins again makes far too much room for them

Asked for by the lead, from a claim of 10.5 MB that could be 3.6 at 3,000 letters. The claim holds roughly: 12.0 MB and 5.5 MB with letters
of 2,000 bytes. Beside it stands a second cause that the claim did not name.

**a. The words stay.** `nova-desk/src/lib.rs` `read_host` and `list`: a card with `Decided::Chosen`, `Handled` or `Passed` keeps `whole` (up
to 8,000 bytes) and `draft` (up to 3,000) in the window and in its kept list. I found no code that ever removes a finished card.

**b. Room by bytes.** `read_host` calls `rows.reserve(bytes.len() / 400)`, as if each line were a session of 400 bytes. A letter has 2,600 to
9,000, so the table gets room for 6 to 22 times the rows, at about 1.2 KB each, and never gives it back.

**How often:** the memory is held as long as a window is open. b happens at each start of a window that has a kept list. Writing the list: when
a window closes and when a computer goes.

Resident memory above that of a window without letters (4.2 MB), read from its kept list in a new process, n=5, at most 0.7 MB between least and most:

| letters, bytes each | as it is | only b mended | card alone | gain of all |
|---|---|---|---|---|
| 300 of 2,000 | 2.3 MB | 1.2 MB | 0.6 MB | 4x |
| 3,000 of 2,000 | 21 MB | 12 MB | 5.4 MB | 3.9x |
| 20,000 of 2,000 | 140 MB | 87 MB | 44 MB | 3.2x |
| 300 of 8,000 | 4.3 MB | 3.0 MB | 0.6 MB | 7x |
| 3,000 of 8,000 | 40 MB | 29 MB | 5.3 MB | 7.5x |
| 20,000 of 8,000 | 261 MB | 202 MB | 44 MB | 5.9x |

What is asked of the system is more, since much of the empty table is never touched. Windows counts such room against what all programs may
have together (known of Windows, not measured here):

| letters, bytes each | as it is | only b mended | card alone | opens, as it is | b mended | card alone |
|---|---|---|---|---|---|---|
| 300 of 2,000 | 5.5 MB | 2.0 MB | 1.3 MB | 3.3 ms | 2.6 ms | 1.8 ms |
| 3,000 of 2,000 | 46 MB | 12 MB | 5.6 MB | 19 ms | 24 ms | 12 ms |
| 20,000 of 2,000 | 355 MB | 87 MB | 44 MB | 131 ms | 151 ms | 75 ms |
| 300 of 8,000 | 12 MB | 3.7 MB | 1.3 MB | 4.3 ms | 5.0 ms | 2.1 ms |
| 3,000 of 8,000 | 178 MB | 29 MB | 5.6 MB | 35 ms | 54 ms | 11 ms |
| 20,000 of 8,000 | 775 MB | 201 MB | 44 MB | 247 ms | 325 ms | 73 ms |

That is 4x to 32x, but on room, not on memory in use. b alone opens slower here because the shortcut counts lines byte by byte.
Heard live and not read again (n=7), 3,000 letters of 2,000 hold 12.0 MB and 5.5 MB without words. The kept list is 7.6 MB and 1.1 MB,
written in 9 ms and 3 ms; at 20,000 it is 50 MB and 7.4 MB, in 79 ms and 26 ms. `came_in()` hardly changes (1.8 and 1.5 ms at 3,000, 27 and
25 ms at 20,000): it goes through the cards, not the words.

The words are pretend, and all letters in a row have one length. How long real ones are and how many a person has was not measured.

**What a person feels:** at 300 nothing. At 3,000 a window is 15 to 35 MB smaller. At 20,000 it is 100 to 220 MB smaller and opens 55 to
170 ms sooner.

**Fix:** b first, in one line: room by the number of lines, or no reserve. Then take `whole` and `draft` off a card when it comes in finished,
both from the engine and from the kept list.

**Risk:** b none that I see. a is medium. `why` has to stay: the list of what is done shows a card of a service by it (`card.rs` `came`), and the
table above is without it, so add 0.7 MB at 3,000. Undo makes the card open at once in the window (`acts.rs` `Act::Undo`), without its words until
the engine answers, and with none while that computer is away. The row under a press that is not yet told (`under`) has to keep them.

**How sure:** b and the ceiling are measured. That nothing else reads the words of a finished card is from reading the code, not from a test.

```
cargo run --release --locked -p nova-desk --example held l                       # held live, the list, came_in
cargo run --release --locked -p nova-desk --example held again 3000 2000 -      # one start: MB asked, MB resident, ms open, ms came_in; r: b mended, c: card alone
```

## Looked at and dropped

- **What a session takes in the desk:** 2.2 to 3.4 KB, 6 to 9 times its words of 384 bytes, because `Thing` is 1,200 bytes whatever is in it.
  5 MB at 2,000 and 43 MB at 20,000. Estimated 4x at best, on little.
- **Reading a row or item:** the way for later versions (`#[serde(untagged)] Unknown`) makes serde copy everything first. 3.2 KB instead of
  2.0 KB for a session: 1.6x.
- **A small command in the engine:** about 90 to 260 KB in 1,000 allocations, for 1 ms with all the pretend agent does. Seven of ten bytes
  are the same session row read again. It would be 10x on something that nobody waits for.
- **A command that prints 4 KB:** about 480 KB each time, 1 ms, 4 times a second at most.
- **End of a turn:** reads the newest 500 items (`made.rs:37`) and 50 (`words.rs:113`). 1.5 MB, 2.6 MB in a talk of 20,000, 18 MB behind
  answers of 200,000 letters. It has a bound, and happens once a turn.
- **Closing a window:** writes the whole list: 0.8 MB in 3.6 ms at 2,000, 7.6 MB in 37 ms at 20,000. Once.

## Already fine

- **Engine at rest** holds 0.17 MB with 0 and with 20,000 sessions, 2.7 MB in SQLite, 3 to 15 MB resident. An empty session costs nothing.
- **A window more:** 42 KB. Five that ask for 20,000 sessions and read nothing hold 39 MB until they are cut off at 8 MB of news. Then 0.9 MB.
- **Days:** 6 rounds in 100 sessions leave 0.9 to 1.4 KB a session once the agents are gone. While they wait 10 minutes for more, about 40 KB
  each, of which the pretend agent has a part. A real agent's own program was not measured. 600 turns of one agent: 0.28 MB.
- **20 talks of 5,000 items** read to their beginning and closed: 0.17 MB before and after.
- **Per event** the engine's cost is the same with 20, 2,000 and 20,000 sessions. A streamed word: 8 KB.
- **Desk:** a word into an answer of 1,000 or 200,000 letters costs 3 KB and 3 us. A talk of 100,000 items takes 132 MB while one stands at
  its beginning, 0.6 MB a minute after leaving, 1,350 bytes an item for 989 of words. 60 talks with tabs of their own: 7 MB. 20 rounds of
  work in 50 sessions: 6 KB more.

## Not measured

A real window, Mac or Windows. The programs of real agents. Terminal history. The import of a large history.
