# The native window: look and structure

One window, one engine process. The window draws; the engine (`seq-bridge`) does the work and keeps running without it.

## Look

Quiet like a chat app, dense like a developer tool. Every mark on screen is a fact about the work: how fast, what kind, how far,
what it cost. Nothing is shown twice, and nothing is there for decoration.

| Rule | Value |
|---|---|
| Surfaces | `#000` window and panes, `#0e0e0e` popup, `#161616` selected and own messages, `#242424` buttons. Always solid: no gradients, glass, shadows, dimming or see-through, and a popup is solid from its first frame |
| Text | `#ededed`, `#a0a0a0`, `#7b7b7b` |
| Colour | Only on small marks and in diffs, one meaning each: thinking `#b7a3ff`, reading `#6cb6ff`, changing `#f0c04a`, running `#56d1bf`, needs you `#ff9a3d`, done and added `#7fcf9f`, removed `#e98f92`. Words stay grey or white |
| Type | App 13/20, chat 14/22, code 12/20, notes 12/16. Hanken Grotesk and Spline Sans Mono. Weights 400 and 500 |
| Grid | 4 px. Rows 28, pane bar 36, tab strip 40, chat box 46 |
| Edges | Text in one pane starts on one left edge. A child sits 8 px in from its parent, once |
| Lines | One `#1e1e1e` outline round a pane, `#2a2a2a` round a popup, `#333` round the chat box. Never a line inside them, except the one above an opened plan or trace; never two side by side |
| Rows | One line, cut with an ellipsis. A second line belongs to a card or a hover, never to a list |
| Working | A six dot braille mark that turns, in the colour of the work. Light passes through words in one place only: the live line in the chat |
| Motion | 120 to 340 ms, `cubic-bezier(.22,.9,.24,1)`. Hover in is instant, hover out is 150 ms. Obey reduced motion |
| Text arriving | Word by word, readable at once: from 35% and a 1.5 px blur to sharp in 160 ms |

## Parts

- **Left:** the space, New session, projects with their branch, sessions one step in with one mark at the right, Settled at the end. A question for the person is a small card at the bottom left, never in the middle, and gone while that session is in front of them: one question shows in one place. Pointing at a session tells more; a click hides that until another session is pointed at.
- **Top:** tabs that close, `+`, and one button that opens something beside. A tab is a workspace: one main pane and up to two stacked beside it, with gaps that drag.
- **Pane bar:** what it is, where it is, what changed.
- **Chat:** each thought is open while it happens, becomes one line when it ends, and all of them fold into "Worked for 48s" above the answer. A chat at its last line stays there when anything below it opens.
- **Above the chat box:** one row, left to right: the live graph, the time, the call it is making now, the plan as one tick per step, one mark per agent. Each part opens upwards; in the open plan the step being done carries the live mark. When a turn ends the row offers what changed and the next step; when a session asks, the question and its answers are in this row.
- **Live graph:** 20 by 4 braille dots, about four seconds. Height is how fast words or output come back, colour is the kind of work, one lit row means a call is running and has said nothing yet, dark means nothing is running. After a turn it shows the whole turn.
- **Steps:** the graph opens the trace: every call with its time, kind, target, result and how long it took, then tokens and cost. What the engine does not know stays empty; a number is never made up. Times count from the start of the turn and only go up.
- **Chat box:** one line in an outline. Its top edge is the model's memory: lit up to the share in use, the number riding at the end of the light, the limit at the right. Click it for what fills it. The model's effort is four bars beside its name.
- **Hands:** a tab, a session or a pane bar can be picked up. Tabs swap as they pass; a session drops on the strip as a tab or on a pane as a split; a pane dropped on a pane swaps. The landing place is shown solid, with one word in its top corner, clear of what is being held. Places are measured where things rest, never while they slide, and the click after a drop always counts. Drag or scroll the effort bars. Hold Stop to stop every agent too.
- **Terminal:** the shell of the session's computer in the session's folder, in a pane like any other, on black, with the colours of work as its sixteen. It keeps its last 10,000 lines. Hiding the side leaves it running, nothing takes its place by itself, and one that ended stays to be read until another is opened.
- **Trouble:** what went wrong with a request stands in the chat in grey words with a small red mark, and offers to go on when that would help. What went wrong with the window stands in a row of its own under the panes, never over them.
- **New tab:** the plain mark, what can be opened, recent sessions, and the chat box at the bottom with engine, computer and how to run.

Keys: Ctrl+T new tab, Ctrl+W close, Ctrl+Tab switch, Ctrl+K search, Ctrl+\ beside, Escape back. Command replaces Ctrl on a Mac. In a terminal
Ctrl belongs to the shell, so there the same keys take Shift as well (Ctrl+Tab stays). Ctrl+C copies what is selected and stops
the program otherwise, Ctrl+V pastes, and a right click does the one that fits.

## Structure

```
crates/nova-model   what the window shows and what it can ask for; no window, no network, no dependencies
crates/nova-link    starts or joins the engine and turns its messages into the model; no window
app                 the window: state (tabs, panes, menus) as plain data, views that draw it
```

The first two are ordinary members of the stable workspace. `app` is a workspace of its own on a pinned nightly.

- `model::Event` comes in, `model::Act` goes out. Nothing else crosses.
- The window never waits: acts are sent and forgotten, the answer is an event.
- Only what changed is redrawn. A long chat keeps a bounded number of blocks alive.
- The engine's contract is `docs/CORE-API.md`. The link reads it; the window does not know it exists.

Budgets, release build, one window: 1 s to first text, 120 MB working set, under 0.2% of one core when nothing moves, 8 ms for the slowest usual frame.
