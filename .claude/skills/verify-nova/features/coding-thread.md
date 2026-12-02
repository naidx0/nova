# Coding thread

A person opens a chat with an agent, types what they want, sends it, watches the agent work, and reads its answer in
the chat; the sidebar shows the chat working while the turn runs, and the turn is kept in the chat store.

## Sub-features

- `ct-compose` types into the focused composer; the send button turns ready.
- `ct-send` sends with Enter; the message shows as the person's bubble at once.
- `ct-live` shows the turn running (the sidebar's working line, the composer's stop button) until it ends.
- `ct-answer` shows the agent's answer under the message, and keeps both in the store.
- `ct-context` shows how full the agent's context is (the composer's ring, the Details pane's Context block).

## How to get to it (user POV)

- A Pilot's DM: the Pilot's row in the sidebar (`open dm:<pilot id>`); a new Pilot's DM opens with the composer focused.
- New thread in the sidebar (`open new`), then a project folder and an agent in the composer.
- A channel with a Pilot in it (`open channel:<key>`), where the Pilot answers in the channel.

## Driving it with verify-nova

Preconditions:

- `connect claude` and `pilot Ada` (seed): a signed-in Claude account and one Pilot, whose DM opens focused.
- The fakes answer with the helper's neutral reply, or with `FAKE_SHOT` once the fakes have shot mode.

- **Open the DM.** `pilot Ada` opens it; `wait 1500`; `shot 01-dm-empty-light`. The DM's hero and an empty composer.
- **Compose.** `type Make the header stay put when the page scrolls`, `wait 300`, `shot 02-typed-light`. The words are
  in the composer and its send button is ready.
- **Send.** `send`, `wait 300`, `shot 03-sent-light`. The message is a bubble on the right and the answer is
  streaming in; the Pilot's sidebar row reads Working, the sidebar's foot says 1 working, and the send button is Stop.
- **Answer.** `wait 9000`, `shot 04-reply-light`, `theme dark`, `wait 300`, `shot 05-reply-dark`. The answer sits under
  the message, in both themes.
- **Store.** After `wait`, `evidence/store.json` has the DM's thread with a `user` message whose body is the typed text
  and an `agent` `text` message with the answer, then `done` and an `exit` with code 0; the thread's status is `done`.
- **Whole journey.** `run .claude/skills/verify-nova/scripts/coding-thread.txt --run ct-1 --env FAKE_REPLY_MS=400`:
  exit 0, five shots, `store.json` as above.

## Gotchas

- A fresh profile follows the computer's light or dark appearance: set `theme light` before the first shot.
- The fakes answer in about a second, so without `--env FAKE_REPLY_MS=400` (the fixed reply streamed two words every
  400 ms) the shot 300 ms after `send` already shows the whole answer and the running state is never captured.
- A Pilot's DM draws no run receipt, so there is no handle that marks the end of a turn: the script waits 9 s, then the
  store proves the answer landed. Raise the wait on a slow machine rather than shooting mid-stream.
- Without shot mode in the fakes and without `--reply`/the helper's default reply, the answer is the fake's echo of
  the whole prompt with its config folder: never cite such a shot.
- The composer's handles carry the chat's key (`composer-<key>-send`, `composer-<key>-context-ring`); a new DM's key
  is not known before the run, so drive the composer with `type` and `send` (it has focus) and find the key in a shot
  or `store.json` before clicking its parts.
- A turn that edits a file ends on the project's tests; Nova then asks the agent to run them, and that second answer
  stands in the shot instead of the first.
- `ct-context` needs a context size from the agent; the fakes report one with `FAKE_SHOT` (and
  `FAKE_CONTEXT_TOKENS=<n>`) once shot mode is in the checkout. Until then the ring and the Context block show no use.
