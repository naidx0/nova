# The native window: look and structure

One window, one engine process. The window draws; the engine (`seq-bridge`) does the work and keeps running without it.

## Look

Quiet like a chat app, dense like a developer tool. Show little at rest and answer on hover, click or a key.

| Rule | Value |
|---|---|
| Surfaces | Flat: `#000` window, `#0d0d0d` pane, `#171717`, `#1f1f1f`, `#2c2c2c`. No gradients, glass, borders or tint. Only menus cast a shadow |
| Text | `#ededed`, `#a0a0a0`, `#7b7b7b` |
| Colour | Only inside code and diffs: `#7fcf9f` added, `#e98f92` removed |
| Type | App 13/20, chat 14/22, code 12/20, notes 12/16. Hanken Grotesk and Spline Sans Mono. Weights 400 and 500 |
| Grid | 4 px. Rows 28, pane bar 36, tab strip 40, chat box 44 |
| Edges | Text in one pane starts on one left edge. A child sits 8 px in from its parent, once |
| Lines | None. Space separates; a gap between panes is 4 px of the window showing through |
| Rows | One line, cut with an ellipsis. A second line belongs to a card or a hover, never to a list |
| Working | A light passes through the words. While a turn runs, one light also travels round the chat box. No spinners, no coloured dots |
| Motion | 120 to 340 ms, `cubic-bezier(.22,.9,.24,1)`. Hover in is instant, hover out is 150 ms. Obey reduced motion |
| Text arriving | Word by word, sharpening from a 4 px blur in 280 ms |

## Parts

- **Left:** the space, New session, projects with their branch, sessions one step in, Settled at the end. A question for the person is a small card at the bottom left, never in the middle.
- **Top:** tabs that close, `+`, and one button that opens something beside. A tab is a workspace: one main pane and up to two stacked beside it, with gaps that drag.
- **Pane bar:** what it is, where it is, what changed.
- **Chat:** each thought is open while it happens, becomes one line when it ends, and all of them fold into "Worked for 48s" above the answer.
- **Chat box:** one line. The plan and the agents are built into its top and open upwards. When a turn ends the same strip offers what changed and the next step.
- **New tab:** what can be opened, recent sessions, and the chat box at the bottom with engine, computer and how to run.

Keys: Ctrl+T new tab, Ctrl+W close, Ctrl+Tab switch, Ctrl+K search, Ctrl+\ beside, Escape back. Command replaces Ctrl on a Mac.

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
