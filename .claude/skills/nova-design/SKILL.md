---
name: nova-design
description: Finite, verifiable design philosophy and UI engineering rules for Nova v2 (the brand book in docs/brand/v2, the HTML prototypes, and the Electron + React desktop app). Read before designing, auditing, or building any Nova UI.
---

# Nova Design Skill — Finite Engineering Rules

> **Where the truth lives:** the canonical brand book is `docs/brand/v2/BRAND.md`; every value is a CSS token in `desktop/src/theme.css` (light in `:root`, dark in `:root[data-theme="dark"]`), mirrored in `docs/brand/v2/tokens.json` and kept equal by `scripts/brand-v2.test.mjs`. Where this file disagrees with `theme.css`, `theme.css` is right. `docs/design/v2/GPUI-CONTRACT.md` records the measured Round 18 values from the retired native app, kept for its reasoning. The Study / App / Kit bar and Kit page in `round-18.html` are the prototype frame and never ship.
>
> **Build and look:** `cargo build --locked -p seq-bridge -p sequence-daemon`, then `npm ci --prefix desktop && npm run build --prefix desktop && npm test --prefix desktop`; `npm run capture --prefix desktop` shoots an isolated launch in light and dark into `target/proof/desktop/shots/`. Look at every shot.


Every UI change in Nova (`docs/design/v2/**`, `desktop/src/**`) MUST obey these finite rules. They are grounded in `docs/design/v2/PHILOSOPHY.md` (Apple macOS HIG, Emil Kowalski, Rauno Freiberg, Linear/Karri Saarinen, Dieter Rams, Edward Tufte, Robert Bringhurst, Refactoring UI, Don Norman, Jef Raskin) and locked product decisions.

## 1. Brand-to-App Parity (Zero Drift)
- Every icon, status color, spinner, radius, and control in the app MUST match `docs/design/v2/brand-book.html` identically.
- Never invent a second glyph variant for the same concept (e.g., `Needs you` uses ONE exact icon everywhere).
- **Zero `U+00B7` middle dots** anywhere in code, HTML, CSS, or copy. Use flex gaps (`6–10 px`) or `/` for breadcrumbs.
- **Fictional names only** (never real person names that trip `seq-guards` `no_person`).

## 2. Finite Color & Status System
- **85–90% Neutral Canvas:** Cool Obsidian dark (`#0A0A0A`, `#101010`, `#1A1A1A`, `#222222`) and clean light (`#F7F7F7`, `#FFFFFF`, `#F3F3F3`, `#EAEAEA`). Never pure `#000000`.
- **Minimal Shadows:** Tonal surface stepping + subtle hairlines (`rgba(255,255,255,0.07)` / `rgba(0,0,0,0.07)`). Drop shadows ONLY on floating overlays/popovers/sheets — never inline cards or rows.
- **Condensed Semantic Status Colors:**
  - **Needs you / Plan ready:** Unified attention accent (`--plan` `#A594FF` dark / `#6E56CF` light) — never two competing attention colors for human-gated states.
  - **Running / Working:** Active-only shimmer on the live line + approved spinner + subtle live tint so running work is immediately unmistakable (never flat blue).
  - **Done / Idle / Online:** Green (`--add` `#1FB85C` dark, `#13753C` light text).
  - **Failed / Error / Deletion:** Red (`--del` `#FF6B57` dark text, `#C4311F` light text).
  - **Primary CTAs:** Inverted monochrome (`--t1` bg / `--bg` text).
  - **Server / Command icons in Overview & Running:** Monochrome only (`globe` for `localhost`/servers, `code`/`terminal-window` for long-running commands). Zero color pills around them.
- **Composite WCAG AA Floor:** Every visible text element MUST pass `>= 4.5:1` (normal) and `>= 3.0:1` (large/UI) against its actual composited surface in BOTH dark and light themes.

## 3. Finite Live Glyphs & GPU Frame Budget
- **Four live glyphs, one meaning each** (`desktop/src/icons.tsx`: 14 px dot-matrix reels stepped by a composited transform in `motion.ts`):
  - `Ring` = working or running (uniform across sidebar rows, subagent lists, jobs and the waiting line).
  - `Wave` = thinking; `Dots` = searching; `Ping` = waiting on another thread.
- **Banned:** standard circular loading spinners, `bars`, and any loop a JavaScript timer drives. The shimmer is pure CSS (`.shimmer`).
- **Active-Only & Frame Budget:** Nothing waiting on a human ever animates. Shimmers and spinners run ONLY while work is actively executing, with **at most 3 animated spinners moving at once** to protect GPU frame budget.

## 4. Motion Laws (Apple HIG + Kowalski + Freiberg)
- **Frequency Rule:**
  - 100+x/day actions (context menus, keyboard list nav, tab switching): `0 ms` (instant).
  - Tens/day (hover washes, focus rings, chevrons): `80–150 ms`.
  - Occasional (popovers, split panes, sheets): `150–260 ms`. Hard ceiling `< 300 ms`.
- **Easing Law:** `ease-out` for entrances AND exits (exits at `~0.7x` duration); `ease-in-out` strictly for on-screen spatial travel; **`ease-in` BANNED**; `linear` strictly for active loops.
- **Tooltip Warm-Group Handoff:** `450–500 ms` cold hover delay -> `0 ms` switch when moving between sibling controls within `300 ms`.
- **Interruptible & Reduced Motion:** Every tween retargets smoothly; with reduced motion on, `theme.css` turns every animation and transition off.
- **Tokens:** durations and curves come from `theme.css` (`--t-press` 60 ms to `--t-drawer` 420 ms; `--ease`, `--easeout`, `--glide`, `--spring`, `--soft`, `--linear`), never a raw value.

## 5. Layout, Geometry & Typography
- **Spacing Before Lines (Rams / Tufte):** Separate with whitespace first (`16–28 px` between sections, `4–8 px` inside related groups, strict `4 px` grid). Overview sections are translucent 4 px flat cards 12 px apart, with ZERO divider lines between them.
- **Concentricity (Apple HIG):** `R_inner = max(4px, R_outer - padding)`.
- **Typography (Bringhurst + Refactoring UI):** `Geist` (400 body, 450 idle row titles and quiet step lines, 500 controls and actions, 550 titles, 600 display numbers; zero Thin/Light/Bold/Black; tracking tightens as type grows, per BRAND.md) for UI, through `var(--sans)` and the `--f11` to `--f14` sizes (never the system face); `Geist Mono` strictly for code/diffs/paths/commands; `tabular-nums` on every live or columnar number; 4–6 sizes per view; composer wrap 800 px per the contract.
- **Cognitive Limits (Hick + Fitts + Raskin):**
  - Sidebar shelves capped to 3 (`Pinned`, `Active`, `Settled`) with clear inter-row breathing room. Idle row titles sit in `--t2`; active/running titles sit in `--t1` with a top shimmer and zero running background wash.
  - `>4` subagents collapse to one clickable summary line (`5 of 7 agents` flush right) where clicking any agent opens its live detail view.
  - **Composer has NO permission control.** The permission mode sits beside effort's bolt inside the model picker, never as a pill on the composer. Model and effort share ONE unified trigger opening the picker: effort is a 28 px pill track with a 34 px knob and one rose-to-violet-to-indigo fade (`--effort-start` to `--effort-end`), zero `Ctrl K` tips, and zero provider logos.
  - **People vs. Pilots:** People use dithered/ASCII avatars (never letter initials); Pilots are geometric bot silhouettes with eyes (`100x100` SVG, zero dither): the ten shapes in `desktop/src/bots.json` and ten colours (`.color0` to `.color9`), drawn by `Bot` in `desktop/src/roster.tsx`.
  - **Tools & Splits:** Tools opens a clean launcher (never auto-loading an arbitrary tab); splits snap by dragging with silent ghost snap zones (zero always-on preset buttons).
  - **Sheets, Menus & Setup Flows:** Settings opens as a centered sheet of at most `980 x 680` (`.sheet`); every menu/dropdown MUST layer above its parent sheet (`.menu` z-index 70 > sheet z-index 55, verified by hit-testing). Multi-step setup flows (Add Provider, Create Pilot) use Typeform one-question-per-screen flows. Usage displays thick charts and numbers with zero explanatory prose.

## 6. Surfaces, Blueprints & Proof (BRAND.md is the checked source)
- **Six surfaces, never mixed** (`docs/brand/v2/BRAND.md`, Surface and corner grammar): flat card (opaque `--s1`, 4 px, no border, no shadow, no blur), list group (`.group`, 12 px, `--card18`, hairline rows; Settings and the Control Plane only), washed action (`button.sq`, 2 px, borderless 9% ink wash, Geist 500 at -0.02em; `.solid` is the one primary), glass sheet (thin `--pop` fill, 40 px blur, hairline edge, 4 px, no nested boxes), floating panel (menus, dialogs, Settings), pill (composers, effort track).
- **New standalone actions are `button.sq` / `button.sq.solid`**, never a new `button.primary` pill.
- **Blueprint rows are tests.** Every table in BRAND.md headed `Selector | theme.css sets` is checked against `theme.css` by `node --test scripts/brand-v2.test.mjs`, as are raw colours in `desktop/src` TypeScript (zero allowed) and light/dark parity of every colour token. When you add a part another screen should copy, add its row.
- **Proof standard:** a UI fix ships before and after screenshots (same screen, same window size, light and dark); a change to how a flow feels ships a short before and after video; a performance or other quantitative change ships a before and after metrics chart with the numbers under it. Look at every shot before attaching it.
