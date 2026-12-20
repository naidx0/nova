# Nova v2 brand book

This is the canonical brand book for the Nova desktop app (Electron + React in `desktop/`, the Rust engine behind it).
Read it before you design, review or build any Nova screen. The values live in code:

| What | Where |
|---|---|
| Every colour, radius, size, duration and curve | `desktop/src/theme.css`: `:root` (light) and `:root[data-theme="dark"]` (dark) |
| The same tokens as data, checked against the CSS | [`tokens.json`](tokens.json) (`scripts/brand-v2.test.mjs` fails when they drift) |
| The ten Pilot shapes | `desktop/src/bots.json` (`shapes`), drawn by `Bot` in `desktop/src/roster.tsx` |
| The fonts | `desktop/src/fonts/Geist.woff2`, `desktop/src/fonts/GeistMono.woff2` |
| The mark | `docs/design/v2/brand/orbital-aperture.svg`, with light and dark tiles beside it |
| The brand book to read and share | [`book/index.html`](book/index.html), a page-by-page guide with stills of the app and the site, built by `book/build.mjs`, which also prints `target/brand/nova-brand-book.pdf` when asked for a PDF (`scripts/brand-book.test.mjs` fails when it is stale) |
| The living reference | `docs/design/v2/brand-book.html` (the specimen library) and `docs/design/v2/round-18.html` |
| The homepage the app's language comes from | `site/src/landing/desktop.css` (read it; the site keeps its own tokens) |
| The rules as a skill | `.claude/skills/nova-design/SKILL.md` |

When this page and `theme.css` disagree, `theme.css` is right: fix this page in the same change. Every rule here is a
token, a blueprint row or a rule with the check that enforces it named beside it. `scripts/brand-v2.test.mjs` fails
when:

- `tokens.json` differs from the CSS, or a colour token has no dark value;
- this page names a token or a colour `theme.css` does not declare;
- a **blueprint row** (every table headed **Selector** and **`theme.css` sets**) is not what `theme.css` gives that
  selector;
- a TypeScript file in `desktop/src` spells a raw colour.

The website follows this book too: the orbital aperture, the NOVA wordmark, Geist and the neutral ground. Its own
values live in `site/src/brand/brand.css`, and the homepage's layout in `site/src/landing/desktop.css`.

## Principles

1. **Quiet canvas, one accent.** Most of the screen is neutral. Colour means something; it is never decoration.
2. **Space before lines.** Separate with whitespace first, hairlines second, shadows only for what floats.
3. **Flat at rest, glass only when it floats.** What sits in the conversation is an opaque card. Only what floats over
   the window blurs or casts a shadow.
4. **Motion explains, then gets out of the way.** Short, eased out, and nothing moves while it waits on a person.
5. **Same thing, same look.** One glyph, one colour, one surface and one word per concept, everywhere it appears.

## One language with the homepage

The homepage (`site/src/landing/desktop.css`) and the shipped app (v0.3.1 and v0.3.2) speak one language at two scales.
Build app UI from the right-hand column; read the site for the feel, never copy its values.

| On the homepage | In the app |
|---|---|
| Interface text in Geist 500, 14 px, -0.02em | Body in Geist 400 at `--f13`; Geist 500 at -0.02em on washed actions and glass |
| Display headlines in Geist 500, -0.04em | Titles in Geist 550: `h1` 26 px at -0.04em |
| `.action`: borderless, a 9% ink wash over a 20 px blur, 2 px corners, 52 px tall | `button.sq`: the same wash, blur and corners, 44 px tall |
| `.primary`: ink at 92%, page-coloured text, the second ink on hover | `button.sq.solid`: `--t1` at 92%, `--bg` text, `--t2` on hover |
| Floating cards: a thin fill, a strong blur, 4 px corners | Glass sheets: the same recipe, for one decision at a time |
| Eyebrows in Geist Mono, uppercase, +0.06em | `--f11` Geist Mono 450, uppercase, +0.06em |
| The orbital aperture | The same mark |

The site's custom properties are not the app's. Never import one into `desktop/`; use the app token in the right-hand
column.

## Surface and corner grammar

Every box in Nova is one of six surfaces. Pick the surface first; its corner, fill, edge and depth follow. A box never
mixes two: a flat card never takes a shadow, a glass sheet never takes an opaque fill.

| Surface | For | Corner | Fill | Edge | Depth |
|---|---|---|---|---|---|
| Flat card | one thing a turn made or asks for, in the flow | 4 px, `--r-xs` | opaque `--s1`, `--s2` on hover | none | none |
| List group | a list of rows to read and change: Settings, the Control Plane | 12 px, `--r-card` | `--card18` | 1 px `--line`, hairlines between rows | none |
| Washed action | a standalone action: install, send, confirm | 2 px | `--t1` at 9% over a 20 px blur | none | none |
| Glass sheet | one decision, or one notice, floating over everything | 4 px, `--r-xs` | `--pop` at 52% over a 40 px blur | 1 px, `--t1` at 7% | `--pop-shadow` |
| Floating panel | menus, tooltips, dialogs, the Settings sheet, the Overview drawer | 12 px `--r-card`, Settings 18 px | opaque `--pop` or `--bg` | 1 px `--line2` | `--pop-shadow` or `--shadow` |
| Pill | the composer, the effort track, toggles, round sends | half its height | `--bg` (composer), `--s2` (track) | 1 px inset hairline | none |

**Corners come from one ladder:** 2 px (washed actions, usage bars), 4 px `--r-xs` (flat cards, glass sheets, the
tiles and buttons inside them), 5 px (inline code), 6 px `--r-sm` (rows inside a card), 8 px `--r-row` and `--r-ctl`
(rows, plain buttons), 12 px `--r-card` (list groups, floating panels, artifact previews), 14 px `--r-win` and `--r-cz`
(the window), 16 px (a new chat's composer), 18 px (the Settings sheet), 22 px (a thread's composer, a pill at one
line), `--pill`. Nested corners stay concentric: inner radius = max(4 px, outer radius minus padding).

### Flat cards

- Opaque `--s1`, no border, `--r-xs`, `--s2` on hover. No shadow and no blur: a card that needs an edge to be seen is
  on the wrong ground.
- One level only. A card never holds another card; the tiles and buttons inside it are flat on the same 4 px grammar.
- A one-line card is at least 40 px tall, including the waiting line and answer tiles.
- Overview sections are the one translucent flat card (`--s1` at 70%), 12 px apart, with no dividers between them.
- An agent's question floats over the composer, so it is the one flat card with depth: `--pop` and `--pop-shadow`.
- A Pilot's folder (its details and Edit Pilot) is a one-line flat card: the folder glyph, its name over its whole path
  in Geist Mono, both trimmed to the pane with the path on hover, then Change, and Clear back to the default. Only a DM
  that cannot be read asks to choose a folder.

### List groups

- `.group`: 12 px corners, `--card18`, a 1 px `--line` edge, 16 px inline padding, rows at least 60 px tall with a
  `--line` hairline between them. The one surface that divides with lines, because its rows are dense.
- Used where a person reviews or changes many rows: Settings pages and the Control Plane page (Needs you, remote jobs,
  memory health). Never in the conversation.

### Washed actions

- `button.sq`, as the homepage's `.action`: borderless, 2 px corners, `--t1` at 9% over `blur(20px) saturate(1.4)`,
  Geist 500 at -0.02em, 44 px tall, at least 150 px wide, 22 px inline padding. `--line2` on hover.
- `button.sq.solid` is the primary: `--t1` at 92%, `--bg` text, `--t2` on hover, `--s2` with `--quiet` text when
  disabled. One solid action per surface, first in the row; washed actions follow, a text link last.
- `button.sq.ghost` is a 32 px square icon action with no fill until hover.
- `button.sq.row` is the same wash sized for a row's actions (Settings > Providers): 32 px tall, 12 px inline padding,
  no minimum width and no blur, Geist 500 at `--f12`, never wrapping. An icon alone (`.icon`), named by its title, is
  a 32 px square. A row's actions are all this one family, so none of them is a round pill.
- `button.sq.danger` takes something away and says so: its label in `--del-text`, a red wash on hover. Its
  confirmation is `button.sq.solid.danger`, solid `--del-text` with `--bg` text.
- New standalone actions use `button.sq`. `button.primary` (a 20 px round-cornered pill) is the earlier primary: it
  moves to `button.sq.solid` when its screen is next touched, and no new screen adds one.
- Controls inside rows, toolbars and the composer's foot stay plain `button`: 8 px `--r-ctl`, no fill at rest, `--s1`
  on hover.

### Glass sheets

- A thin fill (`--pop` at 52%; a glass card inside Settings `--s1` at 72%), a strong blur (40 px at 1.8 saturation; 16
  px at 1.2 for the inner card), a hairline edge (1 px at `--t1` 7%, or an inset `--line`), 4 px corners.
- The veil behind a glass sheet is light, `--bg2` at 24%, so the page reads through the glass.
- No nested boxes. Rows sit loose on the glass, 16 px apart in groups; the actions are washed actions, whose wash
  reads on glass.
- Glass holds one decision at a time (an update, a confirmation), or one notice at a notice's size (Notices, below).
  A page of settings, a list or a form is a floating panel or a list group, not glass.

### Pill composers

- In a thread the composer is a pill at one line: 22 px corners around a 30 px text box inset 7 px, so one line is 44
  px tall with round ends. It grows as lines wrap; the corners never change.
- The side-thread composer mirrors it: the same corners and inset, a 30 px round send, nothing under it.
- A new chat's composer is a 16 px rounded box with its footer under it.
- The composer's edge is a 1 px inset hairline that darkens on focus. It never takes the violet focus ring.
- In a DM or channel, bubbles in a row from one sender stack under its first byline (mark and name), 4 px apart. A
  bubble is at most 80% of the column; one holding a code block or a table may use all of it, and anything wider
  scrolls inside the bubble with a resting thumb.

| Part | Selector | `theme.css` sets |
|---|---|---|
| Flat card: an approval | `.approval` | `border: 0`, `border-radius: var(--r-xs)`, `background: var(--s1)` |
| Artifact launchers | `.artifactChipRow` | `flex-wrap: wrap`, `gap: var(--space-8)`, `margin-bottom: var(--space-12)` |
| An artifact and its preview toggle | `.artifactChipGroup` | `min-height: var(--control-lg)`, `border: var(--hairline) solid var(--line)`, `border-radius: var(--pill)`, `background: var(--s1)` |
| The filename | `.artifactChip` | `padding: var(--space-10) var(--space-16)`, `gap: var(--space-10)`, `font-size: var(--f13)`, `font-weight: 500` |
| The preview toggle | `.artifactChipGroup > .artAct` | `border-left: var(--hairline) solid var(--line)`, `width: var(--control-lg)` |
| Either action on hover | `.artifactChipGroup > button:hover` | `background: var(--s2)` |
| Flat card: the waiting line | `.waitingOn` | `min-height: 40px`, `border: 0`, `border-radius: var(--r-xs)`, `background: var(--s1)` |
| Flat card: an answer tile | `.ask .askOption` | `min-height: 40px`, `border-radius: var(--r-xs)`, `background: var(--s1)` |
| Flat card: a Pilot's folder | `.folderRow` | `min-height: 40px`, `padding: 0 4px 0 12px`, `border-radius: var(--r-xs)`, `background: var(--s1)` |
| Its actions, never wrapping | `.folderRow > button` | `min-height: 28px`, `border-radius: var(--r-xs)`, `white-space: nowrap` |
| An agent's question, floating | `.approval.ask` | `background: var(--pop)`, `box-shadow: var(--pop-shadow)` |
| Overview section | `.overview .ovSection` | `margin-bottom: 12px`, `border-radius: var(--r-xs)`, `background: color-mix(in srgb, var(--s1) 70%, transparent)` |
| List group | `.group` | `border-radius: var(--r-card)`, `border: 1px solid var(--line)`, `padding: 0 16px`, `background: var(--card18)` |
| A list group's row | `.group > .line` | `min-height: 60px` |
| The hairline between rows | `.group > .line + .line` | `border-top: 1px solid var(--line)` |
| Washed action | `button.sq` | `min-height: 44px`, `min-width: 150px`, `padding: 0 22px`, `border: 0`, `border-radius: 2px`, `background: color-mix(in srgb, var(--t1) 9%, transparent)`, `backdrop-filter: blur(20px) saturate(1.4)`, `font-weight: 500`, `letter-spacing: -0.02em` |
| Washed action on hover | `button.sq:not(:disabled):not([aria-disabled="true"]):hover` | `background: var(--line2)` |
| Primary | `button.sq.solid` | `background: color-mix(in srgb, var(--t1) 92%, transparent)`, `color: var(--bg)` |
| Primary on hover | `button.sq.solid:not(:disabled):hover` | `background: var(--t2)` |
| Primary, disabled | `button.sq.solid:disabled` | `background: var(--s2)`, `color: var(--quiet)` |
| Icon action | `button.sq.ghost` | `width: 32px`, `min-height: 32px`, `background: transparent`, `backdrop-filter: none` |
| A row's action | `button.sq.row` | `min-height: 32px`, `min-width: 32px`, `padding: 0 12px`, `backdrop-filter: none`, `font-size: var(--f12)` |
| A row's icon action | `button.sq.row.icon` | `width: 32px`, `padding: 0` |
| An action that removes | `button.sq.danger` | `color: var(--del-text)` |
| It on hover | `button.sq.danger:not(:disabled):hover` | `background: color-mix(in srgb, var(--del-text) 14%, transparent)` |
| Its confirmation | `button.sq.solid.danger` | `background: var(--del-text)`, `color: var(--bg)` |
| Glass sheet | `.updateSheet` | `gap: 16px`, `padding: 20px`, `border-radius: var(--r-xs)`, `border: 1px solid color-mix(in srgb, var(--t1) 7%, transparent)`, `background: color-mix(in srgb, var(--pop) 52%, transparent)`, `backdrop-filter: blur(40px) saturate(1.8)`, `box-shadow: var(--pop-shadow)`, `font-weight: 500`, `letter-spacing: -0.02em` |
| The veil under glass | `.mask:has(> .updateSheet)` | `background: color-mix(in srgb, var(--bg2) 24%, transparent)` |
| Glass card in Settings | `.continuity` | `border-radius: var(--r-xs)`, `background: color-mix(in srgb, var(--s1) 72%, transparent)`, `box-shadow: inset 0 0 0 1px var(--line)`, `backdrop-filter: blur(16px) saturate(1.2)` |
| Floating panel: a menu | `.menu` | `background: var(--pop)`, `border: 1px solid var(--line2)`, `box-shadow: var(--pop-shadow)`, `border-radius: var(--r-card)`, `z-index: 70` |
| What a sheet sits on | `.mask` | `z-index: 55` |
| Floating panel: Settings | `.sheet` | `width: min(980px, 94vw)`, `height: min(680px, 92vh)`, `border-radius: 18px`, `background: var(--bg)`, `border: 1px solid var(--line2)`, `box-shadow: var(--shadow)` |
| Settings' page list | `.sheet nav` | `width: 228px` |
| Floating panel: the Overview drawer | `.overview[data-drawer]` | `border-radius: var(--r-card)`, `background: var(--pop)`, `box-shadow: var(--pop-shadow)` |
| The composer's inset | `.composerArea` | `--cz-in: 7px` |
| A new chat's composer | `.composer` | `background: var(--bg)`, `border-radius: 16px` |
| The composer focused | `.composer textarea` | `outline: none` |
| Pill composer in a thread | `.chat:not(.new) .composer` | `padding: var(--cz-in)`, `border-radius: 22px` |
| Its text at one line | `.chat:not(.new) .composer textarea` | `min-height: 30px` |
| Side-thread composer | `.sideComposer` | `--cz-in: 7px`, `padding: var(--cz-in)`, `border-radius: 22px` |
| Its round send | `.sideComposer .send` | `width: 30px`, `height: 30px`, `border-radius: 50%` |
| A bubble in a conversation | `.conversation article` | `margin: 4px 0`, `background: var(--s1)`, `border-radius: 6px 18px 18px` |
| One holding code or a table | `.conversation article:has(.code, table)` | `max-width: 100%` |
| Its scroll thumb, resting | `.conversation article :is(pre, table)::-webkit-scrollbar-thumb` | `background: var(--line2)` |

## Typography

- **Geist** for every interface word: `--sans` (`"Geist", system-ui, sans-serif`).
- **Geist Mono** only for code, diffs, paths, commands, model names, terminal output and uppercase eyebrows: `--mono`.
  The terminal is `--term-size` (13 px).
- **Weights:** 400 (body, meta), 450 (idle row titles, quiet step lines, eyebrows), 500 (controls, emphasis, actions,
  glass), 550 (titles), 600 (display numbers, strong labels). No Thin, Light, Bold (700) or Black.
- **Sizes:** `--f11` 11 px, `--f12` 12 px, `--f13` 13 px (body, line height 1.5), `--f14` 14 px, and three title sizes
  (19, 22 and 26 px). Four to six sizes per view.
- **Tracking tightens as type grows:** 0 at 11 to 14 px, -0.02em on washed actions and glass, -0.025em at 19 px,
  -0.03em at 22 px, -0.04em at 26 px. Geist Mono is never tightened; uppercase mono opens to +0.06em.
- Numbers that change or line up in columns use `font-variant-numeric: tabular-nums` (the body sets it).
- Both fonts ship with the app and load with `font-display: block`, so text never flashes in a fallback face.
- **Tables in a reply** read as rows: a hairline between rows, a stronger one under a 500 weight header, text from
  the column's edge, wrapping between words. Two or more short tables under headings of one level, one after another,
  share a row in pairs while the reply gives each its reading width, and stack when it is narrower. Prose, a lone table and a
  table of 5 or more columns, more than 12 rows or long text keep the column.
- **No middle dots (U+00B7)** in code, docs, CSS or copy. Separate with a gap; use `/` for a path.
  `crates/seq-guards/tests/no_middle_dot.rs` enforces it.

| Part | Selector | `theme.css` sets |
|---|---|---|
| Body | `body` | `font: 400 var(--f13)/1.5 var(--sans)`, `font-variant-numeric: tabular-nums` |
| Page title | `h1` | `font-size: 26px`, `line-height: 1.25`, `font-weight: 550`, `letter-spacing: -0.04em` |
| Section title | `h2` | `font-size: 19px`, `font-weight: 550`, `letter-spacing: -0.025em` |
| Group title | `h3` | `font-size: var(--f14)`, `font-weight: 550` |
| A control | `button` | `min-height: 30px`, `border-radius: var(--r-ctl)`, `font-weight: 500` |
| Display number | `.updateJump b` | `font: 600 22px/1.2 var(--sans)`, `letter-spacing: -0.03em` |
| Eyebrow | `.updateJump small` | `font: 450 var(--f11)/1.5 var(--mono)`, `letter-spacing: 0.06em`, `text-transform: uppercase` |
| A model's name | `.waitingOn .model` | `font: var(--f12) var(--mono)` |
| Inline code | `code` | `background: var(--s1)`, `border-radius: 5px` |
| Inline code in a reply | `article :not(pre) > code` | `font-size: 0.86em`, `box-shadow: inset 0 0 0 1px var(--line)` |
| A table in a reply | `article table` | `max-width: 100%`, `overflow: auto`, `font-size: var(--f14)`, `line-height: 1.5` |
| Its rows: hairlines, no grid | `article td` | `border-bottom: var(--hairline) solid var(--line)`, `vertical-align: top`, `overflow-wrap: break-word` |
| Its header | `article th` | `font-weight: 500`, `color: var(--t2)`, `border-bottom-color: var(--line2)` |
| Short tables under sibling headings | `article .mdTables` | `display: grid`, `grid-template-columns: repeat(auto-fit, minmax(min(100%, max(var(--tables-min), 50% - var(--space-16))), 1fr))` |

## Colour

### Tokens only

- **No raw colour in TypeScript.** A colour in `desktop/src` is `var(--token)` or a class, never a hex, `rgb()`,
  `hsl()` or `oklch()`. `scripts/brand-v2.test.mjs` fails on one.
- **No raw value in a new rule.** A rule you add to `theme.css` takes its colour, radius, size and duration from a token
  or from a step this page names. Change a token in `:root` and its dark twin together, then `tokens.json`.
- **No fixed layout inline.** A `style` prop carries only what is computed at render: a width, an offset, a custom
  property the CSS reads. A fixed grid, alignment or overflow is a class in `theme.css`.
- **Light and dark parity.** Every colour token has a dark value. The avatar tile keeps its fixed Purple
  or Black palette in both themes. `scripts/brand-v2.test.mjs` checks it.

### Neutral surfaces

| Token | Light | Dark | Use |
|---|---|---|---|
| `--bg` | `#ffffff` | `#101010` | the window and the chat canvas |
| `--bg2` | `#f7f7f7` | `#0a0a0a` | the sidebar and recessed ground |
| `--s1` | `#f3f3f3` | `#1a1a1a` | the first raised step: flat cards, inputs |
| `--s2` | `#eaeaea` | `#222222` | the second step: hover on a card, pressed, nested |
| `--s3` | `#dfdfdf` | `#2c2c2c` | the third step: strongest fill, the track of a usage bar |
| `--card18` | `#f9f9f9` | `#151515` | list groups |
| `--pop` | `#ffffff` | `#101010` | menus, popovers and, at 52%, glass sheets |
| `--line` | `rgba(0, 0, 0, 0.07)` | `rgba(255, 255, 255, 0.08)` | hairlines |
| `--line2` | `rgba(0, 0, 0, 0.13)` | `rgba(255, 255, 255, 0.14)` | stronger hairlines, outlines at rest |
| `--t1` | `#141414` | `#f5f5f5` | primary text, active titles, the primary action's fill |
| `--t2` | `#474747` | `#bdbdbd` | secondary text, idle titles |
| `--t3` | `#5e5e5e` | `#999999` | tertiary text, metadata |
| `--quiet` | `#575757` | `#adadad` | muted meta (`.muted`), disabled text |
| `--hov`, `--sel` | `#f3f3f3`, `#ececec` | `#161616`, `#1f1f1f` | hover and selected rows |

Never pure black. Surfaces step by tone; a drop shadow (`--shadow`, `--pop-shadow`) is only for what floats above the
window: menus, popovers, sheets. `--t2`, `--t3` and `--quiet` read at 5:1 or better on every surface and row state in
both themes (`scripts/brand-v2.test.mjs`).

### Violet: the one accent

`--plan` is `#6e56cf` in light and `#a594ff` in dark, with its wash `--planw` (`rgba(110, 86, 207, 0.1)` light,
`rgba(165, 148, 255, 0.15)` dark). Violet means **a person is needed**: a question waiting (`.NeedsYou`), an approval
(`.approval`), a plan ready for a go-ahead, the count of what waits. It also marks where you are and what you can
press: keyboard focus rings, the chosen option in a picker, a file chip's edge on hover, a link in a reply. Text on a
violet fill is `--onplan`. It is never decoration, never
a running state, and no second colour ever competes with it for "needs you".

### Status

| Meaning | Token | Light | Dark |
|---|---|---|---|
| Done, added lines | `--add-text` (text), `--add` (fill) | `#13753c`, `#1fb85c` | `#1fb85c`, `#1fb85c` |
| Failed, removed lines | `--del-text` (text), `--del` (fill) | `#c4311f`, `#f2452e` | `#ff6b57`, `#f2452e` |
| Warning | `--warn` | `#c2410c` | `#fb923c` |
| Running | `--live` wash plus the shimmer on the live line | `rgba(20, 20, 20, 0.03)` | `rgba(245, 245, 245, 0.035)` |

Running is shown by motion on the live line, never by a colour.

### Other palettes

- **Project marks**: ten tones, `--mark-slate` to `--mark-cyan`, one per project, tuned per theme.
- **Charts** in inline visuals: `--chart-1` to `--chart-6` (the first is `--plan`).
- **Usage**: the provider colours in the Usage blueprint, with `--mark-slate` for an unknown provider.
- **Effort**: one fade, rose into violet into indigo (`--effort-start`, `--effort-mid`, `--effort-end`, which follow
  `--mark-rose`, `--mark-violet` and `--mark-indigo`), the same at every level.

Every visible text passes WCAG AA against the surface it actually sits on, in both themes: 4.5:1 for body text, 3:1 for
large text and controls. On glass, measure against the colour the glass composites to over the lightest and the
darkest page it can float over.

## Pilots

A Pilot is drawn as a geometric silhouette with two eyes, on a 100 by 100 grid, never as a letter or a photo.

- **Ten shapes**, in `desktop/src/bots.json`: lozenge, orb, block, diamond, hexagon, octagon, capsule, pentagon, prism,
  chevron. A Pilot without a chosen shape gets one from its id, so it looks the same on every screen and computer.
- **Ten colours** are available when creating and editing a Pilot. Blue, Green and Orange keep their
  original indices, followed by Amber, Rose, Cyan, Moss, Slate, Navy and Jade. Each uses a theme token.
  The sidebar draws the mark at 36 px.
- **Moods move the eyes and body**, not the colour: idle, working (reading, writing, searching, handing off), waiting
  (a small cue at the top right) and a short happy hop when work finishes.
- People are never drawn as Pilots: a person keeps their own avatar.
- **What a Pilot runs can wear its colour.** Its colour class also sets `--pilot`, so the motion that says it runs (the
  Review tool's ripple, live Ring and shimmer band) is in the colour of who runs it. Running is still shown by motion,
  never by a colour alone, and violet stays for a person needed.

| Part | Selector | `theme.css` sets |
|---|---|---|
| A Pilot's colour, for what it runs | `.color0` | `--pilot: var(--mark-azure)` |
| Its mark, drawn in it | `.bot[class*="color"]` | `color: var(--pilot)` |

## The mark

The orbital aperture, `docs/design/v2/brand/orbital-aperture.svg`, is drawn in `currentColor` on a 100 by 100 grid.
For an icon tile use `orbital-aperture-tile-light.svg` or `orbital-aperture-tile-dark.svg` (1024 px, radius 236).
Never recolour it with an accent, stretch it or add effects. The grain draws it in its dots at 0% (below).

## The grain

The grain is the app's one material: the effort track's soft round dots on an even grid, in one ink. It measures what
is read live, beside the words it measures; it never decorates. `theme.css` draws it as `.grain` on an empty element,
set by its amount (what is read, `--amount: 0.4` inline), its pitch and its ink.

- **One grain.** Every dot is the effort track's own, solid to a fifth of the pitch with a soft edge; a cell is a
  whole number of device pixels (`--cell`), so the grid stays even at any scale.
- **Two pitches.** 4 px, and 6 px for display (`--pitch: 6`). 3 px only where the grain is dense, as in a fill.
- **The amount fills it.** To half, dots light in Bayer order over a faint ghost grid; past half they grow, meet by
  three quarters and close.
- **From the mark to solid.** At 0% a field at least 48 px each way draws the orbital aperture in its dots, which hand
  over to the grain in reverse Bayer order by 25%; a meter or a strip at 0% is its ghost grid. At 100% it is one solid
  fill with no dots.
- **One ink.** `--t1` while running, `--t3` once finished. Usage bars keep their provider's colour as a solid fill,
  never as grain.
- **The ripple runs only while work runs** (`data-running`): 24 px bands every 3.2 s ease each dot, as on the effort
  track, and no dot switches on or off. Done (`data-done`) stops it and closes the dots into solid over `--t-fold` on
  `--soft`, then holds still.
- **Beside words, never behind them**, and never on a Pilot. With reduced motion it holds a still frame.

Use it for a running meter's fill, an activity strip beside a run or a server, ghost rows while a section loads and the
mark in an empty section. Never on the rail, the header, the composer, buttons or usage bars.

| Part | Selector | `theme.css` sets |
|---|---|---|
| The grain | `.grain` | `--pitch: 4`, `--amount: 0.5`, `--ink: var(--t1)`, `container-type: size`, `background-size: calc(4 * var(--span)) calc(4 * var(--span))` |
| The grain while work runs | `.grain[data-running]` | `animation: ripple 3.2s linear infinite` |
| The grain once done | `.grain[data-done]` | `--ink: var(--t3)`, `mask-image: none`, `animation: none` |
| Its close into solid | `.grain[data-done]::before` | `background: var(--ink)`, `transition: opacity var(--t-fold) var(--soft)` |
| The mark at 0% | `.grain::after` | `mask: url("../../docs/design/v2/brand/orbital-aperture.svg") center / contain no-repeat content-box` |
| The effort track's grain | `.effortTrack .fill > i::after` | `--pitch: 3`, `--amount: 0.5`, `--ink: color-mix(in srgb, var(--bg) 34%, transparent)`, `animation: ripple 3.2s linear infinite` |

## Spacing

- Gaps inside a group run 2 to 12 px, 8 px by default; sections sit 16 to 28 px apart. Lines come only where space
  cannot carry the grouping (list groups).
- Widths: sidebar `--lw` 304 px, chat column `--cw` 800 px, side panel `--pw` 456 px.

## Motion

| Token | Value | For |
|---|---|---|
| `--t-press` | 60 ms | the press of a button |
| `--t-out` | 100 ms | exits |
| `--t-hover`, `--fast` | 120 ms | hover washes, focus |
| `--t-menu` | 160 ms | menus and popovers |
| `--t-panel`, `--med` | 200 ms | panels |
| `--t-fold` | 220 ms | folding a section |
| `--t-sheet` | 240 ms | sheets, the effort knob landing |
| `--t-snap` | 380 ms | a split snapping into place |
| `--t-drawer` | 420 ms | the drawer, on `--drawer` |
| `--t-spin` | 560 ms | one turn of a spinner |

- Curves: `--ease` and `--easeout` for entrances and exits, `--glide` (ease in and out) only for travel across the
  screen, `--spring` (one 4% overshoot), `--soft` and `--settle` (no overshoot) for things that settle, `--linear` only
  for loops. Nothing eases in.
- The more often something happens, the faster it is: what you do a hundred times a day (menus by keyboard, switching
  tabs) is instant.
- Only work that is actually running animates. Nothing waiting on a person moves.

### Smooth on the GPU

- **Move with transform and opacity.** A moving part is a layer slid by `transform` (the effort track's knob, fill
  and fade, the Overview drawer), so a drag never lays the page out again. The one animated layout property is a
  split's snap (`flex-grow`), which runs once after the drag ends.
- **A drag runs at the display's rate** (120 fps on a 120 Hz screen): while a drag holds, every transition on what it
  moves is off, so the part tracks the pointer each frame; the eased landing runs on release.
- **Loops are pure CSS.** The shimmer on the one line happening now is a CSS animation of a gradient's position,
  clipped to the words, 2.4 s and linear; low power steps it at 20 fps. No JavaScript timer drives a loop. The band
  peaks at `--t1` and ebbs only halfway to `--t2` (an even mix of the two, set on `.shimmer`), so the running words read at 12:1 or more in light and
  dark, never fainter than the settled lines above them.
- **A live run stays open.** Narration has the same size and contrast as the reply. Consecutive reads and
  completed commands form separate groups that open to their steps. A running command stays on its own line.
  When the turn ends, one "Worked for" line opens the steps and short progress notes in order. Reports, previews,
  cards and the final reply stay visible in their original places, even when more checks follow.
- **Live glyphs** are 14 px dot-matrix reels stepped by a composited transform (`desktop/src/motion.ts`), one per
  meaning: Ring for working and running, Wave for thinking, Dots for searching, Ping for waiting on another thread.
  Nothing else spins.
- **The waiting line** is a flat card: the Ring, the shimmering count ("Waiting on 2 subagents"), the newest model's
  name in Geist Mono, its task, how long it has waited in tabular figures, then Details and Stop. A command the turn
  still runs takes the same line with the still terminal glyph, "Waiting" and the command in Geist Mono. Details opens
  Background work, a floating panel: each piece of work with its state and clock, its whole command or task on a quiet
  `--s1` code surface, then Open (a side thread), Copy and Stop. A Pilot's DM shows the same line, in place of its
  shimmering phase, for a command its turn still runs.
- **A bubble rises in once.** In a DM or channel, a bubble that arrives while the conversation is open rises and fades
  in over `--med` on `--settle`, as does the live block when a turn starts; what was there when it opened, and every
  redraw or poll after, stays still. Once the reply streams in, its byline carries the Pilot's mark and the live line
  under it takes the Ring. When the turn ends, the live block folds away over `--t-fold`, so the reply above it
  settles instead of dropping.
- **Reduced motion** turns every animation and transition off (`prefers-reduced-motion: reduce`); the shimmer's words
  hold the peak ink.

| Part | Selector | `theme.css` sets |
|---|---|---|
| The shimmer | `.shimmer` | `--sweep: 2400ms`, `animation: sweep var(--sweep) linear infinite`, `background-clip: text` |
| The shimmer in low power | `:root[data-motion="low"] .shimmer` | `animation-timing-function: steps(48)` |
| A bubble arriving | `.conversation [data-rise]` | `animation: enter var(--med) var(--settle)` |
| A Pilot's live block folding away | `.pilotLive[data-leaving]` | `interpolate-size: allow-keywords`, `animation: leave var(--t-fold) var(--soft) forwards` |
| Reduced motion | `*` | `animation: none !important`, `transition: none !important` |
| The effort track | `.effortTrack` | `height: 28px`, `border-radius: var(--pill)`, `background: var(--s2)`, `touch-action: none` |
| The effort fade | `.effortTrack .fill > i::before` | `background: linear-gradient(in oklch 90deg, var(--effort-start), var(--effort-mid) 60%, var(--effort-end))`, `will-change: transform`, `transition: transform var(--t-sheet) var(--soft)` |
| The knob | `.effortTrack .knob` | `will-change: transform`, `border-radius: 50%` |
| The knob while dragged | `.effortTrack[data-drag] .knob` | `transition: none` |
| A split's snap | `.split[data-snapping]:not([data-resizing]) > [data-panel]` | `transition: flex-grow var(--t-snap) var(--soft)` |
| The Overview drawer | `.overview[data-drawer]` | `transition: transform var(--t-drawer) var(--drawer), opacity var(--t-drawer) var(--drawer), box-shadow var(--t-drawer) var(--drawer)` |

## Where things live

The window is a set of regions, each with one job. A screen may move a region, fold it or swap what fills it, but an
element only ever appears in the regions its row allows. Place by role, not by pixel: a redesign that keeps these rows
keeps the brand.

| Region | Its job | Holds | Never holds |
|---|---|---|---|
| Rail | where you are | section glyphs, the workspace tile, update, plan left, search, Settings, account | text labels, counts other than plan left, a second accent |
| Sidebar | what exists | shelves of rows (Pinned, Active, Settled), its title and four glyph actions | cards, banners, forms, a composer |
| Header | what this is | the title (and a notice in its place), history arrows, the view's actions as plain buttons | a washed action, a pill, a second title, anything under the window controls |
| Canvas | what happened | turns, bubbles, flat cards, launchers, the waiting line, a question floating over the composer | list groups, glass, a floating panel that stays |
| Composer zone | what to do next | one composer, its context chips above (a new chat), its foot below: branch, plan left, context | a permission pill, provider logos, a second send |
| Side panel | the work itself | tool tabs (Files, Changes, Review, Terminal, Browser), or the Overview | chat, a composer other than a side thread's |
| Overview | the state of the run | translucent flat cards: Environment, Changed, Agents, Context, Plan usage | dividers, cards in cards, colour pills around icons |
| Floating layer | one choice now | menus, the model picker, dialogs, the Settings sheet, glass sheets, notices | pages of content, nested floating panels |

### Where each element may appear

| Element | Shape | Lives in | Never in |
|---|---|---|---|
| Composer | a pill at one line in a thread (22 px), a 16 px box in a new chat | composer zone, a side thread | the header, a floating panel, the sidebar |
| Model and effort trigger | one pill: model in `--t1`, effort in `--t3` | the composer's right end | the header, Settings, a second copy anywhere |
| Speed list | menu rows under Speed: Default, then the speeds the model's CLI advertises, each with what it does; a check on the chosen one | the model picker under the effort track, only when the model offers speeds | the composer, a second track, the Pilot editor |
| Context chip | plain glyph and word, a caret if it opens a menu, a switch if it toggles | above a new chat's composer | inside the composer, in a thread once it started |
| Washed action | `button.sq`, 2 px | glass, the canvas, Settings, empty states | the header, a sidebar row, a menu |
| Row action | `button.sq.row`, 32 px | list group rows, notices | the canvas's flow |
| Plain button | 8 px, no fill at rest | the header, toolbars, the composer's foot, rows | as the one primary of a surface |
| Pill | half its height | the composer, the effort track, switches, the round send, artifact launchers | standalone actions, headers, labels around icons |
| Status glyph | Ring, Wave, Dots, Ping, 14 px | a row's meta, the waiting line, Agents, the live line | buttons, titles, decoration; more than three in view |
| Violet | `--plan` | Needs you, an approval, a plan ready, focus, the chosen option, a link in a reply | running, success, decoration, an icon that only labels |
| Usage bar | 8 px, 2 px corners, one colour per provider, an even-pace tick | Limits, popovers, the Overview, a provider's heading in the model list | the composer's foot, a grid of squares, the rail, a second colour per provider |
| Rail rings | concentric rings, one per reporting plan (the three with least left past three), filled clockwise from the top in the provider's colour; figures stay in the card | the rail | anywhere else |
| Foot gauge | a 1 px line under its reading, a 4 px pace mark | the composer's foot: plan left, context | a thick bar, a fill that competes with the composer |
| Approval | a flat card: what it asks in bold, the call in mono, then Decline, Always allow and one solid Approve at the right | the thread's flow, where the turn asks | floating, glass, the header, a toast |
| Question | a floating panel just over the composer: Question and its step, the prompt, answers as 40 px tiles, Decline and one solid Send answers | over the composer, one at a time | the flow, a dialog, two at once |
| Notice | a 28 px glass line | in place of the thread title | floating over the page, stacked |
| Menu | a 12 px floating panel | anchored to the control that opened it | holding a form, a second menu inside it |

- A new element picks its region first, then its surface (the six above), then its tokens. If no region's job fits,
  the element is probably a Settings row or nothing at all.
- An element keeps its shape in every region it may appear in: the composer is the same pill in a thread and a side
  thread, a usage bar is 8 px in Limits and in a popover. A meter that must stay quiet is its own element with its own
  shape: the rail's rings, the foot gauge at 1 px.
- Motion follows the element, not the region: a Ring means working wherever it sits, and nothing that waits on a
  person moves.

## Component blueprints

### Control Plane

- Control opens on one summary line (running, needs you, scheduled, PRs open, plan left, each with its glyph; never
  tiles) and a timeline: a flat card with a lane per computer, this one first. In a lane, a project's coding threads sit
  together in the sidebar's project order under its mark and name; space separates blocks, no lines.
- A thread keeps its own row, 26 px: its project mark and title over a 6 px bar with 2 px corners, later turns on the
  same row. Running is the grain drifting toward now on `--t-loop` (at most three bars move), done a quiet fill, failed
  ends on a 2 px `--del-text` edge, scheduled is a dashed ghost. A person needed is a still 2 px violet tick with a
  `--planw` wash to now; once answered it turns `--t3`. A Pilot's mark shows only where a Pilot ran the work.
- It scales: a lane shows at most four rows and folds the rest behind "N more"; more than three threads of one project
  fold to one row; an idle computer is one line; finished turns before the window drop off; zoom is 1 h, 6 h or 24 h.
- The Control Plane page lists what needs a person, remote jobs and memory health in list groups. A row leads with
  its glyph (the shield in `--plan` for a request), then its title over one line of muted meta; its actions sit on the
  right.
- Do: one list group per section, a heading above it with its count, an empty state in one line ("Nothing waiting for
  you.").
- Don't: a card per row, a border on a row, a second accent for "needs you", a chart in a list group.

### Overview

- The Overview (Environment, Output, Agents, Context, Plan Usage) is a column of translucent flat cards, 12 px apart,
  with 28 px rows inside. Docked it sits on the canvas; as a drawer it is a floating panel that slides in by transform.
- Changes live under the branch in Environment: up to three files with their +/-, then "Review all N". Output lists
  the servers and commands still running, in Geist Mono, each with its last line. Plan Usage shows only the plan the
  thread draws on, and none when nothing matches. A plain `--t2` sentence sums the thread up when the panel is tall
  enough (a container query, never a measurement in script).
- Don't: dividers between sections, a second level of cards, colour pills around monochrome server and command icons.

### Code review

- The Review tool opens on a brief: one flat card of 28 px rows (scope, checks, the Reviewer Pilot and its model, the
  time it may take, and that it changes nothing), then one solid Start review.
- The change is a map: a tile per changed file, grouped by folder, as wide as its changed lines on one scale, its added
  share over its removed share in `--add-text` and `--del-text` tints. The project's mark shows once, beside the branch.
- Grain is progress, on the app's dot grid (`--dots`, `--cell`): faint dots not read, the effort track's ripple in the
  Reviewer's colour while it reads, a solid tint once read, slid in by transform. Pressing a tile shows that file's
  findings; it is a button, so the keyboard reaches it.
- Severity is a word in its colour, never a chip: Must fix `--del-text`, Worth a look `--warn`, Note `--t3`, and its
  mark on the map the same. Findings are flat `--s1` cards, `--s2` on hover; a fixed or dismissed one drops to the
  panel's ground.
- Done is one sentence and one solid action; a fix shows as steps over the same map; a stop keeps every finding, says
  why and offers Retry. Nothing on the panel moves while it waits for the person.

### Artifact launchers and panes

- What a turn made opens from a launcher under the reply: a split pill at least 40 px tall, its kind's glyph (16 px,
  `--t2`) and its title in 13 px Geist 500, 10 by 16 px padding, 8 px apart, 12 px under the last launcher.
- The reply above the launchers keeps 12 px of bottom padding, so reply and launchers read as one block.
- A launcher opens its artifact as a tab in the workbench beside the chat: Browser for a page or an image, Preview
  for the rest. A preview card has 12 px corners, a `--line2` inset edge and a half-scale miniature of the page on top.
- The chevron shares the filename's surface, separated by a single hairline. Each half has its own hover and focus.
  The chevron opens one preview below the entire row, including any wrapped launchers.
- Keep launchers free of shadows and inside the app.

### Usage

- Each plan window is one line: its name, a solid bar of what is left, the percent left (`32% left`) and when it
  resets. The bar is 8 px tall with 2 px corners: an `--s3` track, filled from the left in the provider's colour on the
  compositor. A 2 px `--t1` tick marks what even pace would leave; ahead of pace the figure turns `--warn`, and the
  verdict rides in the row's title. Nothing wraps: the name and the reset shorten first.
- What is left is the number everywhere a plan limit shows: the Limits page, the usage popovers, the composer's footer,
  the rail and the model list, where each provider's heading shows its tightest window once, never a bar per model. A
  context window still reads as how full it is.
- Three weights, one per place. The 8 px bar is for where you read usage: Limits, popovers, the Overview and a
  provider's heading in the model list. The rail keeps its rings. The composer's foot keeps a 1 px line under each
  reading, with a dotted 4 px pace mark, so the foot never competes with what you type.
- Provider colours: Claude `--u0`, Codex `--add-text`, Gemini `--mark-azure`, Antigravity `--mark-cyan`. The same
  colour marks the provider everywhere its usage shows.
- Daily tokens are solid columns, one per day on one scale, a segment per model; the past 24 hours is one bar split by
  model.
- On Tokens, Breakdown switches between Model, Account and Day. This computer labels the scope. Account shows
  each active account's provider, API estimate, share and tokens for the selected range. Unknown prices read Unpriced.
- Each Run on row gives the computer's state (Online in `--add-text`, or when it went offline) and what runs there now
  (a Ring and the thread's title). An offline computer stays listed, dimmed, and cannot be chosen.
- A computer's memory, in the Run on menu, is a 4 px `--t2` bar under its reading (`6.2 of 16 GB`): neutral, never a
  provider's colour, `--warn` past 85% in use. A computer that is offline or never sent its memory shows no bar.
- The rail shows only concentric rings, one per reporting plan, filled clockwise from the top in the same provider
  colour as the bars. Each shows the weekly quota left, falling back to the tightest remaining window when no
  weekly reading is available. When more than three plans report, show the three with the least left.
- Hover or keyboard focus shows every reporting account. Put weekly first, with provider-coloured bars, the percent
  left and compact reset times such as `4d 11h`. The tick shows pace. A click pins the panel, which includes **Open Usage**.
- Detailed usage shows thick numbers and solid bars, not prose. Don't: a grid of squares, a second line under a limit, a
  percentage without its bar, a second colour for one provider, an explanatory paragraph.

### Inline file chips and links

- Inline code that names a file the open project lists draws as a chip that opens the file in Files. At rest it is
  the inline code chip (`--s1`, 5 px corners, a `--line` edge, 0.86em Geist Mono) with its file's format mark in `--t3`
  before the name; on hover it steps to `--s2` with a `--plan` edge.
- Anything the project does not list, anything outside it, a URI and an ambiguous name stay plain code. Code is never
  a link: a command or an address inside it stays code.
- A link in a reply that names something wears a 1em mark of what it opens before its words, in the link's colour: a
  GitHub page (the GitHub mark), a file by its format (Markdown, code, picture, PDF, table, JSON, notebook, film,
  sound or a plain file; Phosphor Regular) and a folder. Written as its own address it reads as the short name:
  `PR #480`, `Issue #12`, a commit's seven characters, `owner/repo`, a file's name with its line. The whole target shows
  on hover and on keyboard focus, and a copy gives back the address as written. Only the icon takes the format
  colour. GitHub uses azure, Markdown jade, code cyan, tables moss, images violet and PDFs rose.
- A link whose words name another host than the one it opens, with a name before `@`, or with a host in look-alike
  letters shows the host it opens beside its words in Geist Mono `--warn`. Only `github.com` itself wears the GitHub
  mark. Formatting the words as code or emphasis keeps the warning visible. The warning stays out of copied text.
  Folders and files outside the project use `--t3` and a dotted underline while unavailable. A plain web link keeps no mark.

### Settings and live views

- **Settings** is a floating panel over a veil: at most 980 by 680 px, 18 px corners, a 228 px page list on the left,
  list groups on the right. It holds what stays set: General, Appearance, Providers, Computers & Mesh, Approvals,
  Pilots and Keybinds. Its menus layer above it
  (`.menu` at 70 over the sheet's 55).
- **Live views** (the chat, the Overview, the usage strip under the composer) sit on the canvas and show state as it
  changes. Their actions act on the thing in front of you (Approve, Details, Stop, Open) and never grow a form; a choice
  that stays set lives in Settings, and the live view links to it.
- Multi-step setup (add a provider, create a Pilot) asks one question per screen.

### Window chrome

- **macOS:** the traffic lights sit in a 48 px strip of their own (`--mac-bar`) at the window's top left, centred by
  `trafficLightPosition` (16, 18) in `desktop/main.cjs`. The rail starts under the strip, the strip drags the window,
  and the sidebar's title starts 28 px in, past the lights. The rail's divider starts below the strip. The
  pane edge also clears the strip while the sidebar snaps open or closed. A sidebar folded to nothing reads
  as no sidebar: the strip takes the window's colour, the header's first button starts past the lights, and the
  panes' edge starts under the strip. Nothing sits at the top right.
- **Windows and Linux:** the system's caption buttons draw over a transparent 40 px title bar overlay
  (`titleBarOverlay`); the 48 px header leaves 152 px on its right for them.
- Don't: a custom close, minimise or zoom control; content or a rule under the lights; a coloured title bar.

| Part | Selector | `theme.css` sets |
|---|---|---|
| Control Plane and Settings groups | `.group` | `border-radius: var(--r-card)`, `background: var(--card18)` |
| An Overview row | `.overview .ovRow` | `min-height: 28px`, `height: 28px`, `border-radius: var(--r-sm)` |
| The reply above launchers | `article:has(+ .artifactChipRow)` | `padding-bottom: var(--space-12)` |
| An artifact preview card | `.artifactCard` | `border-radius: var(--r-card)`, `max-width: 420px`, `box-shadow: inset 0 0 0 1px var(--line2)` |
| A plan window's bar | `.quotaBar` | `height: 8px`, `border-radius: 2px`, `background: var(--s3)`, `overflow: hidden` |
| What is left, filled | `.quotaBar > i` | `background: var(--quota)`, `transform: scaleX(var(--fill))`, `transform-origin: left` |
| The even-pace tick | `.quotaPace` | `width: 2px`, `background: var(--t1)` |
| The rail's rings | `.rail .railRings` | `width: calc(2 * var(--space-16))`, `height: calc(2 * var(--space-16))`, `transform: rotate(-90deg)` |
| The foot gauge's line | `.gaugeFill` | `width: var(--fill)`, `height: 1px`, `bottom: 1px` |
| The foot gauge's pace mark | `.gaugePace` | `border-left: 1px dotted var(--t3)` |
| Claude's colour | `.quotaBar[data-provider="claude"]` | `--quota: var(--u0)` |
| Codex's colour | `.quotaBar[data-provider="codex"]` | `--quota: var(--add-text)` |
| Gemini's colour | `.quotaBar[data-provider="gemini"]` | `--quota: var(--mark-azure)` |
| Antigravity's colour | `.quotaBar[data-provider="antigravity"]` | `--quota: var(--mark-cyan)` |
| Plan left in a model list heading | `.planLeft .quotaBar` | `width: 56px` |
| A computer's memory bar | `.memoryBar` | `height: 4px`, `border-radius: 2px`, `background: var(--s3)`, `overflow: hidden` |
| Memory in use, filled | `.memoryBar > i` | `background: var(--t2)`, `transform: scaleX(var(--fill, 0))`, `transform-origin: left` |
| Memory nearly full | `.computerMemory[data-warn] .memoryBar > i` | `background: var(--warn)` |
| A file chip at rest | `article .fileRef` | `display: inline`, `border: 0`, `background: none`, `font: inherit` |
| A file chip on hover | `article .fileRef:hover > code` | `background: var(--s2)`, `box-shadow: inset 0 0 0 1px var(--plan)` |
| A link's or a chip's mark | `article .linkMark` | `width: 1em`, `height: 1em`, `margin-right: 0.25em`, `vertical-align: -0.125em` |
| A chip's mark ink | `article .chipMark` | `color: var(--format-ink, var(--mark-slate))` |
| The host a link really opens | `article .linkHost` | `margin-left: var(--space-6)`, `font: var(--f12) var(--mono)`, `color: var(--warn)` |
| A file link out of the project | `article .mdLink[aria-disabled="true"]` | `color: var(--t3)`, `text-decoration-style: dotted` |
| The focus ring | `button:focus-visible` | `outline: 1.5px solid var(--plan)`, `outline-offset: 2px` |
| A reply link's focus ring | `article a:focus-visible` | `outline: 1.5px solid var(--plan)`, `outline-offset: 2px` |
| macOS: the rail under the lights | `:root[data-platform="macos"] .rail` | `padding-top: var(--mac-bar)`, `border-right: 0` |
| macOS: the rail divider | `:root[data-platform="macos"] .rail::after` | `inset: var(--mac-bar) 0 0 auto`, `border-right: 1px solid var(--line)` |
| macOS: the strip that drags | `:root[data-platform="macos"] .rail::before` | `inset: 0 -1px auto 0`, `height: var(--mac-bar)`, `background: var(--bg2)`, `-webkit-app-region: drag` |
| macOS: the strip with no sidebar | `:root[data-platform="macos"] .shell:not(:has(.sidebar)) .rail::before` | `background: var(--bg)` |
| macOS: the strip beside a folded sidebar | `:root[data-platform="macos"] .shell:has(.split > .edge[aria-valuenow="0"]) .rail::before` | `background: var(--bg)` |
| macOS: a folded sidebar's edge | `:root[data-platform="macos"] .split > .edge[aria-valuenow="0"]` | `clip-path: inset(var(--mac-bar) 0 0)` |
| macOS: the header beside a folded sidebar | `:root[data-platform="macos"] .shell:has(.split > .edge[aria-valuenow="0"]) header` | `padding-left: 28px` |
| macOS: the sidebar's title | `:root[data-platform="macos"] .sidebar > .line` | `padding-left: 28px` |
| The header, room for caption buttons | `header` | `height: 48px`, `padding: 0 152px 0 12px` |
| macOS: no caption buttons | `:root[data-platform="macos"] header` | `padding-right: 12px` |

### Notices

- Only three things are a notice: Undo after Settle, Archive or an import of threads, a thread or a room that needs
  the person, and what went wrong out of their sight. A finished or failed thread, a new message and a connector that
  connected say so on their own rows; an error in the composer stays under it (`role="alert"`). Code reaches a notice
  only through `notice.undo`, `notice.needsYou` and `notice.background` (`message_base.tsx`), each id with its one
  kind (`desktop/test/notices.test.tsx`).
- One at a time. A notice is a one-line pill, 28 px high, of the update sheet's glass (`.toast`): the same thin fill,
  blur, hairline edge, 4 px corners and Geist 500 at -0.02em, with no note under it. Every kind is one line: one too
  long for its place ends in an ellipsis, and its whole text is the line's text and title.
- It replaces the thread title in the top bar, with the sidebar open or folded: only the title's text steps aside
  while it shows and comes back when it leaves. The title's box is there with or without a notice, so a notice covers
  no control (Settle, the bar's buttons, Compose and the sidebar stay visible, focusable and clickable) and moves
  nothing. It starts where the title does, as wide as the title's box and at most 360 px, level with the bar's middle.
  The bar still drags the window; only the notice takes the pointer. It has no swipe. A narrow bar (720 px or less)
  shows its labelled buttons as glyphs alone, each keeping its name as its tooltip, so the title keeps room.
- A title's box under 160 px (a 760 px window with the sidebar open, or 940 px beside a 440 px sidebar) shows the
  notice as its glyph alone, 28 px at most and focusable, violet only for Needs you. A notice with an action is that
  action in its shape (Undo's arrow, Needs you's bubble), the same button as with room, its word its name and tooltip;
  one without wears its kind's glyph. One measure decides it, not a width rule. The line stays in the live region, out
  of sight.
- A line cut short ends in an ellipsis. Its whole text opens in a small sheet just below the bar while the notice has
  focus (Tab) or the pointer, or on a click. The sheet holds words only: the action stays in the notice, in one place
  and in focus at every width. The sheet reaches no further than the chat pane, never over the tools pane. Esc closes
  it wherever focus is; screen readers read the whole line from the live region.
- Undo is the plain line. A person needed wears the Needs you glyph in violet, the only violet notice; what went wrong
  wears Failed in `--bad`. An action (Undo, Open) is a washed row action at the line's end, and the kit's ghost close
  button follows it.
- A newer notice replaces the one showing. Asks within four seconds of each other read as one: "3 threads need you". A
  notice with an action stays at least six seconds; what went wrong stays twice a notice's time, at least eight
  seconds. One under the pointer holds.
- It rises 8 px and fades in at `--t-sheet`, eased out, and leaves at `--t-menu`, inside the bar.
- While the window is away (unfocused, hidden or minimised) no notice shows, an error included: what must not be
  missed is state on its own screen. Focus is read again just before a notice shows, and the window losing focus takes
  the notice in front away. What moved is an OS notification instead, in plain words: no Markdown, no line
  breaks, no sender its title already names. One per thread, withdrawn when the window comes back; a click brings the
  window forward on it.

| Part | Selector | `theme.css` sets |
|---|---|---|
| A notice | `.toast` | `min-height: 28px`, `padding: 0 2px 0 8px`, `border-radius: var(--r-xs)`, `border: 1px solid color-mix(in srgb, var(--t1) 7%, transparent)`, `background: color-mix(in srgb, var(--pop) 52%, transparent)`, `backdrop-filter: blur(40px) saturate(1.8)`, `box-shadow: var(--pop-shadow)`, `font-size: var(--f12)`, `font-weight: 500`, `letter-spacing: -0.02em` |
| Its line | `.toastTitle` | `white-space: nowrap`, `text-overflow: ellipsis` |
| A person needed | `.toast.needsYou .toastIcon` | `color: var(--plan)` |
| What went wrong | `.toast.background .toastIcon` | `color: var(--bad)` |
| Coming in | `[data-sonner-toast].toast` | `transition: transform var(--t-sheet) var(--easeout), opacity var(--t-sheet) var(--easeout)` |
| Going | `[data-sonner-toast].toast[data-removed="true"]` | `transition-duration: var(--t-menu)` |
| The title's box, its place | `.noticeSlot` | `position: relative`, `align-self: stretch`, `min-width: 0` |
| In place of the title | `.noticeSlot [data-sonner-toaster][data-sonner-theme]` | `position: absolute`, `left: 0`, `bottom: calc(50% - var(--front-toast-height) / 2)`, `width: min(360px, 100%)` |
| The whole line, on request | `.toastFull` | `top: calc(100% + var(--space-10) + var(--space-4))`, `max-width: min(480px, var(--sheet-room, 480px) - var(--space-8))`, `background: var(--pop)`, `box-shadow: var(--pop-shadow)` |
| The notice as its glyph | `.noticeSlot [data-sonner-toast][data-glyph]` | `width: min(28px, 100cqw)`, `padding: 0` |
| Its line, as a glyph | `.noticeSlot [data-sonner-toast][data-glyph] .toastBody` | `clip-path: inset(50%)` |
| An inline error | `[role="alert"]` | `color: var(--del-text)` |

### Anti-patterns

| Don't | Do |
|---|---|
| A border or a shadow on a flat card | Opaque `--s1`, no edge; let the tone step carry it |
| A card inside a card, or boxed rows on glass | One level; rows loose on the surface, apart by space |
| A pill-shaped or outlined primary in a new screen | `button.sq.solid`, 2 px corners, borderless |
| Blur on something that does not float | Blur only on glass sheets and washed actions |
| Violet for running, or a second "needs you" colour | Motion on the live line; violet only for a person needed |
| A raw hex in TypeScript, or a fixed layout in `style` | `var(--token)` or a class in `theme.css` |
| Animating width, height, top or left; a transition during a drag | `transform` and `opacity`; transitions off while dragging |
| A JavaScript timer driving a shimmer or a spinner | A CSS animation, or a reel stepped by transform |
| A middle dot between two words | A gap, or `/` in a path |
| A notice that floats over the page, hides a control or moves anything, or one for news its row already shows | One line in place of the thread title, only for Undo, a person needed or what went wrong; the error in place |
| Ease-in, or a tween over 300 ms for something done often | `--easeout` at the token for how often it happens |

## To build

Designs approved from prototypes, not yet in the app. Each was rated, refined against main and kept to this page's
tokens and surfaces. Build it to these rules; when it ships, give its parts blueprint rows above and take its entry out
of this section. The brand book's To build chapter shows each one.

### A lighter Overview

- Keep today's order and cards; make them lighter. No card for the live line: it is already in the chat.
- One plain sentence at the top sums up the thread when the panel has room, and hides when it does not.
- Environment holds what changed: the branch row with its counts opens Changes, then up to three files with theirs,
  then Review all.
- Output: what the run keeps running and what it printed (a server, a preview, a long command), with its last line,
  matters more than a list of files.
- Agents stays the list of sessions running.
- Plan usage shows only the plan this thread's model draws on, never every plan; no match shows nothing.

### Agent plan in a run (a pitch for the streaming work)

- The engine already carries an agent's plan as one whole-list `plan` event (`docs/CORE-API.md`): Claude Code's
  `TodoWrite`, or its `TaskCreate` and `TaskUpdate` calls folded into one list; Codex's `turn/plan/updated`; an ACP
  agent's `plan`. It is stored with the thread like a step. The desktop does not draw it yet.
- Draw it only when the agent writes one, as one "Updated the plan" row among the steps with "3 of 5 done" at its
  right and the agent's list under it, updated in place. Nova never makes a plan of its own.
- A done item is a check in `--t3`, the one in hand `--t1` with a half circle, the rest open circles. It holds still.
- The rest of a run stays as the streaming work draws it. A violet line under a finished run for a pull request to
  review is welcome but not required.

### Dither material

- One grain: the effort track's soft round dots on an even grid, in one ink. It measures what is read live; it never
  decorates.
- Two pitches: 4 px, and 6 px for display. 3 px only where the grain is dense, as in a fill.
- The amount fills it: to half, dots light in Bayer order; past half they grow, meet and close.
- From the mark to solid: at 0% the grain draws the orbital aperture; at 100% it is one solid fill with no dots.
- One ink: `--t1` while running, `--t3` once finished. Usage bars keep their provider's colour as a solid fill, never
  as grain.
- The ripple runs only while work runs: 24 px bands every 3.2 s ease each dot, as on the effort track; no dot switches
  on or off. Done closes the dots into solid over `--t-fold` on `--soft`, then holds still.
- Beside words, never behind them, and never on a Pilot. With reduced motion it holds a still frame.

### Later: a swarm view

- Agents in orbit is parked. It returns as a swarm view, its own view, where a run's agents and how they are
  orchestrated show at once, and then as the view of a team working together.

## Copy

- Plain words, sentence case, no jargon the person did not choose.
- No middle dots, as above.
- Fictional names only in examples and fixtures.

## Proof standard

A change to how Nova looks, feels or performs ships with proof a reviewer can see without running it. It goes in the
pull request's **Before and after** section.

| The change | The proof | How |
|---|---|---|
| A UI fix or a new screen | Screenshots before and after: the same screen at the same window size, light and dark | `node scripts/desktop-check.mjs` or `npm run capture --prefix desktop`, into `target/proof/desktop/shots/` |
| How a flow or an interaction feels | A short video (under 30 s) of the flow before and after, at the same window size | A screen recording of the isolated launch (`SEQUENCE_DEBUG_PROFILE` and its own `SEQUENCE_DATA`) |
| Performance or any other number | A chart of the metric before and after, the same machine and the same number of runs, the numbers in a table under it | `npm run perf --prefix desktop` (cold launch, idle memory, frame pacing) |

Look at every shot before you attach it. A screenshot nobody looked at is not proof.

## Checking a change

- Use a token, never a raw colour, size or duration, in a screen.
- Pick the surface from the grammar above; add a blueprint row when you add a part another screen should copy.
- Shoot every screen you touch in light and dark and look at both.
- `node --test scripts/brand-v2.test.mjs` keeps `tokens.json`, the blueprint rows and this page equal to `theme.css`.
- `node scripts/v2-checks.mjs --strict` and `cargo nextest run -p seq-guards --locked` keep the rest of the v2 rules
  and the middle-dot guard green.
