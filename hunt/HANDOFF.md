# Background work of the engine: handed over before anything was measured

**There is not one number yet.** The measuring code was compiled once, and its run never got its turn in the build queue.
It has never been run, so its own faults are not known either. All below was only read in the code, on `next` at 76b8f43.
"Suspected" means: the work is there in the code, and what it costs is not known.

## How to measure
`hunt/run.sh`, or one part: `cargo test --release --locked -p nova-host --features nova-host/pretend --test all -- rest_cost::a_logs --ignored --nocapture --test-threads=1`.
`NOVA_MB=100,2000` sets the sizes of `a_logs`. The code is `crates/nova-host/tests/rest_cost.rs`, with its line in `tests/all.rs`.

| Test | What it is meant to show |
| --- | --- |
| `a_logs` | 100 MB and 2 GB of Claude Code and Codex: read first, nothing new, one line more, after a restart, each part alone, ten rounds while nobody looks |
| `b_grok` | one more turn of Grok beside 2,000 to 500,000 known answers, then the same with an index by `talk` (the ceiling) |
| `c_rest` | engine at rest with 100, 2,000 and 20,000 sessions: CPU, bytes, wakeups in 20 s, and with a round of the inbox each second |
| `d_programs` | one look at all programs, and an engine with and without a terminal that rests |

Mind: engine and window are in one process there, so CPU, bytes and wakeups are of both. Bytes are those of calls
(`rchar`), not of the disk. Files come from the cache of the system. `c_rest` starts no pretend agent and no `gh`.
Logs are made with about 12 KB for each answer: a guess, not taken from real ones.

## Suspected, strongest first
1. **Grok: all answers are gone through for one more turn.** `nova-store/src/logs.rs:291` (`there`, called at 230, query at 298).
   `answers` (146) has only its name as key and none by `talk`. It runs for each piece of a Grok file whose session is known,
   in one read of many sessions once for each: sessions times all answers of all agents. A fix may be one index. Only who uses Grok pays.
2. **An open Usage page adds up everything again.** `nova-host/src/logs.rs:72` (`logged`) walks all folders, reads all places,
   asks the store once for each talk that Nova had (`knows`, 92) and goes through 90 days of answers (`used`, 94, query at `nova-store/src/logs.rs:436`; `begins`, 395).
   One new line costs all of it. It is asked on opening, after each turn that ends, and again and again while somebody
   works (`window/src/usage/mod.rs`, `goes_on` and `counts_again`), and once for each 1.2 s of a first read. Sums kept by quarter of an hour could replace it.
3. **The round of the inbox reads the whole list.** `nova-host/src/brain.rs:500` (`from_agents`): `finder.things()` (505) parses every
   session, every 2 minutes with a window and every 10 without. Then up to 500 items of each session touched since, under the lock of the core (517).
4. **A terminal that only rests keeps the look at programs going.** `nova-host/src/jobs.rs`, `quiet` and `keep`: with any shell open the engine lists
   all programs every 2 s with a window, 10 s without. Windows opens each program for its birth (`nova-agents/src/runs.rs:949`). That can only be measured there.

## Answered by reading, to be confirmed by `a_logs`
What was read is not read again after a restart, nor when a line is added: the place in each file is kept in `logs.db`, and lines are
read on from there. Files that are read as a whole (zipped, counts of Grok, a conversation) are read again when they change.

## Timers found by reading
- Logs, nobody looks: every 10 min, at most ten slices of 0.2 s, only when the computer is calm. The walk through all folders comes on top.
- Inbox and mail: 2 min with a window, 10 without. Five services: the same. GitHub: 90 s and 10 min, one `gh` each; the inbox starts one more each round.
- Programs: 2 s, 10 s, or 60 s when nothing runs. Updates: first after 10 min, then every 15.
- Awake: 10 s only while somebody works. Helpers: 5 s only while one waits. Load: 2 s only while a window shows it. Routines: 30 s at most while one is due.
- Asleep until woken: saved words, steps, cleaning up, connections. The library is filled once at the start.

## Ruled out
Nothing by a number. Skills, history, site and prices have no timer of their own that was seen. `nova-brain` dreams once a day.
`nova-brain/tests/speed.rs` was read and not run. Of memory, routines and servers only parts were read.

## Next steps
1. Run `b_grok` (quick, and says whether 1 stands), then `c_rest`, `d_programs`, `a_logs`. Check that each does what it says.
2. For 2 and 3: how often that path really runs, then a quick hack for the ceiling.
3. Measure `Get::Spent` too (`nova-store/src/find.rs:191`): it is asked together with the logs.
4. Look again at open pull requests. Only #675 was open, and of the engine's sources it changes only `nova-host/src/pretend.rs`.
