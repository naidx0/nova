# Trace

The Trace tab of the workbench (also a full view: the button beside Docs, Esc to leave) shows what the agents of a chat
wrote and how each piece was checked. On top is the run graph; under it, one row per document: every file an agent
edited or wrote and every page or artifact it published, in this chat and in the side threads it started. Shapes and
commands: docs/CORE-API.md "Trace". Code: `crates/core/src/proof.rs` (the rules, pure), `proofdb.rs` (the store),
`crates/seq-shell/src/trace.rs` (the commands), `app/ui/src/canvas/TraceTab.tsx` (the page).

## The model

A claim, the evidence Sequence itself saw for it, and a verdict that never says more than the evidence does (the
proof record of RESEARCH-pdd.md sections 10 and 11, in the research checkout). Nothing an agent says is evidence.

- **Evidence** comes from the agent's own stream, as this app received it: each tool step's exit code (where the stream
  states one), the SHA-256 of its whole output, how long it took, the lines an edit changed, each saved version of a
  page. A command's output is also kept on this machine, with the computer's folders hidden and secrets removed, capped
  at 16 KiB, with its own hash. Gate runs (commands Sequence runs itself on push or merge) count as evidence too.
- **Base and head.** A command that ran before a document's first change is the base; one after its last change is the
  head. The same check failing at base and passing at head is the negative control: it shows the check can fail.
- **Claims** Sequence makes for every document: every change was recorded; each check that ran after the last change
  passes (or fixes, when it failed before); no test was weakened (no test file lost an assertion); and, when no check
  ran at all, that one did, which stays unverified. Then each sentence of the agent's reply that claims a check passed
  ("All tests pass") is held against the checks Sequence saw.
- **Verdicts.** Verified, failed (the evidence disagrees) or unverified (no evidence, or evidence that could not have
  failed: `true`, `echo`, `exit 0`, `cmd || true`). A document is verified only when every claim is; one failed claim
  fails it; no claims is not a pass.

## Tiers

| Tier | Means | Shown |
|---|---|---|
| Observed | the agent ran it or changed it, and Sequence saw it in the stream | the first mark of the badge |
| Checked | Sequence ran the check itself (a gate run) | the second mark, and a Checked chip on the step |
| Formal | a formal checker accepted a spec (Verus, Rocq) | reserved: the third mark is always dashed |

The badge says the number: Verified 6/6, Unverified 1/2, Failed 1 of 4. A teammate's own agent runs on their machine:
its documents show from the stream with "Not checked here", never with a verdict.

## What each link opens

| Link | Opens |
|---|---|
| a row | its trace: the claims with how each was verified, then the steps in order |
| Output | the kept copy of the command's output; Check hashes it in the page and compares it with the stored hash |
| sha256 | copies the whole hash |
| Diff | the file in Files, opened at its change |
| Step | the call's row in the chat it ran in (folded steps open), marked for a moment |
| Open, Open page | the page or artifact in the pane |
| Open in Files, Open thread | the document's changes; the side thread it was written in |

## What it cannot prove

- That a check is good. A test that tests nothing passes; the trace only shows that a check ran, what it returned, and
  whether it could have failed. The weakened-test rule reads assertion lines; a weakening it does not recognise passes.
- That the agent ran the check on the code you have now. Base and head are positions in the chat, not commits; a gate
  run names its commit, an agent's command does not.
- Exit codes Claude Code does not print. A zero exit is read from a result that is no error, not interrupted and not
  reinterpreted; Codex states its codes; ACP agents state none, so their checks stay unverified.
- Documents an agent changed without saying which file (Codex file changes, ACP edits today): they do not appear.
- Anything before this version: older steps have no exit codes or hashes and show unverified.
- Correctness in a formal sense. There is no formal tier yet. The badge trusts git, the shell, the project's own
  commands and this app's checker.
