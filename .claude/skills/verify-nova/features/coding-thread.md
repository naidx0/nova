# Coding thread

A person opens a chat with an agent, types what they want, sends it, watches the agent work, and reads its answer in
the chat; the sidebar shows the chat working while the turn runs, and the turn is kept in the chat store.

## Sub-features

- `ct-compose` types into the focused composer; the send button turns ready.
- `ct-send` sends with Enter; the message shows as the person's bubble at once.
- `ct-live` shows the turn running (the sidebar's working line, the composer's stop button) until it ends.
- `ct-answer` shows the agent's answer under the message, and keeps both in the store.
- `ct-stream` grows a Claude reply under the message as its words arrive, every word once.
- `ct-context` shows how full the agent's context is (the composer's ring, the Details pane's Context block).

## How to get to it (user POV)

- A Pilot's DM: the Pilot's row in the sidebar (`open dm:<pilot id>`); a new Pilot's DM opens with the composer focused.
- New thread in the sidebar (`open new`), then a project folder and an agent in the composer.
- A channel with a Pilot in it (`open channel:<key>`), where the Pilot answers in the channel.

## Driving it with verify-nova

Preconditions:

- `connect claude` and `pilot Ada` (seed): a signed-in Claude account and one Pilot, whose DM opens focused.
- The fakes answer in shot mode (`FAKE_SHOT`, `tests/fixtures/fake-bins/fake_shot.py`): this ask gets an edit to
  `Header.css`, `npm test`, then "Header now stays put on scroll."

- **Open the DM.** `pilot Ada` opens it; `wait 1500`; `shot 01-dm-empty-light`. The DM's hero and an empty composer.
- **Compose.** `type Make the header stay put when the page scrolls`, `wait 300`, `shot 02-typed-light`. The words are
  in the composer and its send button is ready.
- **Send.** `send`, `wait 300`, `shot 03-sent-light`. The message is a bubble on the right and the answer is
  streaming in; the Pilot's sidebar row reads Working, the sidebar's foot says 1 working, and the send button is Stop.
- **Answer.** `wait 9000`, `shot 04-reply-light`, `theme dark`, `wait 300`, `shot 05-reply-dark`. "Worked for 1s, 1
  edit, 1 command" and the answer under the message, in both themes.
- **Stream (`ct-stream`).** `run .claude/skills/verify-nova/scripts/stream-reply.txt --run cs-1 --reply
  .claude/skills/verify-nova/fixtures/stream-reply.txt --env FAKE_REPLY_MS=150`: 2.5 s after `send` the shots show the
  reply's first sentences growing under the message, light and dark; the settled shots show it whole, once. Claude's
  line in `evidence/spawns.jsonl` names `--include-partial-messages`, and `store.json` has the reply as one `agent`
  `text` message equal to the file.
- **Store.** After `wait`, `evidence/store.json` has the DM's thread with a `user` message whose body is the typed text
  and `step` rows (the edit and `npm test`), an `agent` `text` message with the answer, then `done`; the thread's status is
  `done` and its `project` is the default folder inside the run's world (`home/Documents/Agent Work`).
- **Whole journey.** `run .claude/skills/verify-nova/scripts/coding-thread.txt --run ct-1`: exit 0, five shots,
  `store.json` as above.

## Gotchas

- A fresh profile follows the computer's light or dark appearance: set `theme light` before the first shot.
- Shot mode answers at once, so the shot 300 ms after `send` already shows the answer. To catch the running state,
  launch with `--reply <file> --env FAKE_REPLY_MS=400`: that file's words stream two at a time, 400 ms apart.
- A Pilot's DM draws no run receipt, so there is no handle that marks the end of a turn: the script waits 9 s, then the
  store proves the answer landed. Raise the wait on a slow machine rather than shooting mid-stream.
- The composer's handles carry the chat's key (`composer-<key>-send`, `composer-<key>-context-ring`); a new DM's key
  is not known before the run, so drive the composer with `type` and `send` (it has focus) and find the key in a shot
  or `store.json` before clicking its parts.
- A turn that edits a file ends on the project's tests; Nova then asks the agent to run them, and that second answer
  stands in the shot instead of the first.
- `ct-context`: shot mode reports 24,000 of 200,000 tokens (`FAKE_CONTEXT_TOKENS=<n>` changes it); a Pilot's DM shows
  it in Details, a coding thread in its info card.
