# Nova v2 brand book

This is the canonical brand book for the Nova desktop app (Electron + React in `desktop/`, the Rust engine behind it).
Read it before you design, review or build any Nova screen. The values live in code:

| What | Where |
|---|---|
| Every colour, radius, size, duration and curve | `desktop/src/theme.css`: `:root` (light) and `:root[data-theme="dark"]` (dark) |
| The same tokens as data, checked against the CSS | [`tokens.json`](tokens.json) (`scripts/brand-v2.test.mjs` fails when they drift) |
| The ten Pilot shapes | `desktop/src/bots.json` (`shapes`), drawn by `Bot` in `desktop/src/roster.tsx` |
| The fonts | `desktop/src/fonts/Geist.ttf`, `desktop/src/fonts/GeistMono.ttf` |
| The mark | `docs/design/v2/brand/orbital-aperture.svg`, with light and dark tiles beside it |
| The living reference | `docs/design/v2/brand-book.html` and `docs/design/v2/round-18.html` |
| The rules as a skill | `.claude/skills/nova-design/SKILL.md` |

When this page and `theme.css` disagree, `theme.css` is right: fix this page in the same change. The marketing site keeps
its own book in `docs/brand/concepts/good-company/` (the site's tests read it); it does not govern the app.

## Principles

1. **Quiet canvas, one accent.** Most of the screen is neutral. Colour means something; it is never decoration.
2. **Space before lines.** Separate with whitespace first, hairlines second, shadows only for what floats.
3. **Motion explains, then gets out of the way.** Short, eased out, and nothing moves while it waits on a person.
4. **Same thing, same look.** One glyph, one colour and one word per concept, everywhere it appears.

## Typography

- **Geist** for every interface word: `--sans` (`"Geist", system-ui, sans-serif`). Weights 400, 500 and 600, and 450
  where round 18 sets it (idle row titles, quiet step lines). No Thin, Light or Black.
- **Geist Mono** only for code, diffs, paths, commands and terminal output: `--mono`. The terminal is `--term-size`
  (13 px).
- Sizes: `--f11` 11 px, `--f12` 12 px, `--f13` 13 px (body, line height 1.5), `--f14` 14 px. Four to six sizes per view.
- Numbers that change or line up in columns use `font-variant-numeric: tabular-nums` (the body sets it).
- Both fonts ship with the app and load with `font-display: block`, so text never flashes in a fallback face.

## Colour

### Neutral surfaces

| Token | Light | Dark | Use |
|---|---|---|---|
| `--bg` | `#ffffff` | `#141414` | the window and the chat canvas |
| `--bg2` | `#f7f7f7` | `#0e0e0e` | the sidebar and recessed ground |
| `--s1` | `#f3f3f3` | `#1f1f1f` | the first raised step: cards, inputs |
| `--s2` | `#eaeaea` | `#262626` | the second step: pressed, nested |
| `--s3` | `#dfdfdf` | `#303030` | the third step: strongest fill |
| `--line` | `rgba(0, 0, 0, 0.07)` | `rgba(255, 255, 255, 0.07)` | hairlines |
| `--line2` | `rgba(0, 0, 0, 0.13)` | `rgba(255, 255, 255, 0.13)` | stronger hairlines, outlines at rest |
| `--t1` | `#141414` | `#f5f5f5` | primary text, active titles, primary buttons' fill |
| `--t2` | `#525252` | `#b0b0b0` | secondary text, idle titles |
| `--t3` | `#6e6e6e` | `#878787` | tertiary text, metadata |
| `--hov`, `--sel` | `#f3f3f3`, `#ececec` | `#1b1b1b`, `#242424` | hover and selected rows |

Never pure black. Surfaces step by tone; a drop shadow (`--shadow`, `--pop-shadow`) is only for what floats above the
window: menus, popovers, sheets.

### Violet: the one accent

`--plan` is `#6e56cf` in light and `#a594ff` in dark, with its wash `--planw` (`rgba(110, 86, 207, 0.1)` light,
`rgba(165, 148, 255, 0.15)` dark). Violet means **a person is needed**: a question waiting (`.NeedsYou`), an approval
(`.approval`), a plan ready for a go-ahead, the count of what waits. It also marks where you are: keyboard focus rings
and the chosen option in a picker. It is never decoration, never a running state, and no second colour ever competes
with it for "needs you".

### Status

| Meaning | Token | Light | Dark |
|---|---|---|---|
| Done, added lines | `--add-text` (text), `--add` (fill) | `#13753c`, `#1fb85c` | `#1fb85c`, `#1fb85c` |
| Failed, removed lines | `--del-text` (text), `--del` (fill) | `#c4311f`, `#f2452e` | `#ff6b57`, `#f2452e` |
| Warning | `--warn` | `#c2410c` | `#fb923c` |
| Running | `--live` wash plus the shimmer on the live line | `rgba(20, 20, 20, 0.03)` | `rgba(245, 245, 245, 0.035)` |

Running is shown by motion on the live line, never by a colour. Primary buttons are inverted monochrome: `--t1` fill,
`--bg` text.

### Other palettes

- **Project marks**: ten tones, `--mark-slate` to `--mark-cyan`, one per project, tuned per theme.
- **Charts** in inline visuals: `--chart-1` to `--chart-6` (the first is `--plan`).
- **Usage**: `--u0`, `--u1`, `--u2`, one per provider.

Every visible text passes WCAG AA against the surface it actually sits on, in both themes: 4.5:1 for body text, 3:1 for
large text and controls.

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

## The mark

The orbital aperture, `docs/design/v2/brand/orbital-aperture.svg`, is drawn in `currentColor` on a 100 by 100 grid.
For an icon tile use `orbital-aperture-tile-light.svg` or `orbital-aperture-tile-dark.svg` (1024 px, radius 236).
Never recolour it with an accent, stretch it or add effects.

## Shape and spacing

- Radii: `--r-win` and `--r-cz` 14 px (window, composer), `--r-card` 12 px, `--r-row` and `--r-ctl` 8 px, `--r-sm` 6 px,
  `--r-xs` 4 px, `--pill` 999 px. Nested corners stay concentric: inner radius = max(4 px, outer radius minus padding).
- Gaps inside a group run 2 to 12 px, 8 px by default; sections sit 16 to 28 px apart. Lines come only where space
  cannot carry the grouping.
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
| `--t-sheet` | 240 ms | sheets |
| `--t-snap` | 380 ms | a split snapping into place |
| `--t-drawer` | 420 ms | the drawer, on `--drawer` |
| `--t-spin` | 560 ms | one turn of a spinner |

- Curves: `--ease` and `--easeout` for entrances and exits, `--glide` (ease in and out) only for travel across the
  screen, `--spring` (one 4% overshoot) and `--soft` (no overshoot) for things that settle, `--linear` only for loops.
  Nothing eases in.
- The more often something happens, the faster it is: what you do a hundred times a day (menus by keyboard, switching
  tabs) is instant.
- Only work that is actually running animates. Nothing waiting on a person moves.
- With reduced motion on, every animation and transition is off (`theme.css`, `prefers-reduced-motion: reduce`).

## Copy

- Plain words, sentence case, no jargon the person did not choose.
- **No middle dots (U+00B7)** anywhere: code, docs, CSS or copy. Separate with a gap; use `/` for a path.
  `crates/seq-guards/tests/no_middle_dot.rs` enforces it.
- Fictional names only in examples and fixtures.

## Checking a change

- Use a token, never a raw colour, size or duration, in a screen.
- Shoot every screen you touch in light and dark (`npm run capture --prefix desktop`) and look at both.
- `node --test scripts/brand-v2.test.mjs` keeps `tokens.json` equal to `theme.css`.
