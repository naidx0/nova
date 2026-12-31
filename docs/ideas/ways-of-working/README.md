# Ways of working

How a person says once how they like to work, as steps that Nova holds for every agent, tries on a few pieces of work
and throws away with one press.

Open `ways.html` (one file, needs nothing else). `overview.png` has Today and the four ways beside each other.
`pictures/` has every state at 480, 860 and 1440, and Ultra black and Dusk for the main ones.

## The ways

| | What it is | What it is compared with | What it costs |
|---|---|---|---|
| Today | You say it anew in each session, and nothing holds it | | You are the one who notices |
| 1 The end | It works as it likes. It is only done when the check passed and another agent found nothing | Hooks at the end of a turn in Claude Code and OMP; Nova's own `/goal` | Nothing stops it from building too early |
| 2 The line | The steps stand over the box. The one it is in is lit, a press on another moves it | Workflows in T3 Code and Kiro | One more line over the box, always |
| 3 Your sentences | You write how you like it. Nova makes steps of it and says beside each sentence whether it is held or only asked | Rule files, skills, playbooks: all only asked | Nova has to understand the sentence, so it can be wrong |
| 4 The map | Boxes and arrows. A press on a box says who does it | OMP plugins with state machines | Half the window, and most work has the same five boxes |

The first way is the smaller thing that does nearly as much. All four have the same three ready ones (Quick fix,
Feature, Only look), the same trying on past work, throwing away and bringing back.

A board was left out: decision 38 fixed the columns, and moving cards by hand is the opposite of "by itself".

## Advice

**Build 1, The end, first. Take the page of 3 as the place where one makes one's own.**

- Why: the evidence is for a check that the program runs and a second reader. It is not for many early steps.
- Why 3 for one's own: it is the only one that says honestly, sentence by sentence, what Nova cannot hold.
- What is lost: one does not see at a glance which step it is in, as in the line or the map. "Only look first" and "ask
  me before you build" are not in way 1; they come with the page of 3.

## Does it help at all

Partly. Mostly abstracts were read, not whole papers. Links are in `notes/others.md`.

| What | Says |
|---|---|
| Rules that are only asked | Followed 38 to 52 % of the time; without the rule it happened 28 to 42 % anyway (arXiv 2612.12229) |
| A loop with a reader | 22.9 to 38.4 % solved, for about 10 times the tokens, with a small model (2607.06065) |
| Steps, over 21,120 runs | A usual plan helped. More early steps could make it worse, and a poor plan was worse than none (2604.12147) |
| "Write the test first", only asked | Broken tests rose from 6.1 to 9.9 %. Naming the tests that matter: 1.8 % (2603.17973) |
| One project's own record of two readers | In 3 of 5 changes at least one finding that stops it. Five is a small number |

**When not to use it:** questions, where nothing is changed; documents; changes under 20 lines.

**How Nova notices:** the reader found nothing in the last few pieces and the time more than doubled. Then it offers once
to leave small changes out. The drawing shows this after "Try it".

## What Nova can hold, by agent

Read in `crates/nova-agents/src` at `origin/naid/0.0.11-join`, b066f9c604. Not tried with the real programs.

**Held for all seven, because Nova does it itself:** which step comes next and who does it; the check, run by Nova;
back to Build, three times at most; that the files of the check were not changed; waiting for your yes; the record.

**"Only look" depends on the agent:**

| Agent | Held by | Where | The hole in it |
|---|---|---|---|
| Claude Code | `dontAsk`, and Edit, Write, NotebookEdit taken away | claude.rs 257, 268 | A command that the person allowed for good still runs |
| Codex | Read-only sandbox of the system | codex.rs 287 | None found |
| Grok Build | `dontAsk`, Edit and Bash denied | acp.rs 61 | No commands at all, not even reading ones |
| OMP | Tools that change are denied, the rest asks and Nova says no | omp.rs 210, 429 | None found |
| Devin | Mode `ask`, and Nova checks that it is really set | acp.rs 300, 1130 | Rests on Devin's own list of tools |
| Antigravity | Nothing. "Its `plan` is a wish to its model" | acp.rs 299 | Gets a copy that is thrown away |
| OpenCode | Nothing. It takes it only from the person's own file | acp.rs 47 to 53 | Gets a copy that is thrown away |

A copy is weaker: an agent that writes to a full path outside the copy still reaches it. On a Mac the sandbox of the
system can close that, and the proof shows it with a pretend agent. Windows has no equal that was found.
Where Nova cannot hold it, the drawing says so in one line: "Antigravity cannot be kept from writing. It gets a copy."

**Only asked, for all:** how it writes and names things, whether a plan is good, whether a reader is careful, what a page
or a service does with a press.

**Already in Nova:** rights per session (health.rs 152), helpers get no more than who started them (170), a new start of
the program when rights change (turn.rs 1925 to 1951), a deciding command after every turn (goals.rs), steps with who,
copy and done-when (nova-model/src/plans.rs). **Missing:** rights per step, and going back after a failed step.

## How OMP does it

Source read at 70577af, 21 December 2026.

- **Held:** an extension can block any tool call, and a handler that breaks or takes over 30 seconds blocks too
  (runner.ts 2826 to 2832). It also holds for helpers. The end of a session can be refused, but not that of a helper.
- **Thrown away:** `omp --profile <name>` has its own settings, sign-ins and sessions in one folder.
- **Cannot be held by a plugin:** other agents; what a shell command does inside, except by reading its text. Its rules
  lie where the agent can write (this last one is concluded, not tried).
- **The post on X was not found.** Nearest in public: `omp-dispatch` and `slicefsm-omp`.

## Who else

| Program | Steps | Who holds them | One's own | Complaints |
|---|---|---|---|---|
| Claude Code | Plan, helpers, workflows, `/goal` | Order of a workflow and hooks: held. Plan: the shell can still write | A file, or a saved workflow | Plan wrote files; a broken hook lets the call through |
| Factory | Normal, Spec, Mission, now Workstreams | Blocks, sandbox, lists of tools: held. Order: the model decides | A file | Little found |
| Devin | Normal, Plan, Ask | Plan and Ask have no tool that writes: held. Playbooks: asked | A skill | Hooks at the end can loop |
| Codex | `/plan`, `/goal`, `/review` | Sandbox: held. Plan: asked | A file, without a sandbox of its own | Plan changed files |
| T3 Code | Plan, workflows (off by default) | Order and questions: held | One writes TypeScript | Early faults |
| Tern | None of its own | Shows those of the agents in it | Not found | Not looked for |

More, with OMP's plugins, Kiro and Spec Kit, and all links: `notes/others.md`.

## Trying, sharing, being stuck

- **Trying:** Nova does past pieces again in a copy, from where they began. "Before" is the run that is already on
  record, so only one side costs tokens. It is one run each, and nobody is there to say yes, so yes is assumed.
- **Sharing:** it is on all your own computers by itself (decision 27). For somebody else there is "Copy", as text. If a
  computer or an agent is missing, it says so and offers to do that step here.
- **Stuck:** after three failed rounds the session gets its sign in the list and one question stands over the box: another
  agent, three more times, or stop. A notice of the system comes only when Nova is not in front (decision 48).

## The proof

`cd proof && node try.mjs`: pretend agents, no accounts, nothing of Nova. 15 hold, 0 do not. Two controls: with nothing to
hold it the rude agent does write, and with the stopping of leftover commands taken out that test fails.

What it taught, for whoever builds this:

- A command that a step left running writes in the next one. The whole group has to be stopped.
- An agent can pass a check by changing the check. Its files have to be compared.
- Nothing changed is not done.
- "Only look" also stops commands that only write a cache, so some checks cannot run in it.

## Not solved

- Nothing was tried with the real programs. The table by agent is from reading the code and the public pages.
- Antigravity and OpenCode outside their copy, and all of this on Windows.
- Whether Nova reads a sentence right. The drawing looks for words; the real thing needs a model or a list to choose from.
- Two runs say little. The numbers under "Try it" are made up, and one run can go better or worse by chance.
- Decision 3 wants nothing about permissions in the box. The line shows "Only looks" near it when a step is pressed.
- Changing rights starts the program anew, which costs a moment at every step.

## Build and check

    cd src
    node build.mjs                                      # writes ../ways.html; NOVA=<checkout> for signs and letters
    PLAYWRIGHT=<folder of playwright-core> node check.cjs   # presses everything, two pages: 538 good, 0 bad
    PLAYWRIGHT=<folder of playwright-core> node shoot.cjs   # pictures/ and overview.png

`check.cjs` looks at every state at three widths in three looks for cut or overlapping words, things outside, faint words
and buttons without a name, and is itself tried with planted faults.
