# Sessions

## Sub-features
A new one, more words, the answer alone, everything that happens, stop, the list with its states.

## How to get to it
In the window: "New chat", choose a folder and an agent, write. Without one: `nova new`, `nova say`, `nova follow`, `nova cancel`, `nova list`.

## Driving it with `nova-try.sh`
1. `nova new --agent pretend --name Receipt --follow "say Hello from the check"`: prints `Session <id>`, then the words, exit 0.
2. `nova list --json`: `"state":"done"`, `"line"` is the last thing that was said.
3. `nova say <id> --wait "say Second words"`: only the answer, exit 0.
4. `nova new --name Long --wait "$(printf 'say Begun\nsleep 30000\nsay Never')"` in the background. `list` says `works`. `cancel <id>` says `Stopped.`, the one that waited says `It was stopped.` and ends with 5, and "Never" is nowhere.

5. A fork: `speaks.py <data folder> do '{"fork":{"id":"<new uuid>","from":"<id>"}}'`, then `watch 2`: the row of the new one has `forked`, and in a git project `copy`. The row of the first one is the same as before. How it works: [docs/fork.md](../../../../docs/fork.md).

## Gotchas
- "This folder is in no project of Nova": only the person adds one. `start` did it for `$TRY/project`, and commands run in there.
- After a stop the list says `stopped` and not `done`. When it says anything else, that is a fault of kind 1.
- `nova list` shows only what this program began itself, so a fork that the person made is not in it. `watch` has it.
- As root, `speaks.py` is turned away: the engine runs as `nobody`, so run it with `setpriv --reuid nobody --regid nogroup --clear-groups`.
