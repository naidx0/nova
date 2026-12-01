# Sequence Nova — UI spec

Source of truth, in order: the built prototype `/workspace/harness/kit/final/index.html`
(= `kit.css` + `lib/head3.html` + `lib/r4.css` + `lib/r5.css` + `body3.html` + `r4.js` + `r5.js`, joined by `build.py`),
the reference screens `final/shots/01..19-*.png` (1440x900, 1x), then `DESIGN-KIT.md` and `final/STORY.md`.
When the docs and the CSS disagree, **the CSS wins** (later rules beat earlier ones; head3 overrides kit.css,
r4 and r5 override head3). Every value below was read from the CSS or measured from the rendered DOM at
1440x900 in headless Chrome. Ambiguities are listed in §4.

Open any scene with `index.html?scene=NN&theme=light|dark&still=1` (`still=1` freezes all animation).

---

## 1. Design tokens

### 1.1 Colour

Theme switch: `data-theme="dark"` on `<html>`. Light is the default.

| Token | Light | Dark | Use |
|---|---|---|---|
| `--bg` | `#FFFFFF` | `#111113` | main column, side pane |
| `--bg-side` | `#F7F7F8` | `#18181B` | sidebar, table headers, artifact body |
| `--surface` | `#FFFFFF` | `#1C1C1F` | cards, popovers, composer inner box, pills |
| `--surface2` | `#F2F2F4` | `#242428` | composer tray, chips, user bubble, segmented tracks, url bar |
| `--line` | `#E8E8EB` | `#2A2A2F` | hairlines, card borders |
| `--line2` | `#D8D8DD` | `#37373D` | stronger hairline, rails, disabled send, off toggle |
| `--text` | `#111113` | `#F4F4F5` | primary text: black on white in light, white on black in dark (§1.1a) |
| `--text2` | `#62626A` | `#A1A1AA` | secondary text, icons |
| `--text3` | `#8E8E96` | `#6F6F78` | tertiary text, meta, placeholders |
| `--accent` | `#0A84FF` | `#0A84FF` | primary actions only: the primary button, Send (§1.1a); the keyboard focus ring |
| `--accent-weak` | `color-mix(in srgb,var(--accent) 18%,transparent)` | same | weak accent on transparent |
| `--primary` / `--on-primary` | `var(--accent)` / `#FFFFFF` | same | the primary-action fill and its label (§1.1a) |
| `--accent-wash` | `#E8F2FF` | `#0F2238` | selected menu row, parent chip, THREAD label |
| `--green` | `#30D158` | `#30D158` | done, additions, Recommended, online |
| `--orange` | `#FF9F0A` | `#FF9F0A` | needs you, waiting, dot scores |
| `--red` | `#FF453A` | `#FF453A` | failed/denied, deletions, LIVE |
| `--purple` (Sequence purple) | `#8E4EC6` | `#8E4EC6` | memory, Sequence mark, merged status, Auto provider |
| `--material` | `rgba(255,255,255,.7)` | `rgba(28,28,31,.7)` | glass (capture bar and live macOS floating menus and popovers, see §4) |

### 1.1a Palette (owner, Oct 29 2026: decisions D5 and D6)

- **Blue, black and white.** The interface is ink on paper: light mode is black (`--text`) on white (`--bg`), dark mode flips it,
  white on black. Every surface, line and text token has a light and a dark value and the dark one is the flip; nothing keeps a
  light-mode white or black in dark mode.
- **Accent colour** in Settings, General defaults to Nova blue in both themes. Mac accent uses the system CSS accent when supported, with Nova blue as the fallback. Status amber and green remain fixed; kit scenes retain their documented blue.
- **`#0A84FF` is for primary actions only** (D5): one primary look everywhere, the accent fill with a white label
  (`--primary`, `--on-primary`): the primary button (`.btn-p`, setup's primary) and Send. It is not a decoration colour;
  the keyboard focus ring is the one other place it is drawn. Text-size blue (a link) uses `--accent-ink`, the 4.5:1 shade.
- **A switch that is on is green** (`.toggle`, setup's `.onb-sw`): the track takes `--green`, the state colour; a switch
  reports a state, so it does not take the action colour (#237).
- **Status colours** (`--green`, `--orange`, `--red`) say a state and nothing else, as small marks.
  banned in UI strings and in this file; separators are `<Dotted>`, `SEP` or words.
- The kit scenes (`?scene=NN`) keep the reference renders they are compared with; the rules above are for the app (`html.live`).

Derived / fixed colours used by components:

| Name | Value |
|---|---|
| Hover wash (sidebar rows) | `color-mix(in srgb, var(--text) 4%, transparent)`; space switcher 5% |
| Selected wash (sidebar rows) | `color-mix(in srgb, var(--text) 7%, transparent)` |
| Memory chip, light | text `#8E4EC6`, bg `color-mix(purple 9%)`, border `color-mix(purple 22%)` |
| Memory chip, dark | text `#C9B6F2`, bg `rgba(160,130,230,.12)`, border `rgba(160,130,230,.24)` |
| Needs-you row tint | `color-mix(in srgb, var(--orange) 7%, transparent)`; thread card border `color-mix(orange 45%, var(--line))` |
| Scope pills | Personal purple 15%; Agent orange 16% text `#B86E00` (dark: orange); Workspace accent 14%; Team green 16% text `#1E8E3E` (dark: green) |
| Logo colours | Claude `#D97757`, Gemini `#3186FF`, Codex/OpenAI/Grok/X/GitHub/Cursor `var(--text)`, Slack `#4A154B` (dark `#E8D5EA`), Gmail `#EA4335` |
| Agent initials discs (`.ag`) | Claude `#E07A4F`, Codex `#111113` (dark `#F4F4F5` on `#111`), Gemini `#3B82F6`, Local `#9B59D0` |
| Traffic lights | `#FF5F57`, `#FEBC2E`, `#28C840` |
| TS file badge | `#3178C6` on white text |
| Supabase DB tile | bg `#3ECF8E22`, icon `#249E6B` |
| LIVE badge | bg `rgba(17,17,19,.86)`, text `#FFF`, rec dot `#FF6B6B` |
| Toast | light bg `#111` text `#FFF`; dark bg `#F4F4F5` text `#111` |
| Scrim | light `rgba(0,0,0,.22)`, dark `rgba(0,0,0,.55)` |
| Preview canvas | `#F5F5F7` (both themes; it is the user's app) |

### 1.2 Type

- UI font: `-apple-system, "SF Pro Text", Inter, system-ui, sans-serif`. Body `font-feature-settings: "cv11","ss01"; letter-spacing: -.003em; -webkit-font-smoothing: antialiased`.
- Mono: `"SF Mono", "Geist Mono", ui-monospace, Menlo, monospace`; all `code/.mono/.tgt` forced to **12px**, letter-spacing 0.
- Base: `400 14px/1.5`.
- The reference PNGs were rendered on Linux, so they show **Inter** and **Geist Mono** (SF is absent). See §3.3.

| Step | Size / weight | Where |
|---|---|---|
| micro | 9.5 / 600–700 | Soon tag, THREAD label, LIVE in pane title |
| xxs | 10 / 500 | badge.ag, src index |
| xs | 10.5 / 500 | badges, chart axis |
| meta | 11 / 400–500 | tm, hint, counts, sidebar diff |
| meta+ | 11.5 / 400–500 | sidebar group header (500), row meta, fchip, sublines |
| sm | 12 / 500 | pills, seg buttons, mono, memchip |
| sm+ | 12.5 / 400–500 | model pill (500), kid rows, cards body |
| ui | 13 / 400 | sidebar rows, steps, trace rows, menu items |
| ui+ | 13.5 / 600 | top bar title, pane title, space name, live line (13.5/500 shimmer) |
| chat | 14.5 / 400, line-height 1.5 (bubbles) or 1.62 (prose) | messages, composer textarea |
| h-sheet | 18 / 600, -.01em | sheet title |
| h-page | 20 / 600, -.015em | settings h2 |
| stat | 20 / 600 (GenUI), 22 / 600 (home KPI, -.02em) | |
| h-profile | 22 / 600, -.02em | |
| price | 26 / 700, -.02em | artifact plan price |

### 1.3 Spacing

4 px grid with 2 px half-steps. Scale actually used: `2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 28, 32`.
Key layout constants: sidebar **268**; top bar **50**; side pane **480** in 02 (default `--pw: 560`, artifact 420); chat column and composer max-width **680** (empty state **600**); main scroll padding `6 28 20`; dock padding `0 28 18`.

### 1.4 Radii

`5` (TS badge, badge.ag); `6` (pp-tag); `7` (file-type tile); `9` (sidebar row, model row, agent avatar square); `10` (inputs, menu rows, approval code); `12` (space switcher, file chip, autoic); `14` (trace list, preview screen, stat tile, frames, tables); `16` (cards, popovers, approval, threads, usage cards); `18` (new-chat option); `20` (composer inner box, user bubble, onboarding card); `22` (new-project sheet); `24` (composer outer tray); `999` (pills, chips, segmented controls, toast); `50%` (icon buttons, dots, avatars).

### 1.5 Shadows

| Token | Light | Dark |
|---|---|---|
| `--e1` | `0 1px 2px rgba(0,0,0,.06)` | same |
| `--e2` | `0 4px 14px rgba(0,0,0,.08), 0 1px 3px rgba(0,0,0,.06)` | `0 4px 14px rgba(0,0,0,.4), 0 0 0 .5px rgba(255,255,255,.06)` |
| `--e3` | `0 18px 48px rgba(0,0,0,.18), 0 2px 8px rgba(0,0,0,.08)` | `0 18px 48px rgba(0,0,0,.55), 0 0 0 .5px rgba(255,255,255,.08)` |
| composer tray | `0 8px 28px rgba(0,0,0,.06)` | `0 8px 28px rgba(0,0,0,.35)` |
| glass bar | `0 18px 50px rgba(0,0,0,.3), 0 0 0 .5px rgba(0,0,0,.1)` | |
| focus ring | `outline: 2px solid var(--accent); outline-offset: 2px` | |
| highlight ring | `0 0 0 4px color-mix(accent 18%)` (preview) / `rgba(10,132,255,.12)` (point-and-prompt) | |

### 1.6 Motion

| Token | Value | Use |
|---|---|---|
| `--dur-fast` | 120ms | hover bg/colour, icon button press (`scale(.94)`) |
| `--dur-base` | 200ms | composer focus, trace chevron rotate |
| `--dur-step` | 260ms | trace step enter: from `opacity 0, translateY(4px), blur(2px)` |
| `--ease` | `cubic-bezier(.2,.9,.25,1)` | enter / hover |
| `--io` | `cubic-bezier(.4,0,.2,1)` | in-out, square spinner step |
| shimmer | 1.5s linear infinite, gradient `text3 0% → text 45% → text3 90%`, size 220% | live label, status |
| ring spinner | 0.8s linear, 13px, 1.6px border `line2`, top `text2` | |
| Sequence square spinner (`.sqspin`) | 1.6s; squares `sqstep` `--io`, delays 0/.2/.4/.6s; group `sqturn` `cubic-bezier(.6,0,.2,1)` | live step |
| dots (`.dots`) | 1.2s ease-in-out, 4 dots 6px, delays .15s | live line |
| pulse (rec) | 1.4s, 50% opacity .3 | LIVE dot |
| reduced motion | all animation/transition → 1ms; `.sqspin` static at opacity .6 | |
| still (test mode) | `html.still *{animation:none;transition:none}` + frozen poses (dots: 1st up 3px, 2nd up 1px, 3–4 at .4; squares 1/.65/.4/.25; shimmer text solid `--text`) | screenshots |

### 1.7 Z-layers

| Layer | z |
|---|---|
| step icon over rail | 1 |
| LIVE badge in preview | 3 |
| popover (`.popc`), point-and-prompt outline | 30 |
| point-and-prompt bubble | 31 |
| point-and-prompt cursor | 32 |
| scrim + sheet, settings hover card | 40 |
| capture overlay | 50 |
| toast | 60 |

### 1.8 tokens.css

```css
/* Sequence Next tokens — values from the prototype CSS */
:root{
  --font:-apple-system,"SF Pro Text",Inter,system-ui,sans-serif;
  --mono:"SF Mono","Geist Mono",ui-monospace,Menlo,monospace;
  --bg:#FFFFFF; --bg-side:#F7F7F8; --surface:#FFFFFF; --surface2:#F2F2F4;
  --line:#E8E8EB; --line2:#D8D8DD;
  --text:#111113; --text2:#62626A; --text3:#8E8E96;
  --accent:#0A84FF; --accent-wash:#E8F2FF;
  --green:#30D158; --orange:#FF9F0A; --red:#FF453A; --purple:#8E4EC6;
  --material:rgba(255,255,255,.7);
  --mem-fg:var(--purple);
  --mem-bg:color-mix(in srgb,var(--purple) 9%,transparent);
  --mem-line:color-mix(in srgb,var(--purple) 22%,transparent);
  --wash-hover:color-mix(in srgb,var(--text) 4%,transparent);
  --wash-on:color-mix(in srgb,var(--text) 7%,transparent);
  --toast-bg:#111; --toast-fg:#fff;
  --scrim:rgba(0,0,0,.22);
  --c-claude:#D97757; --c-gemini:#3186FF; --c-codex:var(--text);

  --e1:0 1px 2px rgba(0,0,0,.06);
  --e2:0 4px 14px rgba(0,0,0,.08),0 1px 3px rgba(0,0,0,.06);
  --e3:0 18px 48px rgba(0,0,0,.18),0 2px 8px rgba(0,0,0,.08);
  --e-composer:0 8px 28px rgba(0,0,0,.06);

  --s-0_5:2px; --s-1:4px; --s-1_5:6px; --s-2:8px; --s-2_5:10px; --s-3:12px; --s-3_5:14px;
  --s-4:16px; --s-4_5:18px; --s-5:20px; --s-6:24px; --s-7:28px; --s-8:32px;

  --fs-micro:9.5px; --fs-xxs:10px; --fs-xs:10.5px; --fs-meta:11px; --fs-meta-plus:11.5px;
  --fs-sm:12px; --fs-sm-plus:12.5px; --fs-ui:13px; --fs-ui-plus:13.5px; --fs-chat:14.5px;
  --fs-sheet:18px; --fs-page:20px; --fs-stat:22px; --fs-price:26px;
  --lh-ui:1.5; --lh-prose:1.62;

  --r-5:5px; --r-7:7px; --r-9:9px; --r-10:10px; --r-12:12px; --r-14:14px; --r-16:16px;
  --r-18:18px; --r-20:20px; --r-22:22px; --r-24:24px; --r-pill:999px;

  --dur-fast:120ms; --dur-base:200ms; --dur-step:260ms;
  --ease:cubic-bezier(.2,.9,.25,1); --io:cubic-bezier(.4,0,.2,1);
  --dur-shimmer:1.5s; --dur-spin:.8s; --dur-sqspin:1.6s; --dur-dots:1.2s; --dur-pulse:1.4s;

  --z-raise:1; --z-badge:3; --z-popover:30; --z-pp-bubble:31; --z-pp-cursor:32;
  --z-sheet:40; --z-capture:50; --z-toast:60;

  --w-side:268px; --h-bar:50px; --w-col:680px; --w-col-empty:600px; --w-pane:560px;
}
[data-theme=dark]{
  --bg:#111113; --bg-side:#18181B; --surface:#1C1C1F; --surface2:#242428;
  --line:#2A2A2F; --line2:#37373D;
  --text:#F4F4F5; --text2:#A1A1AA; --text3:#6F6F78;
  --accent-wash:#0F2238; --material:rgba(28,28,31,.7);
  --mem-fg:#C9B6F2; --mem-bg:rgba(160,130,230,.12); --mem-line:rgba(160,130,230,.24);
  --toast-bg:#F4F4F5; --toast-fg:#111;
  --scrim:rgba(0,0,0,.55);
  --e2:0 4px 14px rgba(0,0,0,.4),0 0 0 .5px rgba(255,255,255,.06);
  --e3:0 18px 48px rgba(0,0,0,.55),0 0 0 .5px rgba(255,255,255,.08);
  --e-composer:0 8px 28px rgba(0,0,0,.35);
}
body{margin:0;font:400 14px/1.5 var(--font);color:var(--text);background:var(--bg);
  font-feature-settings:"cv11","ss01";letter-spacing:-.003em;-webkit-font-smoothing:antialiased}
code,.mono{font-family:var(--mono);font-size:12px;letter-spacing:0}
svg.i{width:16px;height:16px;stroke:currentColor;fill:none;stroke-width:1.75;stroke-linecap:round;stroke-linejoin:round}
:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
@media (prefers-reduced-motion:reduce){*{animation-duration:1ms!important;transition-duration:1ms!important}}
html.still *{animation:none!important;transition:none!important}
```

### 1.9 tokens.json

```json
{
  "font": {"ui": "-apple-system, \"SF Pro Text\", Inter, system-ui, sans-serif", "mono": "\"SF Mono\", \"Geist Mono\", ui-monospace, Menlo, monospace", "base": {"size": 14, "weight": 400, "lineHeight": 1.5, "letterSpacing": "-0.003em", "features": ["cv11", "ss01"]}, "monoSize": 12},
  "color": {
    "light": {"bg": "#FFFFFF", "bgSide": "#F7F7F8", "surface": "#FFFFFF", "surface2": "#F2F2F4", "line": "#E8E8EB", "line2": "#D8D8DD", "text": "#111113", "text2": "#62626A", "text3": "#8E8E96", "accent": "#0A84FF", "accentWash": "#E8F2FF", "green": "#30D158", "orange": "#FF9F0A", "red": "#FF453A", "purple": "#8E4EC6", "material": "rgba(255,255,255,.7)", "memFg": "#8E4EC6", "memBg": "color-mix(in srgb,#8E4EC6 9%,transparent)", "memLine": "color-mix(in srgb,#8E4EC6 22%,transparent)", "toastBg": "#111111", "toastFg": "#FFFFFF", "scrim": "rgba(0,0,0,.22)"},
    "dark": {"bg": "#111113", "bgSide": "#18181B", "surface": "#1C1C1F", "surface2": "#242428", "line": "#2A2A2F", "line2": "#37373D", "text": "#F4F4F5", "text2": "#A1A1AA", "text3": "#6F6F78", "accent": "#0A84FF", "accentWash": "#0F2238", "green": "#30D158", "orange": "#FF9F0A", "red": "#FF453A", "purple": "#8E4EC6", "material": "rgba(28,28,31,.7)", "memFg": "#C9B6F2", "memBg": "rgba(160,130,230,.12)", "memLine": "rgba(160,130,230,.24)", "toastBg": "#F4F4F5", "toastFg": "#111111", "scrim": "rgba(0,0,0,.55)"},
    "brand": {"claude": "#D97757", "gemini": "#3186FF", "slack": "#4A154B", "slackDark": "#E8D5EA", "gmail": "#EA4335", "ts": "#3178C6", "supabaseBg": "#3ECF8E22", "supabaseFg": "#249E6B", "traffic": ["#FF5F57", "#FEBC2E", "#28C840"]}
  },
  "space": [2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 22, 24, 28, 32],
  "fontSize": {"micro": 9.5, "xxs": 10, "xs": 10.5, "meta": 11, "metaPlus": 11.5, "sm": 12, "smPlus": 12.5, "ui": 13, "uiPlus": 13.5, "chat": 14.5, "sheet": 18, "page": 20, "stat": 22, "price": 26},
  "lineHeight": {"ui": 1.5, "prose": 1.62},
  "radius": {"5": 5, "7": 7, "9": 9, "10": 10, "12": 12, "14": 14, "16": 16, "18": 18, "20": 20, "22": 22, "24": 24, "pill": 999},
  "shadow": {
    "light": {"e1": "0 1px 2px rgba(0,0,0,.06)", "e2": "0 4px 14px rgba(0,0,0,.08), 0 1px 3px rgba(0,0,0,.06)", "e3": "0 18px 48px rgba(0,0,0,.18), 0 2px 8px rgba(0,0,0,.08)", "composer": "0 8px 28px rgba(0,0,0,.06)"},
    "dark": {"e1": "0 1px 2px rgba(0,0,0,.06)", "e2": "0 4px 14px rgba(0,0,0,.4), 0 0 0 .5px rgba(255,255,255,.06)", "e3": "0 18px 48px rgba(0,0,0,.55), 0 0 0 .5px rgba(255,255,255,.08)", "composer": "0 8px 28px rgba(0,0,0,.35)"}
  },
  "motion": {"fast": 120, "base": 200, "step": 260, "shimmer": 1500, "spin": 800, "sqspin": 1600, "dots": 1200, "pulse": 1400, "ease": "cubic-bezier(.2,.9,.25,1)", "io": "cubic-bezier(.4,0,.2,1)", "sqturn": "cubic-bezier(.6,0,.2,1)"},
  "z": {"raise": 1, "badge": 3, "popover": 30, "ppBubble": 31, "ppCursor": 32, "sheet": 40, "capture": 50, "toast": 60},
  "layout": {"sidebar": 268, "bar": 50, "col": 680, "colEmpty": 600, "pane": 560, "paneWorking": 480, "paneArtifact": 420, "viewport": [1440, 900]},
  "icon": {"set": "lucide", "size": 16, "stroke": 1.75}
}
```

---

## 2. Component inventory

Screens are referred to by number (01 empty-light … 19 genui-answer). "All" = 01–19 (the sidebar is on every screen).
Sizes are CSS px. Icons are Lucide, 16 px, stroke 1.75 unless noted.

### 2.1 App shell
- **Anatomy:** CSS grid `268px | minmax(0,1fr) | auto`, height 100vh. Sidebar, main (top bar 50 + scroll + dock), optional side pane (`width:0` closed, border-left `--line`).
- **States:** pane closed (01, 04, 05?, 14, 15, 18, 19), pane open 480 (02), 560 default (08, 10, 13), 420 artifact (03).
- **Main narrow** (`main.narrow`): hides the mode pill (02).

### 2.2 Sidebar
- **Top** (`.sb-top`, 0,0 267x50, padding `12 12 6`): traffic lights 12px dots gap 8 at x=12 y=22; search icon button 32; New chat icon button 32 outlined (`.sb-new`, x=223 y=12).
- **Space switcher** (`.space`): 247x40 at 10,54, radius 12, hover wash 5%. Logo disc 26 (`--text` bg, `--bg` 700 12px letter "A"), name 600 13.5 "Acme Labs", sub 11.5 `--text3` "Team space, 4 people", chevrons-up-down at right.
- **Nav rows** (`.nav .srow2`): 251x30 at x=8, radius 9, 13px `--text2`, icon `--text2`. "Home", "Control plane" + count badge (18 high, pill, `--surface2`, 600 10.5 `--text2`, "3"). All.
- **Group header** (`.grp`): 30 high, 500 11.5 `--text3`, padding `12 8 4`, leading icon (folder / users). "codeforge", "Teammates". All.
- **Sidebar row** (`.srow2`): 30 high, padding 0 10, gap 9, radius 9, 13px `--text`. Parts: status icon 15 (§2.3), title (ellipsis, flex 1), right meta — one of: thread count 11px `--text3` ("3 threads"), diff mono 11px (`+84` green `-0` red), unread dot 6px accent, text meta ("denied"). **States:** default, hover (wash 4%), on (wash 7%), `.hov` (`--surface2`). All.
- **Kid row** (sub-thread, `.srow2.kid`): 28 high, padding-left 30, 12.5px `--text2`, 1px `--line2` rail at x=17, agent logo 13 instead of status, status icon on the right. Shown under its parent row. All; selected in 14.
- **Teammate row** (`.mate`): 251x48, avatar 22 with presence dot 9 (green on, `--text3` off, ring 2px `--bg`), name 500 12.5 + context 11.5 `--text3` ("in Team sync", "idle 20m"), second line 11.5 `--text3`. All.
- **Footer** (`.sfoot`, y=847, 53 high, border-top `--line`): avatar "MN", "Sam Doe" 13px, sub "Local, this Mac" 11.5 `--text3`; settings gear icon button 32 at x=225 y=858 with an orange 6px dot when a limit is tight. Hover opens the **settings hover card** (§2.20). All.

### 2.3 Status dots / icons
- `.sst` 15x15 Lucide glyph, colour by state: `ok` green (check-circle), `no` red (x-circle), `merged` `#8E4EC6` (git-merge), `wait` orange (clock), `idle` `--text3`, running = 2x2 orange squares mark (`.sqm`, 5px squares, gap 1.5, radius 1.5, squares 2–3 at .45). Unread = 6px accent dot. Presence dot = 7–9px green/`--text3` with 2px `--bg` ring.
- Used: sidebar (all), trace rows (02, 08, 10, 13, 15), roster (04, 17), invite list (17).

### 2.4 Top bar (`.bar`)
- 50 high, padding `0 12 0 18`, gap 8. Title 600 13.5 ellipsis; folder chip (`.fchip`, 24 high, pill, `--surface2`, 500 11.5 `--text2`, 12px icon); spacer; right actions.
- **Variants:** working (02): Watch button (`.on-watch`, 102x32, inverted `--text` bg, red 6px live dot), pane toggle icon button, "Share session" pill 32. Done (08–19): pane toggle + Share session. Group (04, 17): roster (`.members`, avatars 22 with 7px dots, agents as bare logos 12) + invite button 26 (§2.17). Sub-thread (14): breadcrumb "Fix first-run onboarding › [logo] CLI detection [Thread]" + "Open side by side" pill. Home (12): "Home" + "Example numbers" dashed tag + 7d/30d/90d segment.

### 2.5 Composer
- **Anatomy (outer tray `.cbox`):** max-width 680 (600 on empty), radius 24, bg `--surface2`, border `--line`, padding 4, shadow composer. Inside:
  - **Input box** (`.cin`): radius 20, bg `--surface`, border `--line`, padding `12 10 6 14`. Optional mention chips row (`.chip-in`, 24 high, e.g. "@Codex" in 04/17). Textarea 24 high, 14.5/1.5, placeholder `--text3`. Row (gap 4, margin-top 6): `+` attach, annotate, screenshot (camera) icon buttons 32; spacer; optional hint 11px `--text3` ("Enter steers, ⌘Enter queues", 02); mic 32; **send** 32 round.
  - **Tray** (`.tray`, padding `6 6 3`, gap 4, no wrap): Local pill (§2.6); folder pill (`.pill.fold`: `--surface` bg, `--line` border, 28 high, "codeforge" + optional "wip/first-run" branch in `--text3`); model pill (§2.7); mode pill (§2.9); spacer; context ring (28, 18px ring, `--text3`).
- **Send button states:** empty → bg `--line2`, icon `#FFF` (01); has text → bg `--text`, icon `--bg`; running → **stop** (filled square, bg `--text`, 02).
  Live app override (ticket 157): Send and Stop are 36px (`--h-ib`), matching the adjacent actions; the action row gap is 8px.
  While a turn runs, a nonempty draft shows the send arrow and queues for the next turn; an empty draft shows Stop. The kit
  scenes retain their reference sizes and hint. Pending messages show their count in the live composer.
- **Placeholders (copy):** 01 "Brief the lead. It plans, starts threads and reports back."; 02/08/15/18/19 "Ask the lead. @ brings in an agent or teammate"; 04/17 "Message the group"; 14 "Message Codex in this thread. The lead sees everything."
- **Responsive:** container query on `.cwrap` ≤660px hides the folder label text, the first segment of the agent pill, and the first tray pill (Local). `main.narrow` hides the mode pill.
- **Measured (01):** tray 554,350 600x134; input 559,355 590x87; send 1106,403 32x32; tray row y=448.
- Used: 01, 02, 03, 04, 08, 10, 13, 14, 15, 17, 18, 19.

### 2.6 Local pill / location
- **Empty state (01):** segmented control right of the chat-type icons, `.seg2` 185x28 at 968,312, track `--surface2` pad 2, buttons 24 high 500 12px: "Local" (on: `--surface` + e1, laptop icon) and "Cloud" + "Soon" tag (9.5/600, pill, `--line` bg, `--text3`).
- **In a chat (04, 15, 17–19):** first tray pill, ghost (transparent, 28 high, 12px `--text2`), laptop icon + "Local". Hidden under 660 px. Absent in 01 tray and in 02 (narrow).
- **New chat sheet (09):** same Local/Cloud segment inside the "Where" row.

### 2.7 Model pill (`.mpill`)
- 28 high, padding 0 10, gap 7, pill, 500 12.5 `--text`; provider logo 16 + model name ("Opus 4.7", "GPT-5.5 Codex", "Gemini 3 Pro") + chevron `--text3`. Hover bg `--surface`. Measured 01: 669,448 115x28.
- Opens the **provider/model/effort picker** above it. Used wherever the composer is.

### 2.8 Provider / model / effort picker (`.popc.mp4`, screen 10)
- Popover: width 300, padding 8, radius 16 in kit scenes and 12 for live `.popc`, `--surface`, border `--line`, e3, z 30; bottom edge 8px above the pill, left = pill left − 8.
- **Provider row** (`.provs`, border-bottom `--line`, padding-bottom 8): back icon button 28; provider buttons 32x32 radius 10 (`on` = `--surface2`): Claude, Codex, Gemini, Grok, Cursor, Auto (sparkles, purple).
- **Header** (`.ph`, 600 12): provider name left ("Claude Code"), plan right 400 `--text3` ("Max 20x").
- **Model rows** (`.m4`, padding `7 8`, radius 10): name 500 13 + description 11.5 `--text3`; selected = `--accent-wash` bg + accent check 15. Copy: "Opus 4.7 / Most capable", "Sonnet 4.6 / Fast, everyday", "Haiku 4.5 / Quickest".
- **Effort header** (`.effh`, border-top, padding `12 8 8`): "Effort" 600 12, right "Higher burns usage faster" 400 `--text3`.
- **Segmented effort pills** (`.eseg`): track `--surface2` pad 2, margin 0 4; 5 equal buttons 26 high, 500 12 `--text2`: Low, Med, High, Extra, Max. On = `--surface`, `--text`, e1.
- **Recommended label** (`.rec5`): 500 10.5 green "Recommended", with a 1x3 px green tick above it, right-aligned with `margin-right: calc(20% - 2px)` so it sits under the 4th pill (Extra). Selected in 10: Extra (same as recommended).
- States: provider selected, model selected, effort selected, effort = recommended or not.

### 2.9 Permission mode pill + menu (Ask / Auto / Skip, screen 15)
- **Pill:** `.mpill#modep`, icon 14 `--text2` + label ("Auto") + chevron. Hidden when main is narrow (02). Shift+Tab cycles.
- **Menu** (`.popc`, ~264 wide, rows `.m5` 38 high, padding 0 10, radius 10, gap 10): icon 15 `--text2`, label 600 13 `--text` (fixed 34 wide), description 12 `--text3` (ellipsis), check on selected; selected row `--accent-wash`.
  - Ask — message-circle — "Asks before any change"
  - Auto (default, selected) — zap — "Edits files, asks before commands"
  - Skip — fast-forward — "Approves everything without asking"
- **Footer** (`.mfoot`, border-top, 11.5 `--text3`): kbd "⇧" kbd "Tab" "to cycle" … "Default: Auto". Kbd: 500 11 mono `--text3`, 1px `--line`, radius 5, padding 1 5.

### 2.10 Memory chip
- `.memchip.purple`: 26 high, padding `0 11 0 8`, pill, 500 12; light purple on 9% purple bg, 22% border; dark `#C9B6F2` / .12 / .24. Leading icon 13 (info/brain) or the Sequence four-dot mark (`.seqmk` 12x12, 4px purple dots). Copy: "Sequence memory: 3 notes" (04).
- Related: **recall chip** (`.recall`, 26 high, purple 11%, agent avatar stack overlap −5) and **scope pills** (§1.1) on memory cards (05). Used: 04, 05, 14 ("…and 3 Sequence memory notes" banner).

### 2.11 Trace steps
- **Agent header** (`.who`): logo 16 + name 600 13 ("Claude Code"), margin `16 0 6`.
- **Summary line** (`.sum`, 28 high, 13 `--text2`): icon 14 `--text3` + text + chevron ("Searched the codebase twice, read 3 files"; "Thought 3s, read 2 files"). Click expands.
- **Step line** (`.edit-line`, 28 high, 13 `--text2`, icon 14 `--text3`): verb + mono target 12 + optional diff / result in green ("Edited AgentPicker.tsx +31 −98", "Ran pnpm test onboarding 14 passed", "Opened localhost:5173/onboarding in the cloud computer").
- **Live line** (`.liveline`, 30 high, 13.5): dots (4×6px, gap 4) or square spinner + shimmer label 500 + elapsed 11.5 `--text3` ("Checking the Skip link at 1100×700  0:42"). Still mode: solid `--text`.
- **Done fold** (`.worked`, 28 pill, border `--line`, 12.5 `--text2`): chevron + "Worked for 1m 10s" + diff `+48 −112` (08, 10, 13, 15). GenUI variant (`.wk`, 24 high, no border): four-square mark + "Worked for 34s" + chevron (18, 19).
- **Consulted line**: arrow + logo + "Consulted Claude Code, read ana/tokens" (04).
- **Thread list** (`.tlist`, radius 14, `--surface`): header 32 "Launched 3 threads" (icon 14); rows `.trow` 36 high, border-top `--line`: logo, name 500, last action 12.5 `--text3` ellipsis, right cluster (status / diff / buttons xs 24 high / chevron 13). **Needs-you row:** bg orange 7%, text orange ("Needs approval: git fetch") + Allow (inverted) / Reject pills. Used 02, 08, 10, 13, 15.
- **Enter animation:** 260ms, `--ease`, from 4px down + blur 2px.

### 2.12 Approval card
- `.approval`: radius 16, padding `12 14`, `--surface`, border, e1. Header 600 13 with shield icon "Codex wants to run a command" + project tag right ("codeforge"). Code block mono 12, `--surface2`, radius 10, padding `6 10`. Row: Allow (inverted pill), Reject (pill), spacer, toggle 30x18 off + "Always allow git fetch". Only humans answer. Used 04, 14, 17.

### 2.13 Artifacts
- **In-chat file chip** (`.fchip2`, 34 high, radius 12, border): type tile 24 radius 7 + name 500 13 + version 11.5 `--text3` (03). Compact `.typesmall` TS badge 18 high (08).
- **Artifact pane** (03): width 420; header `.artsw` switcher (32 high, 600 13) + Preview|Code `.iseg` (buttons 28x24) + expand/close; body `--bg-side` padding 22 with plan cards (`.plan`, radius 16, padding 16; hot plan border `--text` + inverted CTA 32).
- **Changed-files card** (`.files`, radius 16): header (doc icon, "3 files changed", diff, Fork / Retry with / Commit (inverted)), rows 12.5 mono path with TS badge and diff (08, 10, 13, 15).
- **Generated file card** (GenUI, 19): "churn-risk-oct" + "csv" 11.5 `--text3`.

### 2.14 Toasts
- `.toastx`: fixed, centered, bottom 30, pill, padding `9 16 9 12`, gap 10, 13px, e3, z 60. Light: `#111` / white; dark: `#F4F4F5` / `#111`. Leading check icon. Copy: "Link copied" (07).

### 2.15 Sub-thread view and Back to parent (14)
- Top bar breadcrumb (parent name `--text3`, chevron, logo + "CLI detection" 600, "Thread" badge `--surface2`).
- Origin banner (radius 12, `--surface2`, 12.5 `--text2`): "Started by the lead, [logo] Claude Code, with the project rules and 3 Sequence memory notes".
- **Parent chip** (`.pill.parent`), first in the composer tray: 26 high, pill, `--accent-wash` bg, accent text 500 12, reply icon 13. Copy in the shot: "Parent: Fix first-run onboarding" (r5 code path says "Back to parent"; see §4). Model pill shows the thread's agent ("GPT-5.5 Codex").
- Side-pane variant: `.side-tint` header tinted `accent 5% over surface2`, "THREAD" label (700 9.5, .06em, accent on accent-wash, radius 5), auto-report line 11.5 `--text3`.

### 2.16 Group chat (04, 17)
- My message (`.g4.me`): right-aligned accent bubble, white text, mentions white 600, radius 18, padding `7 13`, time 11.5 `--text3` under it.
- Others: avatar 30 (people = circle with initials + 9px status dot; agents = bare logo), header 600 13.5 name + "Agent" 500 11 `--text3` + time 11.5; bubble `--surface2` radius 18 (people) or plain prose (agents).
- Offline queue line (`.queued`, 12 `--text3`, margin-left 40): "Gemini CLI is offline. Your mention is queued in its inbox."

### 2.17 Invite (17)
- Trigger: `.inv` 26x26 round button with person+ icon 13 in the roster.
- Popover `.invp`: width 320, padding 10, radius 16, e3. Search field 34 high pill `--surface2` "Add people by name or email". Rows `.ip` (padding `7 4`, 13px): avatar 30 with status dot, name + email 11.5 `--text3`, "Invite" pill xs right. Divider. Invite link row: link tile 26 round, "Invite link" / "Anyone at acme.dev", View|Chat segment (Chat on). Primary full-width inverted pill "Copy invite link" with copy icon.

### 2.18 Live task widget (18)
- Dry-run line (`.dry`, 13 `--text2`, green check 15): "Dry-ran it on **acme-prod**. No locks over 200 ms, 4 tables touched."
- Card (`.mig`, radius 16): header (DB tile 30 radius 9 Supabase colours; mono "add_workspaces" 13 + "acme-prod, 4 tables" 11.5; right green "✓ Applied in 9.9s" 500 12); tabs (`.mt`, mono 12 buttons 28 high, green check per done table, on = `--surface2`): workspaces, users, projects, messages; typed grid (`.gr5` cols `28px 1fr 1.2fr 1fr 1.5fr`, 12px, header on `--bg-side`, type in mono 10.5 `--text3`); footer (`.mf`, 12 `--text2`): diff "+42 −0", "1 table created, 3 altered, 128 rows backfilled", "Open in Supabase" pill.
- After: "Done in 9.9s. Rollback is saved as down/add_workspaces.sql."
- States: dry run → applying (tabs tick one by one, spinner) → applied.

### 2.19 GenUI answer cards (19)
- "Worked for 34s" mark line, 1–2 sentence conclusion (prose 14.5).
- **Stat cards** (`.stats5`, 3 columns gap 10; `.s5` radius 14, padding `12 14`): label 11.5 `--text3`, value 600 20 + delta 500 11.5 red ("+1", "+12 pts", "+$3.1k"), mini bars (`.mb` 24 high, gap 3, `--text` at .14, last bar .8).
- **Dot-score table** (`.tbl5`, radius 14; cols `1.3fr 1fr 1fr 60px`, rows padding `9 14`, header `--bg-side` 11.5 `--text3`): Team, Seats used, Risk (5 dots 8px gap 3, on = orange, off = `--line`), Source index (`.src` 16 radius 5).
- **Source chips** (`.srcchip`, 26 high, pill, border): index + "Hex: seat usage, Oct" etc.
- **Entity chips** in prose/prompts (`.ech`): icon/logo + underlined name (underline `--line2`, offset 3).
- File card (§2.13).

### 2.20 Usage charts and settings hover card (12, 13)
- **KPI tile** (`.stat.kp`, radius 16, padding `14 16`): label 12 `--text3`, value 600 22 -.02em, delta 12 (green up / orange warn), area sparkline 40 high bleeding to the card edges. Four tiles: Tokens, API-equivalent cost, Cache hits, Burn rate.
- **Tokens per day**: stacked bars (max 34 wide, radius 6, gap 1, per provider colour) on 150 high plot with dashed `--line` gridlines, purple API-eq cost line, legend 11 `--text3` with 8px squares, day labels 10.5.
- **Share by provider** donut with centre total and legend rows 12px (value right 500).
- **Limit rings** (Limits section): ring 44 without inner text, label "Session (5h) 62%" 500 12.5, reset 11.5 `--text3`.
- **Cost breakdown** bars (`.cbr` cols `100px 1fr 50px`, bar 8 high pill on `--surface2`).
- **Range toggle** 7d/30d/90d (`.seg2.sm`). Every example screen shows the "Example numbers" tag (dashed `--line2` border).
- **Settings hover card** (13, `.hovercard`): width 300, radius 16, padding `12 14`, e3, z 40, anchored above the gear. Header: ring 16 orange + "Usage" 600 13 + "Example numbers". Per subscription: logo + plan name ("Claude Max 20x", "ChatGPT Pro", "X Premium"); rows (`.urow` cols `84px 1fr 36px`): label 12 `--text2`, meter 6 high (green; orange for the tightest), % right; reset line 11 `--text3` ("Resets in 2h 10m"). Footer: "At this pace Codex hits its weekly limit Fri" + accent "Open".

### 2.21 Other components seen in the screens
- **Chat-type icon segment** (`.iseg`, 01): 92x28 at 554,312; 3 buttons 28x24 (Orchestrator on, Single agent, Group), icons 14.
- **Suggestion pills** (01): 32 high, pill, `--surface` bg, border, 500 13 `--text2`, gap 8, centered: "Continue first-run fix", "Review wip/keychain", "Make a pricing artifact".
- **Icon button** (`.ib`): 32 round (28 `.s`, 30 turn bar, 36 `.lg`), `--text2`, hover `--surface2`.
- **Pill** (`.pill`): 28 (24 `.xs`, 32 `lg`), pill, border `--line`, 500 12 `--text2`; on = accent-wash/accent; inverted primary `.btn-p`.
- **Toggle**: 34x20 (30x18 small), `--green` on (§1.1a), `--line2` off, white knob 16 with e1.
- **Preview / cloud computer pane** (02, 08, 10, 13): tabs or title row 50; url bar 32 pill mono 12; device segment; screen radius 14 `#F5F5F7`; LIVE badge; changed-element highlight (2px accent, 4px ring, accent label); footer 12 `--text3` ("View only" … "Take control" pill, or "Changes since last seen: 3 files" … "Pick element").
- **Point and prompt** (r5): 2px accent outline radius 16, mono tag 20 high, prompt bubble 38 high 330 wide, cursor 20.
- **Sheets** (09 new chat, 16 control plane): scrim + sheet; option cards `.nco` radius 18; `.kinds` buttons 38.
- **Rules & memory** (05), **Agents table** (06), **Capture & glass bar & share popover** (07), **Visual reasoning frames** (11), **Control plane cards** (16): see the CSS classes `.rules/.note`, `.agtbl/.agr`, `.cap/.glassbar/.sharepop`, `.frames/.frame`, `.cpgrid/.kv/.aud`; these are out of slice 1.

### 2.22 Screen ↔ component matrix

| Component | Screens |
|---|---|
| Sidebar, rows, status, teammates, footer | 01–19 |
| Composer + model pill | 01, 02, 03, 04, 08, 10, 13, 14, 15, 17, 18, 19 |
| Local pill (segment / tray) | 01 (segment), 09 (sheet), 04, 15, 17, 18, 19 (tray) |
| Mode pill / menu | 01, 04, 14, 15 (menu), 17, 18, 19 |
| Picker with effort + Recommended | 10 |
| Memory chip | 04, 05, 14 (banner), 17 |
| Trace steps / thread list | 02, 04, 08, 10, 13, 14, 15, 18, 19 |
| Approval card | 04, 14, 17 (also inline in thread row 02) |
| Artifacts / files card | 03, 08, 10, 13, 15, 19 |
| Toast | 07 |
| Sub-thread + parent chip | 14 |
| Invite | 17 (trigger also 04) |
| Live task widget | 18 |
| GenUI cards | 19 |
| Usage charts | 12; hover card 13 |
| Preview / cloud computer pane | 02, 08, 10, 13 |

---

## 3. Slice 1 acceptance checks

Slice 1 = the shell, sidebar, empty state (01, light) and orchestrator-working state (02, dark).
Viewport 1440x900, device scale factor 1. Coordinates are CSS px from the top-left of the webview, `x,y w×h`.
Tolerance on positions and sizes: **±1 px** unless stated. Colours: exact computed value.

### 3.1 Checks — 01-empty-light

Shell and sidebar (also apply to 02, with dark colours):
1. Sidebar `0,0 268×900`, bg `#F7F7F8`, 1px right border `#E8E8EB`; main starts at x=268, bg `#FFFFFF`.
2. Traffic lights: three 12px circles at y=22, starting x=12, gap 8, colours `#FF5F57 #FEBC2E #28C840`.
3. New-chat button 32×32 at `223,12`, round, 1px `--line` border.
4. Space switcher `10,54 247×40`; logo disc 26×26 at `18,61`; text "Acme Labs" (600 13.5) and "Team space, 4 people" (11.5, `#8E8E96`).
5. Nav rows "Home" `8,100 251×30` and "Control plane" `8,130 251×30`, text `#62626A` 13px, radius 9; count "3".
6. Group header "codeforge" at y=164 (30 high), 500 11.5 `#8E8E96`.
7. Rows in order with y and height: "Fix first-run onboarding" y=194 h30 (meta "3 threads"); kids "Picker redesign" 224, "CLI detection" 252, "Copy review" 280 (h28, 12.5px `#62626A`); "Team sync: Connect sheet" 308; "Pricing page artifact" 338 (+84 −0); "Intel dmg download card" 368 (+12 −3); "Bundle Ollama installer" 398 ("denied").
8. Status icons 15×15 at x=18: y=202 running squares; 316 orange `#FF9F0A`; 346 green `#30D158`; 376 purple `#8E4EC6`; 406 red `#FF453A`. Kid status icons at x=234 (y 231, 259 orange, 287 green).
9. Unread dot 6×6 `#0A84FF` at `243,320`.
10. "Teammates" header at y=428; rows Ana `8,458 251×48` and Jordan `8,506 251×48`, copy "Ana in Team sync / Refactoring tokens with Codex", "Jordan idle 20m / Site redesign with Gemini".
11. Footer at y=847 (53 high, border-top), "MN", "Sam Doe", "Local, this Mac"; gear 32×32 at `225,858` with orange dot.

Empty state:
12. No title text in the top bar (50 high, empty) and no side pane (pane width ≤1).
13. Chat-type segment `554,312 92×28`, Orchestrator button on (`#FFFFFF`, e1).
14. Location segment `968,312 185×28`, track `#F2F2F4`; "Local" button `970,314 69×24` bg `#FFFFFF`; "Cloud" + "Soon" `1039,314 112×24` text `#62626A`.
15. Composer tray `554,350 600×134`, radius 24, bg `#F2F2F4`; input box `559,355 590×87`, radius 20, bg `#FFFFFF`.
16. Textarea `574,368 564×24`, 14.5px, placeholder exactly "Brief the lead. It plans, starts threads and reports back." in `#8E8E96`.
17. Icon buttons 32×32 at y=403, x = 574, 610, 646 (attach, annotate, screenshot), 1070 (mic); send `1106,403` bg `#D8D8DD`, icon `#FFFFFF` (disabled).
18. Tray pills at y=448, 28 high: folder "codeforge" `565,448 100×28` bg `#FFFFFF`; model "Opus 4.7" `669,448 115×28`; mode "Auto" `788,448 88×28`; context ring `1115,448 28×28`. No Local pill in the tray.
19. Suggestions at y=498, 32 high, 13px 500 `#62626A`: "Continue first-run fix" x=572 w179, "Review wip/keychain" x=759 w179, "Make a pricing artifact" x=947 w188.
20. The composer block is centred in main: its centre x = 554 + 600/2 = 854; main spans 268–1439 (1171 wide, the closed pane keeps a 1px border), centre 853.5, tolerance ±1.

### 3.2 Checks — 02-working-dark

21. `html[data-theme=dark]`; sidebar bg `#18181B`, main bg `#111113`, text `#F4F4F5`.
22. Selected row "Fix first-run onboarding" `8,194 251×30` bg = `#F4F4F5` at 7% (≈ `#29292C` over `#18181B`).
23. Main `268,0 692×900`; side pane `960,0 480×900`, bg `#111113`, 1px left border `#2A2A2F`.
