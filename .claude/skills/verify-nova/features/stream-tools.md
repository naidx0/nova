# Streaming run with many tool calls

A coding run that calls the same tool many times streams each call as it happens: the run line counts up ("Ran 5
commands") with each command listed under it, the sidebar says the Pilot is Working and the foot says 1 working.
When it ends the run folds to one line ("Worked for 46s, 30 commands") above the answer. The app stays open
throughout.

## Sub-features

- `sr-live` while streaming: "Working for <n>s", a "Ran <n> commands" group with one mono row per command.
- `sr-sidebar` the Pilot's row reads Working and the sidebar foot "1 working" until the run ends.
- `sr-fold` the finished run is one line with its duration and count, then the answer.
- `sr-alive` the app survives the whole stream (about 45 s of events).

## How to get to it (user POV)

- A coding thread with a Pilot (the sidebar's Threads), its chat box.

## Driving it with verify-nova

Preconditions:

- `connect claude`, `pilot Ada`, `coding ada Price audit` (seed): a coding thread in the world's `code/` folder, opened
  with its chat box focused.
- The fake's `SLOWSTEP <n>` in the person's message makes n Bash calls 1.5 s apart, then answers.

- **Stream.** `type SLOWSTEP 30 check every docs page for prices`, `send`, `wait 6000`, `shot` light and dark.
- **Later.** `wait 20000`, `shot`: more rows, still working.
- **Done.** `wait 25000`, `shot` light and dark: "Worked for 46s, 30 commands" and the answer "Two prices differ...".
- **Store.** Thread `Price audit` `done`, 30 `step` rows with `grep -n price docs/page<k>.md` and `"status":"done"`.
- **Whole journey.** `run .claude/skills/verify-nova/scripts/stream-tools.txt --run sr-1 --timeout 300`: exit 0, five
  shots, and `wait` saw no crash.

## Gotchas

- The rows' handles carry the item index (`work-row-<ix>`, `step-row-<ix>-<k>`); prove the stream by shots and the store.
- A thread from New works too (`click nav-slot-0`, `key escape`, `click composer-new-box`); `coding` only makes the
  thread a Pilot's.
- Many calls at once with no pacing: lines `TOOL <Name> <json>` in one message (`key shift-enter` between lines).
