# Handover: agents, tools program, terminal

Area: `nova-agents`, `nova-mcp` with `nova-host mcp`, `nova-host` `tools.rs`, `given.rs`, `inside.rs`, `words.rs`, `terminal.rs`, and `nova-terminal`.
Question: is there a win of 10x or more that a person feels? No number, no theory.

## Measured so far: nothing
No measurement has run. The first build failed (`-p nova-agents` alone: `uuid::Uuid::new_v4` is missing, a feature that only
`nova-host` turns on). The second one waited in the queue until this handover. So **the measuring code below has never been
compiled**: expect small errors first. All that follows was only read in the code.

## Measuring code
`hunt/agents.sh` runs all, `hunt/agents.sh <name>` one.
| Test | What |
|---|---|
| `hunt_lines` (`nova-agents/src/hunt_process.rs`) | lines of 1 KB, 100 KB, 10 MB, 30 MB; 20,000 pieces read and parsed; stripping of a result; `differ` of 2,000 lines |
| `hunt_claude` | answers of 200 / 2,000 / 20,000 pieces in the driver; tool input in pieces, today and with only new commas looked at |
| `hunt_codex` | output of a command in pieces, today and only kept |
| `hunt_acp` | updates that bring the whole output again, parsed and heard |
| `hunt_agents::throughput` | MB/s of seven floods through `Screen`, bytes of a frame, search, save, another width |
| `hunt_agents::cat` | `cat` of 100 MB in a real shell, seen and read by nobody, beside a bare console |
| `hunt_agents::tools_program` | 50 tools programs: start, list, memory, processor while idle |
| `hunt_agents::idle` | the engine with none and with 50 idle sessions |
| `hunt_agents::sessions` | first and next message, `find`, `read` with 100 / 2,000 / 20,000 sessions |
| `hunt_agents::pieces` | 200 to 60,000 pieces through the engine to a window |

"Only new commas" and "only kept" are ceilings by a quick hack, no fixes. Also ready, from before:
`NOVA_TABLE=1 cargo nextest run --release -p nova-host --features nova-host/pretend -E 'test(/^speed::/)' --no-capture`.

## Suspected, not measured (lines as of `next` 76b8f43)
1. `nova-agents/src/codex.rs:1232`, `item/commandExecution/outputDelta`: every piece strips the whole kept text again (`words::said`
   over up to 32 KB) and copies the call, and only then `Desk::call` (`talk.rs:312`) drops all but four a second. Work is pieces x 32 KB
   to keep 4 KB. Fix would be: keep the text, strip it when a preview goes out. Whether Codex limits the number of pieces is not checked.
2. `nova-agents/src/claude.rs:1055`, `types()`: each piece of a tool's input parses every beginning that ends at a comma again.
   Worst for tools whose target is never told and for a long command with many commas; it stops at 4 KB, so it may be too small to feel.
3. `nova-host/src/tools.rs:873`, `find`: loads all things and spaces, looks up the space of each by a walk and makes a `key` (only text,
   no file system) for each; `git ls-files` for each search with words. Grows with the number of sessions.
4. `nova-agents/src/acp.rs:838`, `merge()` copies the whole call for each update and `describe` (1634) strips all output again. Quadratic
   when an agent sends all output each time, but so is what it sends: at most a few times the parsing.
5. One `nova-host mcp` for each session (`nova-host/src/program.rs:50`). In the shipped app it is the whole window program again: its
   memory there cannot be seen on Linux.
6. `nova-agents/src/omp.rs:211`: a whole start of `omp config get` before each session of OMP.
7. `nova-host/src/tools.rs:5021`: a file of up to 4 MB is read whole for each page of 8 KB.
8. `nova-terminal/src/screen.rs:288`, `drain()`: each row that leaves the screen is made into `Cells` and packed, also when it will
   fall out of the 100,000 rows. Throughput unknown.

## Read, and nothing found (not measured either)
- `process.rs:639`: one line is gathered and parsed once, linear. A second parse only for broken letters.
- OMP asks for changes only, so its answers are not quadratic. Claude's words go through as they come.
- Terminal: frames at least 8 ms apart, at most three unread, at most two screens of rows. Nobody looks: no frames. The save is at most
  2,000 rows every 5 s.
- An idle session has no timer unless something was left running (then 2, 10, 30, 60 s).
- `inside.rs`, `given.rs`, `words.rs` of the host: nothing that grows. The list of tools is about 11 KB of source text.
- `remember` and `forget` wait 300 ms on purpose.

## Next steps
1. `cargo test ... --no-run` as in `hunt/agents.sh`, mend what does not compile.
2. Run it test by test, five readings or more, middle and spread. Begin with `hunt_codex`, `hunt_agents::sessions`, `hunt_agents::cat`.
3. Drop 1 and 2 where the whole cost of a turn is under some tens of milliseconds, whatever the factor is.
4. If `throughput` is far under the bare console, take a profile of `drain`, `row::row` and `History::push`.
5. Report under 600 words, best first, then what is fine with its numbers. An honest "nothing" is a good answer.
