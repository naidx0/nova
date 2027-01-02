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

The same telling follows when the program says that it can open no copy (`nova_agents::opens_no_copy`), when it takes longer than half a minute and then starts without one, when the first one was shared with only what came from then on, or when another agent is chosen before the first message. The line in the talk says so, and what was left out stands under the pointer (`Forked::left`). Who is not signed in, offline or at a limit loses nothing: the next message tries the copy again.

**It knows that it is elsewhere.** With the first message its agent hears once in which folder it works now, that each path from before is at the same place in there, and that the old folder belongs to another session and is never written to. That goes to all agents, also to those who get a summary (`fork::where_it_is`). Of a session that was at work it also hears that files may have half of something, and the line says "while it was working".

**Where it works.** In a git project in a copy of its own, made at the press and with what is in no commit. When Nova ends before that copy is there, the next start makes it. Of a session that works in a copy it is a copy of that copy. Until the first message has reached its agent the person can choose the same folder (`Act::InCopy`), but only where the first one works in the folder of the project itself, and not when something lies in the copy alone. It has no choice of another project: a session with changes in its copy is moved only after "Apply changes" or "Discard". Without git, or with too little room, it is the same folder from the start, and the line says so.

**What is deleted with it.** Its copy. So the question before says how many changed files were not applied, and has "Apply changes" beside "Delete".

**What it may.** No more than the first one at that second: what was given with `@` and not refused since, each page only where it was given. Rights that were given to the first one alone come along only when they are narrower than those of a new session. The fork of a shared session is not shared. What Nova is made to forget its agent forgets as well, in both, whenever the fork was made. A run of a routine, a session that another app started, and the helpers of both cannot be forked: they are held to less than what a person begins, and the fork would not be.

**What it does not take along.** What waits to be sent, open questions, a goal, its helpers and what runs in the background stay with the first one. What git is told to ignore, such as `.env`, is not in its copy. A file with a key in it that git is not told to ignore is there: left out it would count as deleted, and "Apply changes" would delete it in the project.

**What was used.** What the first one used before the fork counts for that one alone, also when either of the two is deleted. The program writes it into the log of the copy once more, and there it is passed over.

## From another folder

Read on 2 January 2027 in what the makers publish. Nothing was run with a real account.

| Agent | Finds the first session from the folder of the copy? | And works there? |
|---|---|---|
| Claude Code | Yes. It looks in the current project and its git worktrees, and a copy of Nova is such a worktree. Then in all other projects. [Sessions](https://code.claude.com/docs/en/sessions#resume-by-session-id-or-name). The list of changes does not say since when it looks in the others. It names resuming from another worktree since 2.1.19, and for the list of sessions since 2.1.94. [Changes](https://github.com/anthropics/claude-code/blob/main/CHANGELOG.md) | Yes, in the folder that it is started in |
| Codex | Yes, by its id, wherever it was | Yes. `thread/fork` takes `cwd`, already in [0.115.0](https://github.com/openai/codex/blob/rust-v0.115.0/codex-rs/app-server-protocol/src/protocol/v2.rs). It takes `lastTurnId` only since [0.143.0](https://github.com/openai/codex/blob/rust-v0.143.0/codex-rs/app-server-protocol/src/protocol/v2/thread.rs), and an older one passes over it and would copy all. So with those Nova tells what was said |
| OMP | Yes, in this project and then in all others | Yes. `forkFrom` writes the copy for the current folder. [main.ts](https://github.com/can1357/oh-my-pi/blob/main/packages/coding-agent/src/main.ts) |

A version that does not find the first one says so, and then its agent is told what was said. So it is with a Claude Code that does not know `--resume-session-at`, which no page of its maker names.

**What it costs.** Nova copies a talk of 100,000 items in 4.7 s, and no other act waits longer than 0.3 s meanwhile (`big::a_fork_of_a_long_talk_has_all_of_it_and_holds_up_nobody` with `--release`, on a small machine in the cloud). Its tab stands there at once. Claude Code opens a made-up log of 300 MB less than a second later than one of 1 MB, and one of 800 MB three seconds later, with 1.3 GB of memory for a moment.

**An agent forks nothing by itself.** A tool for it would need what `start` has: who may, how many, and who pays for them.
