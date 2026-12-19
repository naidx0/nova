# Design tokens

> Superseded. This page describes the retired native app's tokens. The app's tokens are `desktop/src/theme.css`,
> mirrored in `docs/brand/v2/tokens.json` and explained in `docs/brand/v2/BRAND.md`. The Good Company book it names
> below was removed.

A token is a value with a name: a colour, a text style, a gap, a corner, a duration. Every screen is drawn from the
same few, so a row in Settings and a row in a chat look like the same app. This page lists every token: its name, its
value, and what it is for.

The values on this page are checked against the code by `crates/seq-guards/tests/token_map.rs`. Change a token and
that test fails until this page says the same; add or remove one and it fails until the page has or loses its row.

## Which file wins

1. **The Rust is the source of truth for a value.** The app draws from it and the tests assert it. The files are in
   `native/kit/src`: `theme.rs` (colour, shadow), `typeface.rs` (type), `units.rs` (space, corners, layout) and
   `motion.rs` (durations, curves, springs).
2. **The Good Company `BRAND.md` (removed) said why**, and gives the rules a value alone cannot hold (sky
   means "needs you"; one filled button per area). The spacing, type, icon and motion guards read their lists from it.
3. **The Good Company `tokens.json` (removed) was the same values for tools outside the app** (the site, a
   design file). Where it differs from the Rust, the json is the one that is wrong; the known differences are at the
   end of this page. Its colours and text styles have none: the same test file reads `colour.core`, `colour.roles`
   and `type.product` against the code.

## How to use a token

```rust
use nova_kit::typeface::{label, Role};
use nova_kit::units::{radius, sp_4, u};
use nova_kit::ActiveTheme;

let t = cx.theme();
div().bg(t.fill).rounded(u(radius::CARD)).p(u(sp_4)).child(label("Ready", Role::NAME, t.text1))
```

- A colour is a field of the theme (`t.text2`), never a hex in a screen. No colour at all is
  `gpui::transparent_black()`.
- Text is a role (`Role::NAME`) passed to `label`, never a size and a weight set by hand. Machine text is
  `label(text, Role::MONO, colour)`, not `mono(text, 13., colour)`.
- A length goes through `u()`, which is a CSS pixel at the reference size. A gap is a step of the scale (`sp_4`).
- A corner is a `radius::` name.
- A move takes a row of `motion::ease` or `motion::spring`, never a duration or a curve of its own.

If the value you need has no name, that is a design question, not a reason for a literal: ask in the pull request.

## 1. Colour

`native/kit/src/theme.rs`. A role has one value in light and one in dark. An alpha value is written "at N%": it is
drawn over whatever is under it.

### Surfaces

<!-- check: theme -->
| Role | Light | Dark | What it's for |
|---|---|---|---|
| `bg` | `#ffffff` | `#141414` | The page: the ground of every pane. |
| `sidebar` | `#f7f7f7` | `#0e0e0e` | The sidebar, one step under the page. |
| `card` | `#ffffff` | `#141414` | The ground inside a group of rows. A group has no fill, so this is the page colour. |
| `raised` | `#ffffff` | `#1f1f1f` | What floats over the page: a menu, a popover, a toast. |
| `bubble` | `#f3f3f3` | `#1f1f1f` | A message bubble. No screen draws with it today; the thread has its own bubble ink (`dm_ink`). |
| `composer` | `#f3f3f3` | `#242424` | The grey of the pills and shelf buttons on the chat box. |
| `composer_box` | `#ffffff` | `#141414` | The chat box's own fill. |
| `fill` | `#f3f3f3` | `#1f1f1f` | The one grey: a grey card, a chip, a quiet button. |
| `fill_tray` | `#f3f3f3` | `#141414` | A shelf on the chat box: a notice, the goal and queue tray. |
| `selected` | `#eaeaea` | `#262626` | A selected row, a picked tile, selected text. |
| `selected_dm` | `#eaeaea` | `#262626` | The selected row in the sidebar. |
| `hover` | `#f3f3f3` | `#1f1f1f` | A row or a control under the pointer. |
| `hover_raised` | `#f3f3f3` | `#292929` | A row under the pointer on a raised surface (a menu, a popover). |
| `sidebar_hover` | `#ededed` | `#1f1f1f` | A sidebar row under the pointer. |
| `input_bg` | `#ffffff` | `#141414` | A text field's ground. |
| `secondary_bg` | `#ffffff` | `#141414` | The outline button's ground. |
| `segmented_track` | `#f3f3f3` | `#1f1f1f` | A segmented control's track. No screen draws with it today. |
| `segmented_track_card` | `#f3f3f3` | `#1f1f1f` | The same track inside a card. No screen draws with it today. |
| `segment_selected` | `#ffffff` | `#141414` | The chosen segment. No screen draws with it today. |
| `segment_border` | `#141414 at 14%` | `#ffffff at 12%` | The chosen segment's hairline. No screen draws with it today. |
| `pill` | `#eaeaea` | `#292929` | A grey pill: a pill tag, the chosen segment, a key hint. |
| `logo_tile` | `#141414` | `#292929` | A tile behind a logo. No screen draws with it today; logos float with no tile. |

### Lines

<!-- check: theme -->
| Role | Light | Dark | What it's for |
|---|---|---|---|
| `hairline` | `#141414 at 6%` | `#ffffff at 7%` | The divider between rows and between panes. |
| `border_card` | `#dcdcdc` | `#323232` | The one hairline around a group of rows. |
| `border_control` | `#dcdcdc` | `#323232` | The edge of a control: a select, a chip, an outline button. |
| `border_popover` | `#141414 at 16%` | `#333333` | The edge of a menu or a popover. |
| `border_input` | `#141414 at 18%` | `#3a3a3a` | A text field's edge. |
| `border_secondary` | `#141414 at 15%` | `#333333` | The outline button's edge. |
| `border_composer` | `#141414 at 8%` | `#252525` | The chat box's edge. |
| `border_shelf` | `#141414 at 0%` | `#252525` | The edge of a shelf on the chat box: none in light. |
| `border_tooltip` | `#141414 at 9%` | `#262626` | A tooltip's edge. |
| `border_strong` | `#141414` | `#f5f5f5` | A line at full ink: a drop target's line, a chip's edge under the pointer. |

### Text

<!-- check: theme -->
| Role | Light | Dark | What it's for |
|---|---|---|---|
| `text1` | `#141414` | `#f5f5f5` | Text: what is read or named. |
| `text2` | `#525252` | `#b0b0b0` | Second text: what sits under it (a state, a description). |
| `text3` | `#6e6e6e` | `#878787` | Third text: meta (a time, a count, a placeholder). |
| `on_primary` | `#ffffff` | `#141414` | Words on a filled button. |
| `send` | `#141414` | `#f5f5f5` | The send button's fill. |
| `send_glyph` | `#ffffff` | `#141414` | The arrow on the send button. |

### Accent and status

<!-- check: theme -->
| Role | Light | Dark | What it's for |
|---|---|---|---|
| `primary` | `#0b63bd` | `#7cc4ff` | Links, mentions and focus. |
| `signal` | `#7cc4ff` | `#7cc4ff` | "It needs you": a dot or a count in the sidebar and the digest, nowhere else. A person can choose another in Settings. |
| `ok` | `#14753f` | `#3fc27a` | Done: a drawn check, an added diff line. |
| `ok_dot` | `#14753f` | `#3fc27a` | The dot of a live or connected state. |
| `warn` | `#a8560c` | `#f0a65a` | A warning that is not a fault: nearly full, sign-in about to expire. |
| `bad` | `#c4311f` | `#ff6b57` | Trouble: a failed state's glyph, a removed diff line. |
| `bad_text` | `#c4311f` | `#ff6b57` | The few words that name a fault ("Sign-in expired"). |
| `merged` | `#0b63bd` | `#7cc4ff` | A merged pull request. |
| `plan` | `#6e56cf` | `#a594ff` | Plan ready and thinking: the plan permission dot, a plan-ready thread, the top of the effort slider. |
| `record` | `#c4311f` | `#ff6b57` | Recording in progress. |
| `scrim` | `#000000 at 40%` | `#000000 at 50%` | The dim behind a dialog. |
| `scrim_deep` | `#ebebeb at 82%` | `#000000 at 72%` | The backdrop behind a window-sized sheet (Settings): a pale wash in light, a dim in dark. |
| `scrim_sheet` | `#141414 at 22%` | `#000000 at 42%` | The dim behind the Settings sheet (Round 18): lighter than a dialog's, so the workbench still reads under it. |
| `composer_card` | `#ffffff` | `#181818` | The v2 chat box's own ground (Round 18): white in light, a step over the page in dark. |
| `caution` | `#c2410c` | `#fb923c` | Ahead of the pace or held back (Round 18 `--warn`): a v2 meter's fill and the word beside a held memory. |
| `line` | `#000000 at 7%` | `#ffffff at 7%` | The v2 hairline (Round 18 `--line`): between rows and panes. |
| `line2` | `#000000 at 13%` | `#ffffff at 13%` | The stronger hairline (Round 18 `--line2`): a setup pill's hover ring, a chosen tab's ring. |
| `line_focus` | `#000000 at 26%` | `#ffffff at 22%` | The v2 chat box's line while the caret is in it (Round 18 `.cz-w .cz.c17:focus-within`). |
| `box_line` | `#000000 at 12%` | `#ffffff at 10%` | Every v2 box's outline at rest: the chat box (Round 18 `.cz-w .cz.c17`), cards, chips and fields, so no box reads softer than another. A step quieter than `line2`; dividers keep `line`. |
| `fill_strong` | `#dfdfdf` | `#303030` | The third grey (Round 18 `--s3`): an off slot in a meter, a quiet button pressed on a grey card. |
| `card_fill` | `#f9f9f9` | `#1a1a1a` | A filled v2 card on the page (Round 18 `--card18`): a headline figure, a computer, a connector. |
| `row_selected` | `#ececec` | `#242424` | The open file of a v2 pull request (Round 18 `--sel`). Third text is not written on it. |
| `row_hover` | `#f3f3f3` | `#1b1b1b` | A v2 row under the pointer (Round 18 `--hov`). |
| `row_live` | `#141414 at 3%` | `#f5f5f5 at 3.5%` | Round 18's `--live` wash. No screen draws it: a working row computes a clear ground. |
| `on_plan` | `#ffffff` | `#0e0e0e` | Text and glyphs on the plan fill (Round 18 `--onsky`): the rail's count, a call to act. |
| `plan_wash` | `#6e56cf at 10%` | `#a594ff at 15%` | The wash behind a plan-ready chip (Round 18 `--planw`). |
| `needs_wash` | `#6e56cf at 9%` | `#a594ff at 13%` | The wash behind a needs-you chip and a shelf a row is dragged over (Round 18 `--skyw`). |
| `diff_add` | `#13753c` | `#1fb85c` | Lines added, as text, and a word that says it went well in v2 (Round 18 `--ok18`). |
| `mark_add` | `#1fb85c` | `#1fb85c` | An added or online mark that is a fill: a dot, a bar (Round 18 `--add`). Never text in light. |
| `mark_del` | `#f2452e` | `#f2452e` | A removed mark that is a fill (Round 18 `--del`). Never text. |
| `status_ok` | `#16794a` | `#4ade80` | A v2 thread's Done word (Round 18 `--ok`). |
| `status_ok_wash` | `#16794a at 10%` | `#4ade80 at 13%` | The wash behind a done chip (Round 18 `--okw`). |
| `status_bad` | `#c4291a` | `#ff7a66` | A v2 thread's Failed word, a destructive label (Round 18 `--bad`). |
| `status_bad_wash` | `#c4291a at 9%` | `#ff7a66 at 13%` | The wash behind a failed chip (Round 18 `--badw`). |
| `usage_0` | `#c2603f` | `#d97757` | The first series of a usage bar (Round 18 `--u0`). |
| `usage_1` | `#6e6e6e` | `#8e8e93` | The second series (Round 18 `--u1`). |
| `usage_2` | `#27408f` | `#6f86d9` | The third series (Round 18 `--u2`). |
| `effort_thumb` | `#ffffff` | `#f5f5f5` | The v2 effort slider's thumb (Round 18 `--thumb18`). |
| `float_shadow` | `#000000 at 12%` | `#000000 at 50%` | The drop under what floats over the v2 workbench (Round 18 `--shadow`). |
| `float_ring` | `#000000 at 8%` | `#ffffff at 8%` | The 1 px ring around it: a sheet's border. |

### Controls

<!-- check: theme -->
| Role | Light | Dark | What it's for |
|---|---|---|---|
| `toggle_on` | `#141414` | `#f5f5f5` | A switch's track when on. |
| `toggle_on_knob` | `#ffffff` | `#141414` | Its knob when on. |
| `toggle_off` | `#141414 at 19%` | `#f5f5f5 at 15%` | A switch's track when off. |
| `toggle_off_knob` | `#ffffff` | `#f5f5f5` | Its knob when off. |
| `avatar_ring` | `#000000 at 0%` | `#ffffff at 16%` | A hairline ring around a near-black face, so it does not sink into the dark ground. Clear in light. |
| `slider_rest` | `#eaeaea` | `#363636` | A slider's track. |
| `slider_thumb` | `#ffffff` | `#2e2e2e` | A slider's thumb. |
| `slider_thumb_border` | `#8a8a8a` | `#6b6b6b` | The thumb's edge. |

### Pilots, chips and the window

<!-- check: theme -->
| Role | Light | Dark | What it's for |
|---|---|---|---|
| `researcher` | `#6e6e6e` | `#8a8a8a` | The default colour of the Researcher Pilot. |
| `scout` | `#12a594` | `#12a594` | The default colour of the Scout Pilot. |
| `atlas` | `#27408f` | `#5b7bd6` | The default colour of the Atlas Pilot. |
| `iris` | `#a8693f` | `#c08a5f` | The default colour of the Iris Pilot. |
| `tag_skill` | `#0b63bd` | `#7cc4ff` | The ink of a skill chip in the chat box. Its tint is the ink at low alpha. |
| `tag_command` | `#8a4f26` | `#e0a77c` | The ink of a command chip. |
| `tag_slash` | `#0f6b5f` | `#3fc27a` | The ink of a slash-entry chip. |
| `caption_hover` | `#141414 at 6%` | `#ffffff at 8%` | The hover behind a window caption button on Windows. |

### Roles that share one value

These roles have the same value in both modes. Each name says where a colour is used, so two names can be right. Pick
the role by what you are drawing, not by its value: if the chat box's fill changes, a field that used `composer_box`
would change with it.

<!-- check: theme-same -->
| Light | Dark | Roles |
|---|---|---|
| `#ffffff` | `#141414` | `bg`, `card`, `composer_box`, `input_bg`, `secondary_bg`, `segment_selected`, `on_primary`, `send_glyph`, `toggle_on_knob` |
| `#f3f3f3` | `#1f1f1f` | `bubble`, `fill`, `hover`, `segmented_track`, `segmented_track_card` |
| `#eaeaea` | `#262626` | `selected`, `selected_dm` |
| `#dcdcdc` | `#323232` | `border_card`, `border_control` |
| `#141414` | `#f5f5f5` | `border_strong`, `text1`, `send`, `toggle_on` |
| `#0b63bd` | `#7cc4ff` | `primary`, `merged`, `tag_skill` |
| `#14753f` | `#3fc27a` | `ok`, `ok_dot` |
| `#c4311f` | `#ff6b57` | `bad`, `bad_text`, `record` |
| `#ffffff` | `#f5f5f5` | `effort_thumb`, `toggle_off_knob` |

### Colour set beside the theme

A few values are a share of a role, or a colour kept beside the control that owns it.

<!-- check: consts -->
| What | Value | Defined in | What it's for |
|---|---|---|---|
| Approval card fill, light | 0.035 | `native/kit/src/theme.rs` `APPROVAL_FILL_LIGHT` | The share of `text1` that fills an approval card. |
| Approval card fill, dark | 0.055 | `native/kit/src/theme.rs` `APPROVAL_FILL_DARK` | The share of white that fills it in dark. |
| Approval card hairline | 0.35 | `native/kit/src/theme.rs` `APPROVAL_LINE` | The share of `signal` in its hairline: the hint that it waits for you. |
| Head ink, light | 0.4 | `native/kit/src/typeface.rs` `HEAD_INK` | The share of `text1` a section head is drawn in. |
| Head ink, dark | 0.42 | `native/kit/src/typeface.rs` `HEAD_INK_DARK` | The same in dark. |
| Chat box fill | 0.74 | `native/kit/src/controls/composer.rs` `FILL_ALPHA` | The share of `composer_box` over the thread behind it. |
| Focus ring, light | #0b63bd | `native/kit/src/controls/focus.rs` `RING_DAY` | The focus ring. The same value as `primary` in light. |
| Focus ring, dark | #7cc4ff | `native/kit/src/controls/focus.rs` `RING_NIGHT` | The same value as `primary` in dark. |
| Logo, one colour, light | #4393de | `native/kit/src/logos.rs` `TINT_LIGHT` | A logo where the logo gradient cannot draw. |

### Other palettes

These hold colours of their own, outside `theme.rs`. Each is one thing's palette, not a place to add a screen's colour.
Every other file's raw colours are counted in `crates/seq-guards/raw-colours-allow.txt`, each with why it is there;
that list may only shrink.

<!-- check: lines -->
| Palette | In | The line | What it's for |
|---|---|---|---|
| Pilot colours | `native/kit/src/marks/palette.rs` | `pub const PALETTE` | The colours a Pilot can wear. |
| Logo gradient | `native/kit/src/logos.rs` | `pub fn fill(` | Every other company's mark is filled with it, never with its brand colour. |
| The glass | `native/kit/src/glass.rs` | `pub const DAY: Glass` | The first run's panel over the sky plate. |
| Coding panes | `native/scenes/src/pages/surfaces/tokens.rs` | `pub struct SurfaceTokens {` | Diffs, the file tree, previews and the terminal. |
| Signal choices | `native/scenes/src/pages/settings/general.rs` | `pub const ACCENTS: [u32; 5]` | The five signals a person can choose. |
| Usage series | `native/scenes/src/pages/home/usage.rs` | `Some(Provider::Anthropic) => if dark { 0xff9a4d } else { 0xff7a1a },` | One colour per provider on the usage chart. |

## 2. Type

`native/kit/src/typeface.rs`. Three faces: Inter for everything people read and press, Funnel Display for the one big
line on a screen that has one (26 and up), Geist Mono for machine text. Sizes are px at the Default text size; Small
draws every role at 0.957 of it and Large at 1.143, and the line follows.

Rank a line by colour first (`text1`, then `text2`, then `text3`), weight second, size last.

<!-- check: roles -->
| Role | Size / line | Weight | Face | What it's for |
|---|---|---|---|---|
| `PAGE_TITLE` | 17 / 24 | 420 | Inter | A page's title. |
| `PILOT_TITLE` | 17 / 24 | 500 | Inter | A Pilot's name in its chat's top bar. |
| `SETTINGS_TITLE` | 17 / 24 | 420 | Inter | A Settings page title where it is the page title. |
| `SETTINGS_PAGE` | 20 / 28 | 420 | Inter | Settings' own page title, one step bigger than the rest of the app. |
| `SETTINGS_ROW` | 15 / 24 | 400 | Inter | A Settings row's label. |
| `SETTINGS_NAV` | 15 / 24 | 420 | Inter | A row in the Settings rail. |
| `PAGE_HEAD` | 26 / 28 | 500 | Funnel Display | The hero of a page that has one. Once per screen at most. |
| `ROW` | 14 / 18 | 420 | Inter | A sidebar row, a nav row, a list row. |
| `STAT` | 26 / 28 | 500 | Funnel Display | A big number (Home's counts and totals). |
| `SECTION_HEAD` | 15 / 24 | 500 | Inter | A Settings section head. |
| `QUESTION` | 26 / 28 | 500 | Funnel Display | The question a step asks (first run, New Pilot). |
| `CARD_HEAD` | 14 / 18 | 500 | Inter | A card's own header. |
| `SECTION` | 12 / 16 | 420 | Inter | A small section or window header. |
| `HEAD` | 13 / 18 | 420 | Inter | A section name over a list: the sidebar, Search, @, a menu's groups. Drawn in the head ink. |
| `PANEL_HEAD` | 14 / 18 | 420 | Inter | A section head in a side pane (Details). Drawn in the head ink. |
| `MESSAGE` | 14 / 20 | 400 | Inter | A message, an answer, the chat box's words and placeholder. |
| `BODY` | 14 / 20 | 400 | Inter | Reading text outside a thread; a menu row's label. |
| `NAME` | 14 / 18 | 500 | Inter | A sender, a Pilot's name in a row, a card title. |
| `ITEM_NAME` | 14 / 18 | 600 | Inter | A list item's own name (a provider, an agent). |
| `PLAN` | 13 / 18 | 600 | Inter | An account's plan name. |
| `SECONDARY` | 13 / 18 | 400 | Inter | A line under a name; a settings label; a chip's label. |
| `CONTROL` | 13 / 18 | 500 | Inter | A small control's label: a chip, a select. |
| `TRAY_TITLE` | 13 / 18 | 420 | Inter | A tray's title over the chat box. |
| `CONTROL_LARGE` | 15 / 24 | 500 | Inter | The large primary's label. |
| `LABEL` | 12 / 16 | 420 | Inter | A group label (a Settings section label). |
| `BADGE` | 12 / 16 | 500 | Inter | The figure in a count pill. |
| `CAPTION` | 12 / 16 | 400 | Inter | A status line or a subline. |
| `BUTTON` | 15 / 24 | 500 | Inter | A button's label. |
| `ACTION` | 17 / 24 | 500 | Inter | The label of the first run's large action. |
| `MARK` | 13 / 18 | 500 | Inter | A mark: the grey pill a decision leaves. |
| `WORKING` | 14 / 18 | 500 | Inter | The working line of a run. |
| `META` | 12 / 16 | 400 | Inter | Meta: a time, a count, a duration. |
| `MONO` | 13 / 20 | 400 | Geist Mono | Machine text in a line: a command, a path. |
| `MONO_META` | 12 / 16 | 400 | Geist Mono | A version, a build, a timestamp. |
| `CODE` | 13 / 20 | 400 | Geist Mono | A code block and a diff. |

### Roles that share one style

The same size, weight and face under two names. As with colour, the name says where the text is used.

<!-- check: roles-same -->
| Size / line | Weight | Face | Roles |
|---|---|---|---|
| 17 / 24 | 420 | Inter | `PAGE_TITLE`, `SETTINGS_TITLE` |
| 17 / 24 | 500 | Inter | `PILOT_TITLE`, `ACTION` |
| 26 / 28 | 500 | Funnel Display | `PAGE_HEAD`, `STAT`, `QUESTION` |
| 14 / 18 | 420 | Inter | `ROW`, `PANEL_HEAD` |
| 15 / 24 | 500 | Inter | `SECTION_HEAD`, `CONTROL_LARGE`, `BUTTON` |
| 14 / 18 | 500 | Inter | `CARD_HEAD`, `NAME`, `WORKING` |
| 12 / 16 | 420 | Inter | `SECTION`, `LABEL` |
| 13 / 18 | 420 | Inter | `HEAD`, `TRAY_TITLE` |
| 14 / 20 | 400 | Inter | `MESSAGE`, `BODY` |
| 13 / 18 | 500 | Inter | `CONTROL`, `MARK` |
| 12 / 16 | 400 | Inter | `CAPTION`, `META` |
| 13 / 20 | 400 | Geist Mono | `MONO`, `CODE` |

## 3. Space

`native/kit/src/units.rs`. Every length is a CSS pixel passed through `u()`. Gaps, paddings and margins come from one
scale. The name counts half-steps of the 4 px grid, so `sp_4` is 8 px.

<!-- check: mod native/kit/src/units.rs sp -->
| Step | px | What it's for |
|---|---|---|
| `sp_1` | 2 | A hairline nudge: a knob's inset, two bubbles of one run. |
| `sp_2` | 4 | The grid step: an icon and its count, a chevron and its word. |
| `sp_3` | 6 | A menu's inner padding; between the steps of a run. |
| `sp_4` | 8 | Inside a group: between a glyph and its label, between two buttons. |
| `sp_5` | 10 | Between an icon and its word in a row. |
| `sp_6` | 12 | A small button's side padding; between a working line and its answer. |
| `sp_7` | 14 | A bubble's side padding; a ticket's padding. |
| `sp_8` | 16 | A card's padding; a row's inset; between turns in a thread. |
| `sp_9` | 18 | Kept for a few measured places. Off the brand scale: the spacing guard rejects it in new code. |
| `sp_10` | 20 | A button's side padding. |
| `sp_11` | 22 | Kept for a few measured places. Off the brand scale: the spacing guard rejects it in new code. |
| `sp_12` | 24 | Between groups; a page's gutter. |
| `sp_14` | 28 | Kept for a few measured places. Off the brand scale: the spacing guard rejects it in new code. |
| `sp_16` | 32 | The largest gap inside a page. Above this is layout, not spacing. |

### Layout

Widths and heights of the app's frame.

<!-- check: consts -->
| What | Value | Defined in | What it's for |
|---|---|---|---|
| The grid | 4 | `native/kit/src/units.rs` `GRID` | Every edge lands on it. |
| Reference window, width | 1404 | `native/kit/src/units.rs` `WINDOW_W` | The default window, and the size every screenshot is taken at. |
| Reference window, height | 864 | `native/kit/src/units.rs` `WINDOW_H` | The same. |
| Narrowest window | 720 | `native/kit/src/units.rs` `WINDOW_MIN_W` | The app does not open narrower. |
| Sidebar | 280 | `native/kit/src/units.rs` `SIDEBAR_W` | The sidebar at the reference window. It takes a fifth of a wider one. |
| Sidebar, grown | 360 | `native/kit/src/units.rs` `SIDEBAR_GROWN_MAX` | The widest it grows by itself. |
| Sidebar, dragged narrowest | 220 | `native/kit/src/units.rs` `SIDEBAR_MIN_W` | The narrowest a person can drag it. |
| Sidebar, dragged widest | 420 | `native/kit/src/units.rs` `SIDEBAR_MAX_W` | The widest a person can drag it. |
| Top bar | 56 | `native/kit/src/units.rs` `HEADER_H` | Every page's top bar. No rule under it. |
| Content column | 880 | `native/kit/src/units.rs` `CONTENT_COLUMN` | The widest a thread's column and its chat box grow. |
| Between turns | 16 | `native/kit/src/units.rs` `TURN_GAP` | Between one speaker's turn and the next. |
| Settings control column | 240 | `native/kit/src/units.rs` `SETTING_CONTROL_W` | Fields and selects in a Settings row share this right column. |
| Details pane | 380 | `native/scenes/src/chat/details.rs` `PANE_W` | The pane beside a chat. |
| Settings page column | 800 | `native/scenes/src/pages/settings/ui.rs` `ROWS_MAX` | The widest a page of settings rows grows. |
| Toast | 360 | `native/kit/src/overlays/toast.rs` `WIDTH` | Every toast. Longer words wrap. |

A bubble's padding:

<!-- check: mod native/kit/src/units.rs thread -->
| Name | px | What it's for |
|---|---|---|
| `BUBBLE_PAD_Y` | 8 | Above and below a bubble's words. |
| `BUBBLE_PAD_X` | 14 | At a bubble's sides. |

## 4. Corners

`native/kit/src/units.rs`, `radius`. When in doubt, rounder. `PILL` is 999: a corner is clamped to half its box, so it
rounds any height fully.

<!-- check: mod native/kit/src/units.rs radius -->
| Name | px | What it's for |
|---|---|---|
| `PILL` | 999 | A full pill: anything you press, and marks, chips and search. |
| `ROW` | 10 | A row's hover and selected fill; a small field. |
| `SIDEBAR_ROW` | 10 | A sidebar row. |
| `CHIP` | 999 | A chip. |
| `BUTTON` | 999 | A button. |
| `INPUT` | 16 | A text field; a code block. |
| `CARD` | 12 | A grey card (fill, no line). |
| `GROUP` | 12 | A group of rows (one hairline, no fill). |
| `SETTINGS_CARD` | 12 | A Settings section, which is a group of rows. |
| `TICKET` | 16 | A ticket on the board. |
| `TOAST` | 12 | A toast. |
| `POPOVER` | 12 | A menu or a popover. |
| `TOOLTIP` | 10 | A tooltip. |
| `PILL_TAG` | 999 | A pill tag. |
| `BUBBLE` | 18 | A message bubble. |
| `BUBBLE_TAIL` | 6 | The bubble's one tight corner, on its sender's side. |
| `TRAY` | 20 | A tray on the chat box. |
| `WINDOW_MAC` | 14 | The window's corners on macOS. |
| `WINDOW_WIN` | 8 | The window's corners on Windows. |

Round 18's three small corners and its composer's, for the v2 workbench only. `native/kit/src/units.rs`, `radius18`. The brand book's
corners start at 10, so these sit beside `radius` and the V1 screens do not take them.

<!-- check: mod native/kit/src/units.rs radius18 -->
| Name | px | What it's for |
|---|---|---|
| `CONTROL` | 8 | A square v2 control or a tab strip (Round 18 `--r-ctl`). |
| `SMALL` | 6 | A v2 name chip, a reply, a handoff strip (Round 18 `--r-sm`). |
| `TINY` | 4 | An inline code run, a pull-request chip (Round 18 `--r-xs`). |
| `COMPOSER` | 18 | The live composer's box, as Chromium computes it on `.cz.c17.c18`. |

## 5. Row heights

A list of things you connect, install or pick draws the kit's one list row. Other lists still name a height of their
own; these are the ones in use. The brand book asks for 32 for a one-line row in a menu or the sidebar, 48 for a
one-line row elsewhere and 56 for two lines.

<!-- check: consts -->
| What | Value | Defined in | What it's for |
|---|---|---|---|
| List row | 56 | `native/kit/src/controls/item.rs` `ITEM_H` | The one row for a thing you connect, install or pick: `nova_kit::controls::ItemRow`. First run and Settings' Providers, Coding apps and Pilots draw it. |
| Menu row | 32 | `native/kit/src/controls/menu.rs` `ROW_H` | Every menu and popover list. |
| Pick list row | 28 | `native/kit/src/controls/pick_list.rs` `ROW` | A select's and a picker's list. |
| Card option row | 36 | `native/kit/src/controls/card.rs` `ROW_H` | A choice inside a question card. |
| Card two-line row | 48 | `native/kit/src/controls/card.rs` `TWO_LINE_ROW_H` | A choice with a line under its name. |
| Sidebar row | 32 | `native/shell/src/sidebar.rs` `ROW_H` | A one-line sidebar row: a chat, a nav row. |
| Sidebar two-line row | 60 | `native/shell/src/sidebar.rs` `TWO_LINE_H` | A Pilot, a person, a channel, a coding thread. |
| Details row | 48 | `native/scenes/src/chat/details.rs` `ROW_H` | A row in the Details pane. |
| Settings nav row | 34 | `native/scenes/src/pages/settings/mod.rs` `NAV_ROW` | A row in the Settings rail. |
| Home row | 46 | `native/scenes/src/pages/home/ui.rs` `HOME_ROW_H` | A row in Home's lists. |
| Home waiting row | 64 | `native/scenes/src/pages/home/waiting.rs` `ROW_H` | A row under Needs you. |
| Automations row | 60 | `native/scenes/src/pages/automations/list.rs` `ROW_H` | A routine in its list. |

## 6. Icon and face sizes

An icon is drawn at 12, 14, 16, 18, 20 or 24, in the colour of the text beside it (`native/kit/tests/brand_icons.rs`
holds the list). There are no named sizes yet beyond these.

<!-- check: consts -->
| What | Value | Defined in | What it's for |
|---|---|---|---|
| Chat box icon | 18 | `native/kit/src/icons.rs` `BOX_ICON` | The plus and the send arrow. |
| Open arrow | 14 | `native/kit/src/icons.rs` `OPEN_ARROW` | The arrow that says a row opens something. |
| Menu glyph | 16 | `native/kit/src/controls/menu.rs` `GLYPH` | A menu row's leading glyph. |
| Card glyph | 16 | `native/kit/src/controls/card.rs` `GLYPH` | A card row's leading glyph and its check. |
| Card head icon | 20 | `native/kit/src/controls/surface.rs` `CARD_HEAD_ICON` | The icon beside a card's section head. |
| Status glyph | 12 | `native/kit/src/controls/status.rs` `STATUS_GLYPH` | The glyph of a state said as a glyph and a word. |
| Notice glyph | 14 | `native/kit/src/controls/status.rs` `NOTICE_GLYPH` | A notice row's leading glyph. |
| Status dot | 6 | `native/kit/src/controls/status.rs` `STATUS_DOT` | A state's dot. |
| Signal dot | 6 | `native/kit/src/controls/tags.rs` `SIGNAL_DOT` | The "needs you" dot. |
| Segment icon | 14 | `native/kit/src/controls/segmented.rs` `PICK_ICON` | An icon inside a segment. |
| List row lead column | 24 | `native/kit/src/controls/item.rs` `LEAD` | The column a list row's logo, glyph or face is centred in, so every title starts at one edge. |
| List row lead icon | 20 | `native/kit/src/controls/item.rs` `LEAD_ICON` | A logo or a glyph in that column: one size for every row. |
| Sidebar nav icon slot | 16 | `native/shell/src/sidebar.rs` `NAV_ICON` | The slot a sidebar row's icon sits in. |
| Sidebar nav glyph | 18 | `native/shell/src/sidebar.rs` `NAV_GLYPH` | The nav rows' own glyphs (New, Search, Home). |
| Channel glyph | 16 | `native/shell/src/sidebar.rs` `CHANNEL_GLYPH` | A channel row's hash. |
| Face in a list row | 32 | `native/kit/src/icons.rs` `LIST_FACE` | A Pilot's face in every list that shows one. It scales with the text size. |
| Face in Details | 56 | `native/scenes/src/chat/details.rs` `MARK` | The face at the head of the Details pane. |

## 7. Buttons and controls

A button is `nova_kit::controls::Button`. Its place picks its size: small in a list or settings row, the full size on
a page, a dialog or a card's foot. Importance is the fill (one filled button per area), never the size.

<!-- check: lines -->
| What | Value | In | The line | What it's for |
|---|---|---|---|---|
| Small button, height | 28 | `native/kit/src/controls/button.rs` | `PillSize::Small => 28.0,` | A button inside a list or settings row. |
| Small button, side padding | 12 (`sp_6`) | `native/kit/src/controls/button.rs` | `PillSize::Small => crate::units::sp_6,` | The same. |
| Button, side padding | 20 (`sp_10`) | `native/kit/src/controls/button.rs` | `PillSize::Medium \| PillSize::Large => crate::units::sp_10,` | A page, dialog or card-foot button. |
| Small button, label size | 14 | `native/kit/src/controls/button.rs` | `PillSize::Small => 14.0,` | One step under the button's label. |
| Button, label size | 15 | `native/kit/src/controls/button.rs` | `PillSize::Medium \| PillSize::Large => 15.0,` | A button's label. |
| Switch | 36 by 20, knob 16, inset 2 | `native/kit/src/motion.rs` | `pub const SCREEN: Self = Self { track_w: 36.0, track_h: 20.0, knob: 16.0, inset: 2.0, pressed_knob: 19.5 };` | Every switch. |

<!-- check: consts -->
| What | Value | Defined in | What it's for |
|---|---|---|---|
| Button | 32 | `native/kit/src/controls/card.rs` `PILL_H` | A page, dialog or card-foot button. |
| Button that decides, least width | 140 | `native/kit/src/controls/button.rs` `LONG_MIN` | Approve, Decline, Continue. |
| Quiet text button, hit box | 24 | `native/kit/src/controls/button.rs` `QUIET_HIT_H` | The clickable box around a words-only button. |
| Send circle | 32 | `native/kit/src/controls/button.rs` `SEND_CIRCLE` | The chat box's send button. |
| Outline | 1 | `native/kit/src/controls/button.rs` `OUTLINE_W` | The outline button's line. |
| Mark | 30 | `native/kit/src/controls/surface.rs` `MARK_H` | The grey pill a decision leaves. |
| Text field | 44 | `native/kit/src/controls/text_field.rs` `FIELD_H` | A typed field. |
| Segmented track | 30 | `native/kit/src/controls/segmented.rs` `TRACK_H` | A segmented control's row. |
| Segment | 27 | `native/kit/src/controls/segmented.rs` `THUMB_H` | The chosen segment inside the track. |
| Tooltip | 24 | `native/kit/src/overlays/tooltip.rs` `HEIGHT` | A tooltip's chip. |
| Toast | 45 | `native/kit/src/overlays/toast.rs` `HEIGHT` | A one-line toast. |
| Focus ring, width | 2 | `native/kit/src/controls/focus.rs` `RING_WIDTH` | The ring a control shows while the keyboard holds it. |
| Focus ring, offset | 2 | `native/kit/src/controls/focus.rs` `RING_OFFSET` | How far outside the control's edge the ring sits. |
| Menu padding | 8 | `native/kit/src/overlays/menu.rs` `PAD` | Inside a menu, around its rows. |
| Menu row corners | 6 | `native/kit/src/controls/menu.rs` `ROW_RADIUS` | A menu row's highlight. |
| Card padding | 16 | `native/kit/src/controls/card.rs` `PAD` | From a card's edge to its title, rows and foot. |
| Card row corners | 8 | `native/kit/src/controls/card.rs` `ROW_RADIUS` | A card option row's fill. |

## 8. Shadows

`native/kit/src/theme.rs`. There is one shadow, and only what floats over the page takes it. A slider's thumb has a
small drop of its own. Nothing else has a shadow; a hairline carries every other edge.

<!-- check: lines -->
| What | Value | In | The line | What it's for |
|---|---|---|---|---|
| The one shadow | y 6, blur 18, black at 0.08 | `native/kit/src/theme.rs` | `vec![shadow(6.0, 18.0, 0.08)]` | What floats over the page: a menu, a popover, a toast, a hover card. |
| A toast's shadow | the one shadow | `native/kit/src/theme.rs` | `pub fn shadow_toast(&self) -> Vec<BoxShadow> { self.shadow_popover() }` | A toast floats too. |
| A slider's thumb | y 1, blur 2, black at 0.1 | `native/kit/src/theme.rs` | `pub fn shadow_thumb(&self) -> Vec<BoxShadow> { vec![shadow(1.0, 2.0, 0.10)] }` | A soft drop under the knob, so it reads as the part you hold. |
| The chat box | none | `native/kit/src/theme.rs` | `pub fn shadow_composer(&self) -> Vec<BoxShadow> { Vec::new() }` | One hairline, no shadow. |

## 9. Motion

`native/kit/src/motion.rs`. Every state change moves on one of these rows; nothing moves at rest. Under reduced motion
(the system's setting, or Motion off in Settings) a travel lands at once and a colour change fades briefly.

Four speeds: press (80 to 100 ms), fast (120 to 150), base (160 to 200) and slow (220 to 260).

<!-- check: mod native/kit/src/motion.rs ease -->
| Name | ms | Curve | What it's for |
|---|---|---|---|
| `INSTANT` | 0 | Linear | A frequent action that lands at once: a context menu, a row moved by the keyboard, a tab switch. |
| `HOVER` | 120 | EaseOut | A hover wash arriving and leaving. |
| `HIGHLIGHT` | 120 | EaseOut | The keyboard highlight leaving a row in a menu. |
| `RING` | 120 | EaseOut | The focus ring fading in. |
| `TURN` | 150 | Soft | A disclosure chevron turning. |
| `TAB` | 180 | InOut | A tab row's underline gliding to the picked tab. |
| `PAGE` | 160 | Soft | A route change: the page fades and rises into place. |
| `SELECT` | 120 | Quart | A selection gliding to its new row or segment. |
| `POP_IN` | 120 | Soft | A small card coming in from its anchor (the @ card). |
| `POP_OUT` | 80 | EaseOut | The same card leaving: ease-out, so it moves on the first frame. |
| `MENU_IN` | 160 | EaseOut | A menu or a popover growing from its anchor. |
| `MENU_OUT` | 100 | In | A menu or a popover leaving. |
| `TURN_BACK` | 100 | EaseOut | A surface closed while it still comes in. |
| `PUSH` | 260 | Drawer | A page pushed in beside the one it replaces (a Settings page). |
| `DEEPER` | 260 | Soft | A move deeper: chat to thread, settings to a sub-page. |
| `SHEET_IN` | 240 | Drawer | A sheet or a dialog rising in. |
| `SHEET_OUT` | 160 | In | A sheet or a dialog dropping away. |
| `TOGGLE_KNOB` | 120 | Knob | A switch's knob sliding. |
| `TOGGLE_TRACK` | 120 | Linear | A switch's track changing colour. |
| `TOGGLE_PRESS` | 90 | EaseOut | A switch's knob widening under a press. |
| `TOAST` | 150 | Soft | A toast rising in. |
| `TOAST_OUT` | 100 | In | A toast sliding out. |
| `INSERT` | 150 | EaseOut | A message, a row or a card arriving. |
| `REMOVE` | 120 | In | A row leaving a list. |
| `STREAM` | 200 | EaseOut | The newest words of a streaming reply fading in. |
| `GROW` | 120 | EaseOut | The chat box growing a line. |
| `TRAY` | 200 | Soft | A tray opening and closing on the chat box. |
| `DRAWER` | 200 | Drawer | A panel sliding in from an edge. |
| `SIDEBAR` | 200 | Glide | The sidebar sliding open or shut. |
| `REVEAL` | 140 | EaseOut | A page's content fading in over its skeleton. |
| `STEP` | 220 | Soft | A first-run step sliding to the next. |
| `WHEEL` | 140 | EaseOut | One notch of the wheel, scrolled smoothly. |
| `JUMP` | 240 | InOut | A thread scrolling to its newest line from a pill. |
| `THEME` | 260 | EaseOut | Light, dark or system: every colour cross-fades. |
| `PRESS` | 100 | EaseOut | Pointer-down feedback. |

### Curves

<!-- check: lines -->
| What | Value | In | The line | What it's for |
|---|---|---|---|---|
| Linear | a straight line | `native/kit/src/motion.rs` | `Curve::Linear => t,` | A colour cross-fade; the shimmer. |
| EaseOut | 0, 0, 0.58, 1 | `native/kit/src/motion.rs` | `Curve::EaseOut => cubic_bezier(0.0, 0.0, 0.58, 1.0, t),` | Things arriving: a hover, a menu, a row. |
| Knob | 0.2, 0.8, 0.2, 1 | `native/kit/src/motion.rs` | `Curve::Knob => cubic_bezier(0.2, 0.8, 0.2, 1.0, t),` | A switch's knob. |
| Soft | 0.22, 1, 0.36, 1 | `native/kit/src/motion.rs` | `Curve::Soft => cubic_bezier(0.22, 1.0, 0.36, 1.0, t),` | Things that travel and settle: a page, a step, a tray. |
| In | 0.55, 0, 1, 0.45 | `native/kit/src/motion.rs` | `Curve::In => cubic_bezier(0.55, 0.0, 1.0, 0.45, t),` | Exits only. |
| InOut | 0.65, 0, 0.35, 1 | `native/kit/src/motion.rs` | `Curve::InOut => cubic_bezier(0.65, 0.0, 0.35, 1.0, t),` | A move between two places on screen. |
| Shake | 0.36, 0.07, 0.19, 0.97 | `native/kit/src/motion.rs` | `Curve::Shake => cubic_bezier(0.36, 0.07, 0.19, 0.97, t),` | An error's one shake. |
| Drawer | 0.32, 0.72, 0, 1 | `native/kit/src/motion.rs` | `Curve::Drawer => cubic_bezier(0.32, 0.72, 0.0, 1.0, t),` | A panel or a sheet sliding in from an edge. |
| Quart | 0.77, 0, 0.175, 1 | `native/kit/src/motion.rs` | `Curve::Quart => cubic_bezier(0.77, 0.0, 0.175, 1.0, t),` | A selection that lifts quickly and settles long. |
| Overshoot | 0.34, 1.4, 0.64, 1 | `native/kit/src/motion.rs` | `Curve::Overshoot => cubic_bezier(0.34, 1.4, 0.64, 1.0, t),` | A settle past the end and back (a Pilot's lids). |
| Glide | 0.42, 0, 0.58, 1 | `native/kit/src/motion.rs` | `Curve::Glide => cubic_bezier(0.42, 0.0, 0.58, 1.0, t),` | A gentle start and end with an even middle (the sidebar). |

### Springs

A spring is its angular frequency, its damping ratio (1 is no overshoot, under 1 overshoots) and when it reads as done.

<!-- check: mod native/kit/src/motion.rs spring -->
| Name | Frequency | Damping | Settled by, ms | What it's for |
|---|---|---|---|---|
| `SNAP` | 14 | 1 | 300 | A move retargeted on its way. |
| `ARRIVE` | 10 | 0.85 | 420 | Something arriving with a spring's feel (a new message). |
| `GROW` | 18 | 0.62 | 380 | The chat box growing as its words wrap. |
| `PRESS` | 26 | 0.45 | 340 | A pressed control springing back on release. |
| `POP_IN` | 30 | 1 | 310 | A menu or a popover growing from its anchor. |
| `POP_OUT` | 40 | 1 | 235 | The same surface shrinking back. |
| `SHEET_IN` | 28 | 1 | 330 | A sheet or a dialog rising into place. |
| `SHEET_OUT` | 40 | 1 | 235 | A sheet or a dialog dropping away. |
| `SIZE` | 26 | 1 | 360 | A box following its content's height or width. |
| `SWIPE` | 17 | 1 | 280 | A decided card swiped off its deck. |

### Feedback and holds

<!-- check: mod native/kit/src/motion.rs feedback -->
| Name | ms | What it's for |
|---|---|---|
| `SPINNER_DELAY` | 150 | An action that answers inside this shows no spinner. |
| `SPINNER_MIN` | 400 | Once shown, a spinner stays at least this long. |
| `SUCCESS_HOLD` | 600 | A success check holds this long. |
| `ERROR_HOLD` | 4000 | An error holds this long, or while hovered or focused. |
| `SUCCESS_DRAW` | 180 | The success check draws in over this. |
| `ERROR_SHAKE` | 320 | An error shakes once over this. |
| `WAVE` | 360 | A press's ring going out from the button's edge. |
| `ERROR_RESUME` | 600 | The pause before a held error lets go once the pointer leaves. |
| `COPIED_HOLD` | 1500 | A Copy button shows its check this long. |

<!-- check: mod native/kit/src/motion.rs overlay -->
| Name | ms | What it's for |
|---|---|---|
| `TOOLTIP_DELAY` | 300 | The pointer rests this long before a tooltip shows. |
| `TOAST_BASE` | 2000 | A toast stays this long, plus reading time. |
| `TOAST_PER_WORD` | 240 | Reading time per word of a toast. |
| `TOAST_CAP` | 15000 | The longest a toast stays. |

### Loops and clocks

<!-- check: consts -->
| What | Value | Defined in | What it's for |
|---|---|---|---|
| Shimmer | 2400 | `native/kit/src/motion.rs` `SHIMMER` | One sweep of the working line's shimmer. Linear. |
| Loading ring | 900 | `native/kit/src/motion.rs` `SPIN` | One turn of the loading ring. |
| Pilot mark loop | 900 | `native/kit/src/motion.rs` `MARK_LOOP` | One loop of a working Pilot's mark. |
| Blink, every | 1600 | `native/kit/src/motion.rs` `BLINK_EVERY` | The working eyes blink once this often. |
| Blink | 180 | `native/kit/src/motion.rs` `BLINK` | A blink closes and opens over this. |
| Frame | 16 | `native/kit/src/motion.rs` `FRAME` | One frame of a transition's clock. |
| Decorative frame | 33 | `native/kit/src/motion.rs` `DECORATIVE_FRAME` | Loops that only decorate redraw at most this often. |
| Reduced fade | 120 | `native/kit/src/motion.rs` `REDUCED_FADE` | Under reduced motion a colour change fades at most this long; nothing travels. |

## 10. Layers

`native/kit/src/units.rs`, `layer`. What paints over what. A menu, a popover, a sheet or a dialog opens through
`nova_kit::overlays`, which draws them all on one layer above the page. A card a screen floats over itself takes one
of the lower layers: `gpui::deferred(card).with_priority(layer::CARD)`. A larger number paints later, so it is on top.

<!-- check: mod native/kit/src/units.rs layer -->
| Name | Layer | What it's for |
|---|---|---|
| `CARD` | 1 | A card or a picker a page floats over itself: a hover card in a thread, a routine's picker. |
| `PICKER` | 2 | A picker or a menu that opens over such a card: the reaction picker, the minimap's card. |
| `TIP` | 3 | A tooltip or a chip a screen holds open itself, over the picker it explains. |
| `QUOTE` | 9 | The quote bar over selected text: above every card, picker and tooltip a page draws. |
| `OVERLAY` | 100 | Every menu, popover, sheet, dialog and toast the kit opens (`nova_kit::overlays`). Always on top. |

Two files still write the number in place:

<!-- check: lines -->
| What | Value | In | The line | What it's for |
|---|---|---|---|---|
| The chat box's menu | 2 | `native/kit/src/controls/composer.rs` | `.with_priority(2)` | `layer::PICKER`, once the open change to this file lands. |
| A hover card in a thread | 1 | `native/scenes/src/chat/view.rs` | `.with_priority(1)` | `layer::CARD`, the same. |

## Guards

A guard is a test that reads the source and fails on a raw value. Each keeps a list of what it still allows; a list
may only shrink.

| Family | Guard | What it holds |
|---|---|---|
| Colour | `crates/seq-guards/tests/raw_colours.rs` | No hex, `hsla(..)` or named colour outside the palette files. |
| Type | `native/kit/tests/brand_type.rs` | Every text size and line height is one the brand book's table names. |
| Type | `crates/seq-guards/tests/type_sizes.rs` | No `Role { size: .. }` written outside `typeface.rs`. |
| Type | `crates/seq-guards/tests/raw_type.rs` | No size, line, weight or role set by hand outside `typeface.rs`. |
| Shadows | `crates/seq-guards/tests/raw_shadows.rs` | No `BoxShadow { .. }` and no `.shadow_md()` outside `theme.rs`. |
| Layers | `crates/seq-guards/tests/raw_layers.rs` | No `.with_priority(2)`: a layer is a name of `units::layer`. |
| Space | `native/kit/tests/brand_space.rs` | Every gap, padding and margin is on the brand book's scale. |
| Space | `crates/seq-guards/tests/spacing_grid.rs` | A literal gap is a step of the `sp_*` scale. |
| Space, heights | `crates/seq-guards/tests/scene_sizes.rs` | No new hand-set height or padding in a screen. |
| Corners | `native/kit/tests/brand_corners.rs` | A card and a group of rows round as the brand book says. |
| Corners | `crates/seq-guards/tests/raw_corners.rs` | No `.rounded(u(6.))`: a corner is a name of `units::radius`, or a pill. |
| Rows | `crates/seq-guards/tests/row_parts.rs` | A list row's lead, done state and button are the kit's, not a screen's own. |
| Icons | `native/kit/tests/brand_icons.rs` | Every icon is drawn at one of the six sizes. |
| Motion | `native/kit/tests/brand_motion.rs` | No duration or curve is written outside `motion.rs`; nothing loops at rest. |
| Motion | `crates/seq-guards/tests/duration_literals.rs` | A duration in the kit is a named constant. |
| This page | `crates/seq-guards/tests/token_map.rs` | Every value above is the code's, and so is every colour and text style of `tokens.json`. |

Face sizes have no guard yet.

## Known differences from tokens.json and BRAND.md

Kept by hand. A row leaves in the pull request that fixes it.

| What | The code | tokens.json | BRAND.md |
|---|---|---|---|
| A button's line | 15 / 24 (`BUTTON`) | 15 / 24 | 15 / 15 in the type table |
| A mark's and a chip's line | 13 / 18 (`MARK`, `CONTROL`) | 13 / 18 | 13 / 16 |
| A code block's line | 13 / 20 (`CODE`) | 13 / 20 | 13 / 22 |
| A Pilot's name on a badge | Funnel Display 500 (`PAGE_HEAD`) | 500 | 500 in rule 5, 600 in the type table |
| Small button label | 14 | 13 | 13 |
| Small button height | 28 | 28 | 28 in the Button row, 32 in the Small button row |
| Space scale | `sp_*`: 14 steps from 2 to 32 | 9 steps from 4 to 96 | The 9 steps, plus the paddings its component table names |
| Card corners | 12 | 12 | 12 in section 16; 20 and 16 in section 20 |
| Window corners | 14 on macOS, 8 on Windows | 20 | 20 |
| Sidebar width | 280 | 264 | 264 |
| Two-line sidebar row | 60 | 48 | 56 |
| Switch | 36 by 20 | 46 by 28 | 36 by 20 |
| Chat box buttons | 32 | 28, and a mic | 32, no mic |
| Icon sizes and stroke | Six sizes, stroke 1.25 | Four sizes, stroke 1.5 | Six sizes, stroke 1.25 |
| Motion | 33 eases and 10 springs | "four things move, nothing else" | "Every change moves" |
