# UI and UX rules (every lane that draws a pixel)

> **Brand layer:** `docs/brand/concepts/good-company/` (Good Company, adopted Nov 19 2026) is the brand and
> UI source of truth. Where this page and that book disagree on anything (colour, type, size, space, shape,
> components, Pilots, the logo or the voice), the book wins; owner-directed changes are recorded back into it.

The one page a builder reads before touching UI. It records the UI pass decisions of 2026-11-13, measured against
grok.com and the Grok Bot thread (x.ai/bot) for look and threads, T3 Code for coding chats and HextaUI for interaction
details. Direction in one line: **xAI clean: hairlines, ink, small pills, less is more, the whole space used with no
dead areas.**

How to read it:
- Use kit tokens and roles, never raw numbers. Where this page names a value that the kit does not hold yet,
  copy the decision into the brand book or leave a TODO. Until then, use the current token.
- The Good Company brand book (`docs/brand/concepts/good-company/`) is the visual source of truth; where any other doc or
  skill disagrees with it or with this page, the brand book wins, then this page.

## 1. Ground, ink, colour
- Text uses the tokens `text1`, `text2`, `text3` only: one ink at Grok's 100 / 70 / 47 strengths, each held to AA
  (4.5:1) on every surface by the theme test. Never put alpha on `text1` for text.
- Cards sit on the page ground and are drawn by a hairline (`border_card`), with no fill and nothing filled inside them.
- Fills are allowed only on: the one ink primary button, the person's own message bubble, the selected nav row, the
  composer, the segmented track, the toggle track, tooltips, popover and menu surfaces, and the highlighted menu row
  (the neutral `hover` fill).
- `t.primary` is the sky accent despite its name. It marks focus-adjacent things, links and progress only. It never
  fills a button, a selected chip, a step label or a tile.
- State colour (ok, warn, bad) appears only as a 6 px dot or a 12-14 px glyph, plus diff counts (`+a` in ok, `-d` in
  bad). Never a tinted background, never a coloured sentence.
- Both themes, always.

## 2. Type
- Inter for UI; mono (`Role::MONO`, `Role::CODE`) only for machine text: commands, paths, ids, diffs.
- Current roles: `Role::MESSAGE` 15/400 for chat prose, `Role::BODY` 14/400, `Role::NAME` 14/500 for titles in rows,
  `Role::SECONDARY` 13/400, `Role::META` 12/400 for meta and labels under marks. Never `Role { size: N }` (the
  type-size guard refuses it).
- Rows, page titles and hero type follow the brand book's type table through kit roles.
- Numbers that change (times, counts, money, sizes, percentages) use `figures()`: Inter with tabular figures.
- Copy: one plain sentence that says what happens next. No "Error:", no jargon, no ids in prose (raw codes go to a
  tooltip or Copy). An unknown failure reads "{Service} couldn't finish. Try again." No middle dot characters.

## 3. Space and size
- 4 px grid on the `sp_*` steps (which include 2 px half-steps). No hand-set heights or paddings in scenes (the
  scene-size guard).
- Reading content sits in `CONTENT_COLUMN` (880, Nov 25 walk; was 720): `min(880, pane - 2 * gutter)`, so it grows with the pane to that, centred, top-aligned. It holds chat,
  DMs, groups, home, automations, waiting and usage; the composer shares it. Boards, settings detail and tables fill the
  pane.
- Rows: 40 for sidebar and nav, 44 for settings rows (padding 8/16) with hairline dividers between them.
- Controls: 28 for row actions (both actions in a thread approval row included), 32 for an area's primary.
- Radii come from the brand book through kit radius tokens. Full round only for the composer, avatars and dots. A
  nested radius is the outer radius minus the inset.
- Settings cards: section title outside the card (`Role::SECONDARY`-sized, text2, 12 px left inset, 6 above the card),
  20 between sections. Read-only values are plain text1, right-aligned. A footnote under a card is text2 with no card.
- Settings rows: label left. Inputs and selects sit in one right column, `SETTING_CONTROL_W` (240), ending at the row
  padding; toggles, buttons and read-only values hug the right edge. Long values drop to a full-width field under the
  label.
- No dead areas: an empty region shows the next useful action or the live preview, never a void.

## 4. Controls
- **At most one filled primary per area** (page header, dialog, card footer, onboarding step). It is ink: a `text1`
  fill with a `bg` label. Everything else is an outline button or a ghost, drawn with the kit's button tokens.
- Disabled: the kit's 40% (`Button::disabled`), the ink primary included. Never a washed accent.
- Toggle (`ToggleGeometry::SCREEN`): 34x20, 16 px knob. On = `toggle_on` (ink track) with the `toggle_on_knob` (ground)
  knob. Off = `toggle_off`, the lowest ink alpha that holds 1.5:1 on page and card (light 19%, dark 15%; Grok's 8%
  disappears on our grounds), with `toggle_off_knob`. Track colour and alpha cross-fade together (`track_colour`).
- Status: `StatusMark` (6 px dot or 12 px glyph, `Role::META` text2 label, no fill, no border). Notices: `NoticeRow`
  (hairline row, 14 px glyph, one wrapping text1 sentence, at most one quiet small action).
- Errors: one mapper in `native/data` turns a raw code into one sentence plus one action; the kit's `ErrorLine` shows it, with the raw code in a tooltip or Copy.
- Inputs: radius 8, hairline, values left-aligned. The composer is the only pill field.
- Segmented: two looks, named by the call. `Segmented::view` (switch a view, pick a value) is the neutral track, 30
  high, padding 2, a 27 ground-colour thumb that slides on `ease::SELECT`. `Segmented::filter` (narrow a list) is a
  row of chips. Never an underline tab or a tint pill; the kit test `every_view_switch_in_native_draws_the_track`
  holds every caller to one of the two.
- Focus: the kit's `KeyRing` band on every control (neutral text1 at 80%, 2 px outside). Never a shadow ring (guard
  `no_shadow_ring`), never sky or deep sky.
- Hairline: one device pixel, `hair(0.5)` with a border token, drawn inside the bounds with no layout shift. Never
  `hair(1.0)`.
- Hit areas may be larger than the drawn control; the drawn control never grows to fake a hit area.

## 5. Overlays
- Shadows only on floating layers (menus, popovers, toasts, dialogs). Everything else is a hairline.
- Menus and popovers: opaque surface, padding 4, rows 32, the highlighted row is the neutral `hover` fill, height
  capped to the window with inner scroll, close on Esc and outside click. No floating Close pill.
- Command palette: input row 44 with a hairline under it, items 36, shortcut chips 20 tall.
- Dialogs: a 28 px ghost x at 12/12 from the header's top right, plus Cancel when the dialog holds a form.
- Tooltips: ink fill (text1, `bg` text), `Role::META`, the kit tooltip radius, 300 ms delay.
- Toasts: 360 wide, stacked with a 10 px peek, dwell from reading time (2 s plus 240 ms a word, 15 s cap).

## 6. Threads, Pilots, coding chats
- The agent's reply has no bubble: plain `Role::MESSAGE` prose in the column. Only the person's own message is a bubble
  (radius 16, padding 8/12, at most 80% of the column wide, right; `BUBBLE_MAX`). Channels are flat rows.
- A finished turn folds its tool rows into one line: "Worked for 2m 14s" with a chevron. The summary ranks commands and
  edits before reads, names at most two kinds, then "+N more".
- Thinking is one row: "Thinking" (shimmer only while live), then "Thought" with a chevron.
- Approvals are an inline card in the thread, never a modal: title `Role::NAME`, the exact command in a mono block
  (radius 8, hairline), the reason in `Role::SECONDARY` text2, then one row of 32-high pills: Approve (ink primary),
  Always allow where a rule is kept, Decline last (60:40:40, or 60/40 for two). A subagent's ask shows in its
  parent, labelled with the subagent's name.
- Each turn that changed files ends with a hairline card: "N files +a -d", a file tree, Open diff (right pane, this
  turn's changes only).
- Messages sent while a Pilot works are queued as dashed hairline rows at the thread end (Send now, edit, remove).
- Day divider: centred, `Role::META` text3.
- Sidebar thread rows: 40 tall; a status word replaces the age ("Needs you" with an amber dot, "Done" plain); a one-line
  `Role::SECONDARY` text3 preview only where there is room.
- Cost and tokens never appear in a thread; they live on Usage. The one exception is how full the context is: a share
  on the ring under a coding thread's box, its token count only in the menu a press opens (DECISIONS, Nov 26).

## 7. Motion
- Use the `nova_kit::motion` tokens only; raw durations and curves are refused by the duration guard.
- Every state change moves; nothing moves at rest. No continuously repainting animation on an idle screen.
- Enter: `ease::INSERT` or `ease::POP_IN` on `Curve::Soft`. Agent messages keep `spring::ARRIVE`.
- Panels and drawers: `Curve::Drawer` (.32,.72,0,1), at most 200 ms.
- Press: `ease::PRESS` (100 ms); the press moves 1 px down and scales to .97.
- New items appear where they will live (a new Pilot grows into its sidebar row, a provider pops into the usage
  corner); never fade in somewhere and jump.
- Reduce motion: colour and opacity only, no movement, the same end state.

## 8. Onboarding (side by side)
- Left half: the choice (one question, its options, one ink primary, Back and Skip as ghosts). Right half: a live
  skeleton of the real app that builds itself from the choices: picking a provider pops its mark into the usage corner;
  making the first Pilot grows its row under Direct in the sidebar and fills its DM header; connecting a device adds
  it to the device list.
- The right side uses real kit pieces in a skeleton state (hairline blocks for text not yet chosen), not a screenshot.
  It never shows data the person did not choose.
- Each choice animates on the right with an enter token (at most 200 ms), at the place it will live in the app.
- The last step's Continue morphs the preview into the real first screen.

## 9. Done means looked at
- Shoot every touched scene light and dark: `cargo build -p sequence --features shot`, then
  `sequence --scene <id> --theme light|dark --shot <png>`. Open the PNGs and compare
  against this page. A test that checks bounds does not prove a screen looks right.
- Log any ugly thing outside your ticket in the orchestrator's UI-pass list (`~/dev/lanes/ui-pass.md`) with a
  direction; do not stall a functional PR on it.

## 10. Token changes

The token batches formerly tracked here have landed or been superseded by the Good Company tokens. See git history and `docs/brand/concepts/good-company/tokens.json`.
