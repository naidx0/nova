# A fork of a session

Another session begins with all that was said in one. Nothing ties the two together from then on: no helper's row, no answer that comes back, and whoever settles or deletes one leaves the other. Issue #756, part 1.

**What it has.** All up to the last finished turn (`Act::Fork`, `crates/nova-host/src/fork.rs`). What waits, what is asked and what the running turn has read stays with the first one, which is neither stopped nor told anything. The talk is laid down in parts before the lock is taken, so nobody waits for a long one. Its items have new ids, its files stay where they are.

**What its agent knows.** A driver says with `Event::Place` where a turn ended, by the name that its own program has for that place. A fork begins at it: `fork:<id> at <place>` in `talks.resume`.

| Agent | How it begins |
|---|---|
| Claude Code | `--resume <id> --fork-session --resume-session-at <last answer>` |
| Codex | `thread/fork` with `lastTurnId` |
| OMP | `--fork <id>`, which knows no place: only while nothing was said in the first one since |
| Antigravity, Devin, Grok Build, OpenCode | They cannot. Their agent is told what was said, as when a session changes its agent |

The same telling follows when the program opens no copy, takes longer than half a minute for it, or another agent is chosen before the first message. The line in the talk says so, and what was left out stands under the pointer (`Forked::left`).

**Where it works.** In a git project in a copy of its own, made at the press and with what is in no commit. Of a session that works in a copy it is a copy of that copy. Until the first message the person can choose the same folder (`Act::InCopy`). Without git, or with too little room, it is the same folder from the start, and the line says so.

**What it may.** No more than the first one. The fork of a shared session is not shared.

**What it costs.** Nova copies a talk of 100,000 items in 4.7 s, and no other act waits longer than 0.3 s meanwhile (`big::a_fork_of_a_long_talk_has_all_of_it_and_holds_up_nobody` with `--release`, on a small machine in the cloud). Its tab stands there at once. Claude Code opens a made-up log of 300 MB less than a second later than one of 1 MB, and one of 800 MB three seconds later, with 1.3 GB of memory for a moment.

**An agent forks nothing by itself.** A tool for it would need what `start` has: who may, how many, and who pays for them.
