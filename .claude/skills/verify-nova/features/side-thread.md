# Side threads and the right panel

When a run splits its work, Nova starts side threads under it. The person's message carries a replies card (the newest
side thread, its count and state); clicking it opens that side thread in the right panel beside the chat, with its
own steps, answer and chat box, while the main chat stays on the left.

## Sub-features

- `st-delegate` the run's steps say "Delegated to Claude Code <title>" while the side threads start.
- `st-card` once the parent's turn ends, a replies card sits under the message (`replies-<ix>`); hovering shows its
  last reply and Open thread.
- `st-panel` a click opens the side thread in the right panel (`thread-panel-replies`), titled with the parent's
  name, with its own chat box ("Message Pricing check").
- `st-info` the thread's info card (folder, Usage, Context) stays at the top right of the chat column.

## How to get to it (user POV)

- New, a message that makes the agent split the work; then the replies card under the person's message.
- A stored thread's sidebar row (the parent), then the same card.

## Driving it with verify-nova

Preconditions:

- `connect claude` (seed). The fake delegates "Pricing check" (6 steps, about 10 s) and "Launch docs" (40 steps) through
  Nova's harness when the person's own message contains "two threads".

- **Delegate.** `click nav-slot-0`, `key escape`, `click composer-new-box`, `type split the launch review into two
  threads`, `send`, `wait 4000`, `shot`. "Waiting on a sub-thread" with two Delegated rows.
- **Card.** `wait replies-0`, `shot`. Under the message: Pricing check, 1 reply, Working.
- **Panel.** `click replies-0`, `wait thread-panel-replies`, `shot` light and dark. The right panel shows Pricing check's
  task, "Worked for 10s, 6 commands" and its answer.
- **Store.** Thread 1 (parent) `done`; threads 2 `Pricing check` (`done`) and 3 `Launch docs` (`running`) with
  `parent_id` 1.
- **Whole journey.** `run .claude/skills/verify-nova/scripts/side-thread.txt --run st-1`: exit 0, four shots.

## Gotchas

- `replies-<ix>` and `session-line-<ix>` carry the item's index; `replies-0` is the person's first message. The
  coding-thread page draws no `sessions-chip` (that is the channel page's), so do not wait for it here.
- Clicking while the parent's turn is still running lands on rows that are redrawn when the turn ends: wait for
  `replies-0`, which is drawn only after.
- The click leaves the pointer over the card, so its hover card shows in the panel shots.
- Launch docs runs about 60 s more; cleanup stops it with the app.
