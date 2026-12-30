# Report: agents, tools program, terminal

**There is no win of 10x here that a person feels.** Two paths have a factor of over 100, but what they cost is small and is
spread over the time a command or a model takes. Both are cheap to mend, for the processor and not for the eye.

Linux, 4 cores, release without LTO. Middle (lowest to highest), 5 readings or more. `hunt/agents.sh <test>` runs one.
Nothing here ran on a Mac or on Windows, or with a real agent.

## Candidates, best first

### 1. Claude: input of a tool, parsed from the start for each piece
- Cause: `crates/nova-agents/src/claude.rs:1055`, `types()`. Each piece parses every beginning that ends at a comma again, up to
  4 KB. It ends early once the target is known, so it is worst where that comes late or never.
- How often: each call of a tool, while the model writes it.
- `hunt_claude`, pieces of 12 B, the whole input. "After" is a hack that only parses at new commas:

| Input | Today | After, measured |
|---|---|---|
| todo list, 1 KB | 6.4 ms | 0.24 ms |
| todo list, 2 KB | 51.9 ms (51.6 to 52.2) | 0.93 ms |
| todo list, 4 KB or more | 424 ms (423 to 425) | 3.7 ms |
| long command, 1 KB | 4.5 ms | 0.14 ms |
| long command, 4 KB or more | 164 ms (161 to 165) | 1.3 ms |
| whole file, 4 KB or more | 50 ms (49 to 50) | 0.4 ms |

- A person feels: nothing. 4 KB is some 1,000 tokens, many seconds of writing (estimated), so a few percent of one core.
- Fix: remember up to where the commas were tried, and parse only at new ones. Risk low. Sure of the numbers; the sizes of
  real pieces and inputs were not seen.

### 2. Codex: what a command prints, stripped anew for each piece
- Cause: `crates/nova-agents/src/codex.rs:1232`. Up to 32 KB are stripped for each piece, and `talk.rs:339` then drops all but four a second.
- How often: each piece of output. Copies of Codex's code (a mirror and crates made from it, not its own repository, and perhaps
  not today's) read at most 8,192 B at once and tell at most 10,000 pieces for one command. How often they come is what the command writes.
- `hunt_codex`. "After" only keeps the text; four strips a second (0.15 ms a second) come on top:

| Pieces | Today | After, measured |
|---|---|---|
| 100 of 8,000 B (0.8 MB) | 3.7 ms (3.7 to 3.8) | 0.01 ms |
| 1,000 of 1,000 B (1 MB) | 36.4 ms (36.3 to 36.6) | 0.03 ms |
| 10,000 of 80 B (0.8 MB, the most pieces) | 368 ms (367 to 369) | 0.2 ms |

- So 37 µs a piece once 16 KB are there. 1 MB costs 4 to about 370 ms, by the size of its pieces.
- A person feels: nothing. It passes the "some tens of milliseconds" only with many small pieces, and those are spread over the command.
- Fix: keep only the text, and strip it when a preview goes out. Risk low. Sure of the numbers, less of the pieces.
- The others: Claude's progress (`claude.rs:749` and `754`) comes as a whole text each time. OMP (`omp.rs:902`) and those over ACP (`acp.rs:838`, Grok, Devin,
  Antigravity, OpenCode) are given the text by the program, and ACP costs 4x the parsing: 200 updates (1.7 MB) 4.0 ms,
  1,000 updates (41 MB) 91 ms (`hunt_acp`). Claude's and OMP's were only read: one strip for each message that brings that
  text anyway. How often they come was not seen. Nothing to win in what was measured.

### 3. `find` grows with the number of sessions
- Cause: `crates/nova-host/src/tools.rs:873`, with `nova-store/src/tools.rs:193`: all things are read and parsed for each call.
- How often: when an agent calls it, between answers of its model that take seconds.
- `hunt_agents::sessions`, 5 messages each, through the real tools program:

| Sessions | without words | one word | two words, never together |
|---|---|---|---|
| 100 | 1.5 ms (1.2 to 1.8) | 4.5 ms (4.1 to 4.7) | 3.8 ms (3.6 to 4.1) |
| 2,000 | 6.9 ms (6.7 to 8.0) | 17.3 ms (16.7 to 17.5) | 15.0 ms (14.7 to 15.8) |
| 20,000 | 69 ms (66 to 77) | 118 ms (115 to 128) | 122 ms (112 to 149) |

- Not in these: `git ls-files`, 24 ms for 50,000 files. After a fix: a few ms (estimated).
- A person feels: nothing, 0.1 s in a turn of many seconds, and only with 20,000 sessions. Drop it.
- Fix, if ever: keep the list in memory. Risk medium.

## Measured and fine
| What | Number |
|---|---|
| `cat` of 100 MB, plain / a colour each word | 1.66 s / 2.42 s, the same when nobody reads |
| frames sent for it | 183 / 280 |
| `cat` of 100 MB of only `y` (50 million rows) | 20.3 s; a bare console 8.0 s |
| the screen alone | 43 to 84 MB/s; only `y` 3.2 MB/s, about a million rows a second |
| a frame: one letter / a flood | 454 B / 12 KB |
| search in 100,000 rows | 24 ms |
| first / next message, until the pretend agent began | 8 ms (once 39) / 5 to 7 ms, also with 20,000 sessions |
| tools program: start and list | 2.4 ms, 1.2 MB of its own each, no processor at rest |
| a line of 1 KB / 100 KB / 10 MB over a pipe | 0.9 / 1.1 / 26 ms, most of the small ones is the start of `cat` |
| answer in 2,000 / 20,000 / 60,000 pieces to a window | 14 / 110 / 325 ms, linear |
| 4 MB file, first / late page (100 sessions) | 5.7 / 7.6 ms |
| 50 idle sessions | 9 MB, 0.13 s of the processor in 20 s, with pretend programs |
| the engine at rest | 20 ms in 60 s, five system calls in 10 s |
| a look at all programs, 283 / 683 there | 4.2 / 14.3 ms, each 2 s while a window is open and an agent or shell runs (Linux only) |

The pretend engine uses 2.2% of a core at rest. That is its own files for tests (`clock`, each 10 ms), not Nova: `rest` measures the real one.

## Agents and models, only read
The window asks all agents when it connects, when an account changes, when a check disagrees with the list, when a window comes to the front
and somebody in it has no agent that can answer, and again while one is silent. One look starts a program for each agent, side by side, and all who come meanwhile share it. For its own work
Nova keeps the answer for an hour. No timer repeats it.

## Not proven
- The start of `omp config get` before each session of OMP (`omp.rs:211`): needs the real program.
- The memory of the tools program in the shipped app, where it is the window's program: needs a Mac or Windows.
- A line of 30 MB of text: with its escapes it is 33 MB, over the limit of 32 MB (`process.rs:31`), so it is dropped by design. Taken out of the test.
- The console of Windows.
