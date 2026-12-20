# GPUI contract, round 18

Measured from the last winning rule in `docs/design/v2/round-18.html` (later rules override earlier ones; `docs/design/v2/src/app18.css` is inlined near the end of that file). Interaction is the last `function` of the same name in that HTML, plus `docs/design/v2/src/app18.js` where the same statement is the source. Kit names are read from `native/kit` only as a map. A value with no source is `UNSPECIFIED`.

`app18.css` line numbers are given only when that source line contains the same value. The HTML line is the one to spot-check.

## 1. Frame vs app boundary

The prototype page is not the app. `<html data-mode="dark" data-page="app">` (`round-18.html:2`) and everything outside `[data-app=n]` is the study frame. None of it ships in GPUI. The Kit page is a reference board for `nova_kit` primitives. Round 18 people, threads, repos, machines and pull-request copy are fixture data for `v2-*` shot scenes (`NovaV2::staged`) only, never `NovaV2::live`.

### Frame elements

| Element | Selector | What it is | Geometry | Handler |
|---|---|---|---|---|
| Page root | `html` | `data-page` is `study`, `app` or `kit`; `data-mode` is `dark` or `light`; `data-motion` is read by `reduced()` | | Boot `bootHash` sets page, mode, motion (`round-18.html:7201`). `render` writes `#x-main` (`round-18.html:6122-6128`) |
| Top bar | `header.x-bar` | Sticky study chrome | h 48, flex, gap 16, pad `0 16px`, bg `--bg2`, border-bottom 1px `--line`, z 30 (`round-18.html:58`). Phone: wrap, row-gap 8, height auto, pad-top/bottom 8 (`round-18.html:3499`) | None of its own |
| Mark | `svg.x-oa` | Orbital aperture in the study bar, not the rail | CSS 24x24 (`round-18.html:1885`); the tag also says `width="22" height="22"` (`round-18.html:3744`) | None |
| Wordmark | `.x-id`, `.x-name`, `.x-sub` | "nova" and "Round eighteen" | `.x-id` flex, gap 9, min-width 220 (`round-18.html:1244`, gap 9 overrides gap 10 at `round-18.html:59`). `.x-name` 15px, weight 500, tracking `-0.025em` (`round-18.html:1246`, overrides weight 600 at `round-18.html:60`). `.x-sub` colour `--t3` (`round-18.html:60`); hidden at max-width 640 (`round-18.html:3500`) | None |
| Switcher | `nav#x-pages.x-pages` | Study / App / Kit | flex, gap 2, margin `0 auto`, bg `--s1`, radius `--pill`, pad 3 (`round-18.html:61`). Button pad `4px 14px`, pill, 13px, weight 500, colour `--t2` (`round-18.html:62`). Pressed: bg `--bg`, colour `--t1`, shadow `0 0 0 1px var(--line2)` (`round-18.html:63`) | Buttons injected with `data-p` (`round-18.html:6116`). Click on `[data-p]` calls `go(d.p)` (`round-18.html:6751-6754`). `go` sets `data-page` and `render()` (`round-18.html:6130`) |
| Mode | `button#x-mode.x-mode` | Sun or moon | 32x32, radius `--r-ctl`, colour `--t2`, margin-left 188 (`round-18.html:64`). Hover bg `--s1` (`round-18.html:65`). Phone: margin-left auto (`round-18.html:3501`) | Icon and title (`round-18.html:6117`). Click flips `data-mode` (`round-18.html:6916`). Command `go:mode` clicks it (`round-18.html:7092`) |
| Stage | `main#x-main` | Study, app or kit HTML | min-height `calc(100vh - 48px)` (`round-18.html:66`) | `studyPage` (`round-18.html:6086`), `NB.app()`, or `kitPage` (`round-18.html:6090`, `round-18.html:6124`) |
| Toast | `#x-toast.x-toast` | Study status line | fixed, left 50%, bottom 24, pad `8px 16px`, pill, weight 500, bg `--t1`, colour `--bg`, z 60 (`round-18.html:67`). `.on` opacity 1 (`round-18.html:68`) | `toast()` shows 2400 ms (`round-18.html:6114`) |
| Study page | `.pg` from `studyPage()` | Notes. CSS banners "study and kit" at `round-18.html:455`, `round-18.html:863`, `round-18.html:1851` | `.pg-h h1` 30px, weight 600, tracking `-.02em` (`round-18.html:457`) | Not an app view |
| Kit page | `.pg` from `kitPage()` | Specimens: mark, pilots, icons, spinners, status, meters, type, motion rows | Motion rows in the script: Hover 120 EaseOut, Menu in 160, Popover in 120, Fold 220 Soft, Panel and sidebar 200 Glide, Sheet 240 Drawer, Insert a row 150, Toast 150, Shimmer 2400 Linear (`round-18.html:6092`) | Reference for `nova_kit` only |

The app root is `<div class="app" data-app="n" ...>` (`round-18.html:4942`). Its box is `height: calc(100vh - 48px)` (`round-18.html:1240`) only because the 48px frame is above it. GPUI does not subtract that 48.

## 2. Tokens

Custom properties, last assignment. Light and dark are `html[data-mode=light]` and `html[data-mode=dark]` unless the value is on `:root` (same in both). Off4 means the px length is not a multiple of 4. Hairlines of 1px and the 999px pill are marked. `nova_kit` is a match only when the hex or length is the same number. Every value was read back from Chromium's computed style on the app root (`.audit/lane-c/inks18.cjs`, `r18-tokens.json`), and `scripts/v2-checks.mjs` (`token-map-parity`) holds each colour row to `native/kit/src/theme.rs`. Where Round 18 and the V1 app disagree, v2 has its own field and the V1 value stays.

| CSS var | Light | Dark | Off4 | `nova_kit` |
|---|---|---|---|---|
| `--sans` | `'Geist', system-ui, sans-serif` (`round-18.html:12`) | same | | `typeface` UI face. Philosophy names weights 400, 500 and 600 (`PHILOSOPHY.md:72`). Round 18 also computes 450 |
| `--mono` | `'Geist Mono', ui-monospace, monospace` (`round-18.html:12`) | same | | `nova_kit::mono` |
| `--bg` | `#ffffff` (`round-18.html:14`) | `#101010` (theme.css; round 18 had `#141414`) | | `Theme::bg` light `0xffffff`, dark `0x141414` (`theme.rs:122`, `theme.rs:204`) |
| `--bg2` | `#f7f7f7` (`round-18.html:14`) | `#0a0a0a` (theme.css; round 18 had `#0e0e0e`) | | Light `Theme::sidebar` `0xf7f7f7` (`theme.rs:123`). Dark `Theme::sidebar` `0x0e0e0e` (`theme.rs:209`). This is the rail and list ground (`.rail`, `.list` use `--bg2`, `round-18.html:116`, `round-18.html:127`) |
| `--s1` | `#f3f3f3` (`round-18.html:14`) | `#1a1a1a` (theme.css; round 18 had `#1f1f1f`) | | `Theme::fill` / `bubble`: light `0xf3f3f3`, dark `0x1f1f1f`. The V1 composer grey (dark `#242424`) is not `--s1`, and no v2 box is drawn with it |
| `--s2` | `#eaeaea` (`round-18.html:14`) | `#222222` (theme.css; round 18 had `#262626`) | | Light `Theme::selected` `0xeaeaea` (`theme.rs:134`). Dark `Theme::selected` `0x262626` (`theme.rs:221`) |
| `--s3` | `#dfdfdf` (`round-18.html:14`) | `#2c2c2c` (theme.css; round 18 had `#303030`) | | `Theme::fill_strong`: an off slot in a computer's meter, a quiet button pressed on a grey card |
| `--line` | `rgba(0,0,0,.07)` (`round-18.html:14`) | `rgba(255,255,255,.08)` (theme.css; round 18 had `rgba(255,255,255,.07)`) | | `Theme::line`, the v2 hairline. The V1 hairline keeps the brand book's ink at 6% in light (`tokens.json`), so v2 draws with its own field |
| `--line2` | `rgba(0,0,0,.13)` (`round-18.html:14`) | `rgba(255,255,255,.14)` (theme.css; round 18 had `rgba(255,255,255,.13)`) | | `Theme::line2` |
| `--t1` | `#141414` (`round-18.html:14`) | `#f5f5f5` (`round-18.html:13`) | | `Theme::text1` (`theme.rs:160`, `theme.rs:247`) |
| `--t2` | `#474747` (theme.css; round 18 had `#525252`) | `#bdbdbd` (theme.css; round 18 had `#b0b0b0`) | | `Theme::text2` (`theme.rs:161`, `theme.rs:248`) |
| `--t3` | `#5e5e5e` (theme.css; round 18 had `#6e6e6e`) | `#999999` (theme.css; round 18 had `#878787`) | | `Theme::text3` (`theme.rs:162`, `theme.rs:249`) |
| `--sky` | `#6e56cf` (`round-18.html:2476`) | `#a594ff` (`round-18.html:2475`) | | Same numbers as `--plan` / `Theme::plan`. Not `Theme::primary` (`#0b63bd` / `#7cc4ff`, `theme.rs:167`, `theme.rs:253`) |
| `--skyw` | `rgba(110,86,207,.09)` (`round-18.html:2476`) | `rgba(165,148,255,.13)` (`round-18.html:2475`) | | `Theme::needs_wash` |
| `--onsky` | `#ffffff` (`round-18.html:2476`) | `#0a0a0a` (theme.css; round 18 had `#0e0e0e`) | | `Theme::on_plan`. The rail count and a call to act write with it |
| `--sel` | `#ececec` (`round-18.html:2476`) | `#1f1f1f` (theme.css; round 18 had `#242424`) | | `Theme::row_selected`: the open file of a pull request (`.pv18-f`). The thread list's open row computes a clear ground in Chromium (a later rule wins over `round-18.html:2493`), so the scene draws none and tells it apart by ink |
| `--hov` | `#f3f3f3` (`round-18.html:2476`) | `#161616` (theme.css; round 18 had `#1b1b1b`) | | `Theme::row_hover`. The V1 hover is `#1f1f1f` in dark, so v2 rows hover with their own field |
| `--live` | `rgba(20,20,20,.03)` (`round-18.html:2476`) | `rgba(245,245,245,.035)` (`round-18.html:2475`) | | `Theme::row_live`. Held for the value only: Chromium computes a clear ground for a working row of the list, so no v2 scene draws it |
| `--plan` | `#6e56cf` (`round-18.html:488`) | `#a594ff` (`round-18.html:489`) | | `Theme::plan` (`theme.rs:175`, `theme.rs:261`) |
| `--planw` | `rgba(110,86,207,.10)` (`round-18.html:1581`) | `rgba(165,148,255,.15)` (`round-18.html:1580`) | | `Theme::plan_wash` |
| `--add` | `#1fb85c` on `:root` (`round-18.html:12`) | `#1fb85c` (`round-18.html:12`) | | `Theme::mark_add`: a fill (an online dot, a bar), never text in light |
| `--add` as text | `#13753c` where a text scope rewrites it (`.ds` and the status words, `round-18.html:1515`). Chromium computes this for every added figure | `#1fb85c` (`round-18.html:12`) | | `Theme::diff_add` |
| `--del` | `#f2452e` on `:root` (`round-18.html:12`) | `#f2452e` (`round-18.html:12`) | | `Theme::mark_del`: a fill, never text |
| `--del` as text | `#c4311f` in the text scopes (`round-18.html:1515`) | `#ff6b57` (`round-18.html:1516`) | | `Theme::bad_text` |
| `--ok` | `#16794a` (`round-18.html:1581`) | `#4ade80` (`round-18.html:1580`) | | `Theme::status_ok`. The V1 done green (`#14753f` / `#3fc27a`) is the brand book's and stays |
| `--bad` | `#c4291a` (`round-18.html:1581`) | `#ff7a66` (`round-18.html:1580`) | | `Theme::status_bad`: the Failed word, a destructive label |
| `--ok18` | `#13753c` (`round-18.html:3595`) | `#1fb85c` (`round-18.html:3594`) | | `Theme::diff_add` |
| `--bad18` | `#c4311f` (`round-18.html:3595`) | `#ff6b57` (`round-18.html:3594`) | | Matches `Theme::bad_text` |
| `--warn` | `#c2410c` (`round-18.html:488`) | `#fb923c` (`round-18.html:489`) | | `Theme::caution`, a fill and text. The V1 warn (`#a8560c` / `#f0a65a`) is the brand book's and stays |
| `--okw` | `rgba(22,121,74,.10)` (`round-18.html:1581`) | `rgba(74,222,128,.13)` (`round-18.html:1580`) | | `Theme::status_ok_wash` |
| `--badw` | `rgba(196,41,26,.09)` (`round-18.html:1581`) | `rgba(255,122,102,.13)` (`round-18.html:1580`) | | `Theme::status_bad_wash` |
| `--u0` | `#c2603f` (`round-18.html:14`) | `#d97757` (`round-18.html:13`) | | `Theme::usage_0`, the first series of a usage bar |
| `--u1` | `#6e6e6e` (`round-18.html:14`) | `#8e8e93` (`round-18.html:13`) | | `Theme::usage_1` |
| `--u2` | `#27408f` (`round-18.html:14`) | `#6f86d9` (`round-18.html:13`) | | `Theme::usage_2` |
| `--card18` | `#f9f9f9` (`round-18.html:3234`) | `#151515` (theme.css; round 18 had `#1a1a1a`) | | `Theme::card_fill`. A v2 card is filled; the V1 card stays a hairline with no fill |
| `--thumb18` | `#ffffff` (`round-18.html:3234`) | `#f5f5f5` (`round-18.html:3233`) | | `Theme::effort_thumb`. The V1 slider thumb (`#2e2e2e` in dark) stays |
| `--shadow` | `0 12px 40px rgba(0,0,0,.12)` (`round-18.html:14`) | `0 12px 40px rgba(0,0,0,.5)` (`round-18.html:13`) | 12 and 40 are on grid | `Theme::float_shadow`, drawn by `shadow_float()` as the 12 by 40 drop |
| `--shadow` ring | `0 0 0 1px rgba(0,0,0,.08)` (`round-18.html:14`) | `0 0 0 1px rgba(255,255,255,.08)` (`round-18.html:13`) | | `Theme::float_ring`, the sheet's 1 px border |
| `--r-win` | 14px (`round-18.html:12`) | same | | `radius::WINDOW_MAC` 14 (`units.rs:95`) |
| `--r-cz` | 14px, last write (`round-18.html:1511`; first write 16px at `round-18.html:12`) | same | | Not `radius::INPUT` 16 (`units.rs:80`). Live composer box is 16px via `.cz.c17` (`round-18.html:2884`) and also 20px on `.cz` (`round-18.html:1937`); `.cz.c17` wins on the live box. Chromium computes 18px on `.cz.c17.c18`, the box every v2 scene draws (`.audit/v2-elements`, radius 36 at 2x): `radius18::COMPOSER` 18 |
| `--r-card` | 12px (`round-18.html:12`) | same | | `radius::CARD` and `GROUP` 12 (`units.rs:81-83`) |
| `--r-row` | 8px (`round-18.html:12`) | same | | Not `radius::ROW` 10 (`units.rs:75`). Thread rows use a literal 10px (`round-18.html:1599`) |
| `--r-ctl` | 8px (`round-18.html:12`) | same | | `radius18::CONTROL` 8 (`units.rs`) |
| `--r-sm` | 6px (`round-18.html:12`) | same | yes | `radius18::SMALL` 6 (`units.rs`). The relay name chip and the handoff strip take it (`thread.rs` `SMALL_CORNER`) |
| `--r-xs` | 4px (`round-18.html:12`) | same | | `radius18::TINY` 4 (`units.rs`) |
| `--pill` | 999px (`round-18.html:12`) | same | pill | `radius::PILL` 999 (`units.rs:74`) |
| `--f11` `--f12` `--f13` `--f14` | 11, 12, 13, 14 px (`round-18.html:12`) | same | 11 and 13 | Constants in `typeface.rs` are 12, 13, 14, 15, 17 and 26, with no 11px constant. Computed Round 18 text does use 10, 11 and 11.5 (lane T) |
| `--fast` | 120ms (`round-18.html:12`) | same | | `motion::HOVER` 120ms (`motion.rs:29-30`) |
| `--med` | 200ms (`round-18.html:12`) | same | | No kit row, by section 1: only the study toast (`.x-toast`, `round-18.html:67`) moves on it, and the frame does not ship. The 200 ms tier is `--t-panel` |
| `--t-hover` | 120ms (`round-18.html:488`) | same | | `ease::HOVER` |
| `--t-menu` | 160ms (`round-18.html:488`) | same | | `ease::MENU_IN` 160 ms EaseOut (`motion.rs`) |
| `--t-fold` | 220ms (`round-18.html:488`) | same | | `ease::STEP` 220 ms Soft (`motion.rs`) |
| `--t-panel` | 200ms (`round-18.html:488`) | same | | `ease::TRAY` 200 ms Soft and `ease::SIDEBAR` 200 ms Glide (`motion.rs`) |
| `--ease` | `cubic-bezier(.2,.8,.2,1)` (`round-18.html:12`) | same | | `Curve::Knob` (`motion.rs:79-80`) |
| `--easeout` | `cubic-bezier(0,0,.58,1)` (`round-18.html:488`) | same | | `Curve::EaseOut` (`motion.rs:77-78`) |
| `--soft` | `cubic-bezier(.22,1,.36,1)` (`round-18.html:488`) | same | | `Curve::Soft` (`motion.rs:81-82`) |
| `--glide` | `cubic-bezier(.42,0,.58,1)` (`round-18.html:488`) | same | | `Curve::Glide` (`motion.rs:95-96`) |
| `--drawer` | `cubic-bezier(.32,.72,0,1)` (`round-18.html:488`) | same | | `Curve::Drawer` (`motion.rs:88-89`) |
| `--linear` | `linear` (`round-18.html:488`) | same | | `Curve::Linear` |
| `--lw` | 304px on `.app` (`round-18.html:1240`) | same | | `native/scenes/src/v2/mod.rs` `SIDEBAR_W` 304 (`mod.rs:42`). Not `units::SIDEBAR_W` 280 (`units.rs:122`) |
| `--pw` | 456px on `.app` (`round-18.html:1240`) | same | | No width token: GPUI docks Tools as a share of the stage (`Split`, `native/scenes/src/v2/mod.rs`), where Round 18 opens it 456 wide. A geometry difference, open, and not a value the theme can hold |

### Literals that are not a variable

| Value | Where | Off4 | Note |
|---|---|---|---|
| `#181818` / `#ffffff` | Live composer fill (`round-18.html:2885`, `round-18.html:2886`) | | Not `--s1` and not `Theme::composer_box` dark (ground `#141414`, `theme.rs:218`) |
| `#1a1a1a` / `#fafafa` | Older `.tv .cz` (`round-18.html:2517`, `round-18.html:2518`) | | Loses to `.cz.c17` on the live box |
| `#a594ff`, `#c3b8ff`, `#8f7cf2`, `#ddd6ff` | Ultracode pixel tones (`round-18.html:4331`) | | `MISSING` as separate tokens. `#8f7cf2` is also the top effort dot (`round-18.html:3315` in `.es18-d.is-top`, app18.css:84) |
| 52px | Rail column (`round-18.html:1165`) | | `MISSING` in `units.rs` |
| 48px | Top bar `.tb` (`round-18.html:186`) | | Not `HEADER_H` 56 (`units.rs:190`) |
| 800px | Composer wrap max-width (`round-18.html:1936`) | | Not `CONTENT_COLUMN` 880 (`units.rs:195`) |
| 252px | Overview width (`round-18.html:1288`) | | `MISSING` |
| 9px | Resize handle width (`.rz`, `round-18.html:1171`); study wordmark gap (`round-18.html:1244`) | yes | Frame gap does not ship. Handle does |
| 6px | Several pads and the 6px status dot (`.pdot`, `round-18.html:1276`) | yes | 2px half-step, off the 4px grid |
| 5px, 3px, 1px | Row stack gap 3 (`round-18.html:1906`); usage gap 2 is on the half-step (`round-18.html:2508`) | 5 and 3 yes | |
| 10, 11, 11.5, 12, 12.5, 13, 13.5, 14, 15, 17, 20, 24 px type | Computed sizes in lane T. 14.5 (`round-18.html:1940`), 22 (`round-18.html:1791`) and 32 (`round-18.html:2688`) are earlier rules that lose | 10, 11, 11.5, 12.5, 13, 13.5, 15, 17 yes | |
| 0.5px | Effort thumb ring (`round-18.html:3316`) | yes | |
| 2.5px | Arc stroke (`round-18.html:2850`) | yes | |

`body` is `font: 14px/1.5 var(--sans)` and `color: var(--t1)` (`round-18.html:16`). `.app` sets `font-size: 13.5px` (`round-18.html:104`). A role that sets neither `line-height` nor `font-weight` stays at line-height 1.5 and weight 400, until a later winning rule says otherwise: `.cz textarea` at 14.5px / 1.55 (`round-18.html:1940`) loses to `.cz.c17 textarea` at 14px / 1.5 (`round-18.html:2889`), and `.ar-t` at 14px (`round-18.html:543`) loses to `.ar.card.l3 .ar-t` at 13.5px / 20px (`round-18.html:1913`). `button`, `input` and `textarea` use `font: inherit` (`round-18.html:19`, `round-18.html:20`).

## 3. Lane T, typography

Values are Chromium computed styles. `.audit/lane-t/dump18.cjs` reads every visible text node of `docs/design/v2/round-18.html` across the 41 prototype states, in both themes; `.audit/lane-t/roles.md` is the 162-role record. When a citation names a CSS rule, it names the last winning rule: a later rule overrides an earlier one, and a more specific selector beats a later less specific one. A line-height of 1.5 times the size is `body` (`round-18.html:16`) where the winning selector sets none. Weight 450 is a real computed weight.

Face is Geist (`--sans`, `round-18.html:12`) unless the face column says Geist Mono (`--mono`, `round-18.html:12`). `v2_typo` is the `Type` constant in `native/kit/src/v2_typo.rs`. `none` means the measured node is still drawn by a kit control. Figs means `font-variant-numeric: tabular-nums`, drawn with `v2_typo::figs`. Track is the computed letter-spacing in px.

| Area | Text | Face | Size / line / weight | Track | Ink | Figs | `v2_typo` | Winning rule |
|---|---|---|---|---|---|---|---|---|
| Rail | Count badge | Geist | 10/16 600 | 0 | bg2 on plan | yes | Type::RAIL_COUNT | `.rl-n` size `round-18.html:123`, weight `round-18.html:123`, line `round-18.html:123`, ink `round-18.html:2479`, figs `round-18.html:18` |
| Rail | Tooltip | Geist | 12/16.8 400 | 0 | bg on t1 | no | none | `.tip` size `round-18.html:1104`, line `round-18.html:1104`, ink `round-18.html:1104` |
| Sidebar | Header "Threads" | Geist | 15/22.5 600 | 0 | t1 | no | Type::SIDEBAR_TITLE | `.lh b` size `round-18.html:534`, weight `round-18.html:129` |
| Sidebar | Shelf name | Geist | 11.5/17.25 500 | 0 | t2 | no | Type::SHELF | size 11.5px and weight 500 on `.grp-h` `round-18.html:1251` (that rule's own ink is `--t3`). The name span is `--t2` `round-18.html:1252` |
| Sidebar | Shelf count | Geist | 11.5/17.25 500 | 0 | t3 | yes | Type::SHELF figs | `.grp-n` size `round-18.html:901`, ink `round-18.html:134`, figs `round-18.html:134`. Weight 500 is inherited from `.grp-h` `round-18.html:1251` |
| Sidebar | Row repo line | Geist | 11.5/17.25 400 | 0 | t3 | no | Type::ROW_META | size 11.5px on `.ar.card.l3 .ar-1` `round-18.html:1907`. Ink `--t3` `round-18.html:1912`, selected `--t2` `round-18.html:1921`. `.ar-2` 12.5px at `round-18.html:544` loses |
| Sidebar | Row title, live or unread | Geist | 13.5/20 500 | 0 | t1 | no | Type::ROW_TITLE | size 13.5px and line 20px on `.ar.card.l3 .ar-t` `round-18.html:1913`. Weight 500 and `--t1` `round-18.html:2863`. `.ar-t` 14px at `round-18.html:543` loses |
| Sidebar | Row title, at rest | Geist | 13.5/20 450 | 0 | t2 | no | Type::ROW_TITLE_QUIET | size 13.5px and line 20px `round-18.html:1913`. Weight 450 and `--t2`: idle `round-18.html:2862`, failed or paused and not current `round-18.html:3238` |
| Sidebar | Status word Working | Geist | 11.5/17.25 500 | 0 | t1 | no | Type::ROW_STATUS | size 11.5px on `.ar.card.l3 .ar-1 .st` `round-18.html:1908`. Weight 500 and `--t1` on `.st18-l` `round-18.html:3511`. `.st` 12.5px at `round-18.html:553` loses |
| Sidebar | Status word Waiting | Geist | 11.5/17.25 500 | 0 | t2 | no | Type::ROW_STATUS | size `round-18.html:1908`. Weight 500 `round-18.html:3511`, ink `--t2` `round-18.html:3512` |
| Sidebar | Status word Needs you | Geist | 11.5/17.25 500 | 0 | plan | no | Type::ROW_STATUS | size `round-18.html:1908`. Weight 500 and `var(--sky)` `round-18.html:1614`. `--sky` is the plan violet after `round-18.html:2476`, so the computed ink is plan |
| Sidebar | Status word Failed | Geist | 11.5/17.25 500 | 0 | del text | no | Type::ROW_STATUS | size `round-18.html:1908`. Weight 500 and `--bad` `round-18.html:1615` (computed del) |
| Sidebar | Status clock | Geist | 12/18 400 | 0 | t3 | yes | Type::TICK figs | `.tick` size `round-18.html:31`, ink `round-18.html:31`, figs `round-18.html:18` |
| Sidebar | Row meta: computer, note | Geist | 11.5/17.25 400 | 0 | t3 | yes | Type::ROW_META | size 11.5px, `--t3`, tabular on `.ar.card.l3 .ar-3` `round-18.html:1914` |
| Sidebar | Row meta: N running | Geist | 11.5/17.25 400 | 0 | t2 | yes | Type::ROW_META figs | size and tabular on `.ar.card.l3 .ar-3` `round-18.html:1914` (that rule's ink is `--t3`). The open row paints `.ar-3` `--t2` `round-18.html:1921` |
| Sidebar | Row diffstat | Geist | 12/18 400 | 0 | add, del | yes | Type::TICK figs | `.ds` size `round-18.html:30`, figs `round-18.html:18` |
| Sidebar | Row PR number | Geist | 11.5/17.25 500 | 0 | t3 (t2 in the open row) | yes | Type::ROW_STATUS figs, t3 / t2 selected | size 11.5px from the status line `round-18.html:1908`. Weight 500 from `.num` `round-18.html:428`. Tabular `round-18.html:18`. Open row ink `--t2` `round-18.html:1921` |
| Sidebar | Workspace row name | Geist | 13.5/18.225 500 | 0 | t1 | no | Type::LIST_NAME | weight 500 on `.wr-1 b` `round-18.html:171`. Size 13.5px from `.app` `round-18.html:104`. Line 1.35 on `.wr-b` `round-18.html:170` (computed 18.225px) |
| Sidebar | Workspace row time or count | Geist | 11.5/15.525 400 | 0 | t3 | no | Type::LIST_TIME figs | size 11.5px and `--t3` on `.wr-1 i` `round-18.html:171`. Line 1.35 on `.wr-b` `round-18.html:170` (computed 15.525px) |
| Sidebar | Workspace section name | Geist | 11.5/17.25 500 | 0 | t1 | no | Type::SHELF t1 | size and weight from `.grp-h` `round-18.html:1251`. Ink `--t1` on `.grp-h b` `round-18.html:133` |
| Topbar | Crumb repo and slash | Geist | 13.5/20.25 400 | 0 | t2, t3 | no | Type::CRUMB | size 13.5px from `.app` `round-18.html:104`, line 20.25px is 1.5 at `round-18.html:16`. Ink `--t2` and `--t3` `round-18.html:188` |
| Topbar | Crumb title | Geist | 13.5/20.25 600 | 0 | t1 | no | Type::CRUMB_TITLE | size `round-18.html:104`, line `round-18.html:16`, weight 600 `round-18.html:188` |
| Topbar | Overview and Tools buttons | Geist | 12.5/18.75 500 | 0 | t1 on, t2 off | no | Type::BAR_BUTTON | size 12.5px and weight 500 `round-18.html:1279` (ink `--t2` off). On state is `--t1` |
| Topbar | Tools count | Geist | 11/16.5 500 | 0 | t3 | yes | Type::MICRO figs | `.tb-c2` size `round-18.html:1702`, weight `round-18.html:1702`, ink `round-18.html:1702`, figs `round-18.html:1702` |
| Thread | Turn author | Geist | 12/18 500 | 0 | t1 (a person t2) | no | Type::TURN_AUTHOR, t2 for a person | size 12px and weight 500 on `.m-on` `round-18.html:964`. A person stays `--t2` there. An agent is `--t1` on `.m-ag .m-on` `round-18.html:1688`. `.m-h b` weight 600 at `round-18.html:206` loses |
| Thread | Turn model and time | Geist | 12/18 400 | 0 | t3 | no | Type::NOTE (figs for the time) | size 12px on `.m-on` `round-18.html:964`. Weight 400 and `--t3` on `.m-on i` `round-18.html:965`. Time is tabular via `.num` `round-18.html:18` when that class is present |
| Thread | User bubble | Geist | 13.5/20.925 400 | 0 | t1 | no | Type::BUBBLE | size 13.5px `round-18.html:104`. Line 1.55 `round-18.html:201` (computed 20.925px) |
| Thread | Agent body | Geist | 13.5/21.6 400 | 0 | t1 | no | Type::BODY | size 13.5px `round-18.html:104`. Line 1.6 on `.flow p` `round-18.html:198` (computed 21.6px) |
| Thread | Step count "1 step" | Geist | 13/19.5 400 | 0 | t3 | no | Type::STEP | `.wk-h` size `round-18.html:577`, ink `round-18.html:577` |
| Thread | Step verb and file | Geist | 13/19.5 400 | 0 | t2, t1 | no | Type::STEP | size 13px and ink `--t2` on `.sx` `round-18.html:581`. File ink `--t1` where a later rule paints it. Line 19.5px is 1.5 at `round-18.html:16` |
| Thread | Step running now | Geist | 13/19.5 500 | 0 | shimmer t2 to t1 | no | Type::STEP_NOW | size `round-18.html:581`. Weight 500 `round-18.html:589`. Shimmer paint `round-18.html:3241` |
| Thread | Step clock, step diffstat | Geist | 12/18 400 | 0 | t3; add, del | yes | Type::TICK figs | `.tick` size `round-18.html:31`, ink `round-18.html:31`, figs `round-18.html:18` |
| Thread | Subagent row name | Geist | 13/19.5 400 | 0 | shimmer or t2 | no | Type::STEP (Type::on over the kit shimmer) | size from the step line `round-18.html:581`. Ink `--t1` `round-18.html:1111`, or the shimmer `round-18.html:3241` |
| Thread | Subagent row model | Geist | 12/18 400 | 0 | t3 | no | Type::NOTE | `.dg-m` size `round-18.html:1112`, ink `round-18.html:1112` |
| Thread | Subagent row clock | Geist | 12/18 400 | 0 | t3 | yes | Type::TICK figs | size 12px and `--t3` on `.tick` `round-18.html:31`. Tabular `round-18.html:18` |
| Thread | "3 more" line | Geist | 12.5/18.75 400 | 0 | t3 | no | Type::PANEL_ROW | `.dg-more` size `round-18.html:2148`, ink `round-18.html:2148` |
| Thread | Relay agent names | Geist | 11.5/17.25 500 | 0 | t2 | no | Type::RELAY_NAME | `.rl18-who` size `round-18.html:3721`, weight `round-18.html:3721`, ink `round-18.html:3721` |
| Thread | Relay time | Geist | 11/16.5 500 | 0 | t3 | yes | Type::MICRO figs | size 11px and `--t3` `round-18.html:3725`. Weight 500 because the node is `.num` `round-18.html:428`. Tabular `round-18.html:18` |
| Thread | Relay state word | Geist | 11/16.5 500 | 0 | add, t3 | no | Type::MICRO | `.rl18-st` size `round-18.html:3726`, weight `round-18.html:3726`, ink `round-18.html:3726` |
| Thread | Relay message | Geist | 12/19.2 400 | 0 | t2 | no | Type::RELAY_BODY | `.rl18-m` size `round-18.html:3728`, line `round-18.html:3728`, ink `round-18.html:3728` |
| Thread | Relay reply | Geist | 12/17.4 400 | 0 | t2 | no | Type::RELAY_REPLY | size 12px on `.rl18-re` `round-18.html:3729`. Line 1.45 and `--t2` on `.rl18-re p` `round-18.html:3732` (computed 17.4px) |
| Thread | Hand-off words | Geist | 11.5/17.25 400 | 0 | t2 | no | Type::RELAY_NOTE | size 11.5px on `.ho18` `round-18.html:3733`. Ink `--t2` `round-18.html:3737` |
| Thread | Hand-off PR number | Geist | 11.5/17.25 500 | 0 | t1 | no | Type::RELAY_NAME figs | size from `.ho18` `round-18.html:3733`. Weight 500 and `--t1` on `.ho18-pr` `round-18.html:3738`. Tabular from `.num` `round-18.html:18` |
| Composer | Placeholder | Geist | 14/21 400 | 0 | t3 | no | Type::COMPOSER | size 14px, line 1.5, weight 400 on `.cz.c17 textarea` `round-18.html:2889` (computed 21px). Ink `--t3` `round-18.html:2890`. The live box is `cz c17 c18`. `round-18.html:1940` (14.5px / 1.55) loses |
| Composer | Typed text | Geist | 14/21 400 | 0 | t1 | no | none | size 14px, line 1.5, `--t1` `round-18.html:2889`. `round-18.html:1940` loses. `Type::COMPOSER` matches; the kit text area does not call it |
| Composer | Task strip title | Geist | 12.5/18.75 400 | 0 | t1 | no | Type::PANEL_ROW | size 12.5px inherited from the strip. Ink `--t1` `round-18.html:284` |
| Composer | Task strip count | Geist | 12/18 400 | 0 | t3 | yes | Type::TICK figs | `.rb-n` size `round-18.html:986`, ink `round-18.html:986`, figs `round-18.html:986` |
| Composer | Model pill name | Geist | 13/19.5 500 | 0 | t1 | no | Type::CONTROL | size 13px on `.cz-m.c18-me` `round-18.html:3252`. The 30px line-height there is the pill box; the text line is 19.5px (1.5 at `round-18.html:16`). Weight 500 and `--t1` `round-18.html:3254`. Weight 500 also sits on `.cz-m` `round-18.html:1946` |
| Composer | Model pill effort | Geist | 13/19.5 500 | 0 | t2 | no | Type::CONTROL | size `round-18.html:3252`, text line `round-18.html:16`. Weight 500 from `.cz-m` `round-18.html:1946`. Ink `--t2` `round-18.html:3255` |
| Composer | Foot computer, provider | Geist | 11.5/17.25 400 | 0 | t3 | no | Type::FOOT t3 | size 11.5px and `--t3` on `.us.us17` `round-18.html:2903` |
| Composer | Foot branch | Geist Mono | 11/16.5 400 | 0 | t3 | no | Type::FOOT_BRANCH t3 | `.us17-i .mono` size `round-18.html:2906` |
| Composer | Foot diffstat | Geist | 11/16.5 400 | 0 | add, del | yes | Type::FOOT_FIGURE figs | `.us17-i .ds` size `round-18.html:2908` |
| Composer | Foot share | Geist | 11.5/17.25 500 | 0 | t2 | yes | Type::FOOT_STRONG figs | size `round-18.html:2903`. Weight 500 and `--t2` on `.us17-i b` `round-18.html:2907`. Tabular `.num` `round-18.html:18` |
| Overview | Section label | Geist | 11.5/17.25 500 | 0 | t3 | no | Type::PANEL_HEAD | `.o17-h` size `round-18.html:2956`, weight `round-18.html:2956`, ink `round-18.html:2956` |
| Overview | Section count "5 of 7 agents" | Geist | 11.5/17.25 500 number, 400 word | 0 | t3 | no | Type::ROW_META figs | size 11.5px and weight 500 on `.o17-h` `round-18.html:2956`. The number's weight 400 is `.o17-n` `round-18.html:2957`. Tabular `round-18.html:2957` |
| Overview | Row name | Geist | 12.5/18.75 400 | 0 | t1 | no | Type::PANEL_ROW | size 12.5px and `--t1` on `.o17-r` `round-18.html:2958` |
| Overview | Branch | Geist Mono | 12/18 400 | 0 | t1 | no | Type::CODE | size 12px mono from `.mono` `round-18.html:2395`, inside the 12.5px row `round-18.html:2958`. Line 18px is 1.5 at `round-18.html:16` |
| Overview | Value | Geist | 12/18 400 | 0 | t3 | yes | Type::NOTE, Type::TICK figs | `.o17-v` size `round-18.html:2963`, ink `round-18.html:2963`, figs `round-18.html:2963` |
| Overview | Checks "8/9", shares | Geist | 12/18 500 | 0 | t3, t2 | yes | Type::LABEL figs | size 12px on `.o17-v` `round-18.html:2963` and `.o17-f` `round-18.html:2971`. Weight 500 from `.num` `round-18.html:428`. Tabular `round-18.html:18` |
| Overview | Server address | Geist Mono | 11.5/17.25 400 | 0 | t3 | no | Type::CODE_SMALL | `.o17-v .mono` size `round-18.html:2964` |
| Overview | Limit name | Geist | 12/18 400 | 0 | t2 | no | Type::NOTE t2 | `.o17-ll` size `round-18.html:2970`, ink `round-18.html:2970` |
| Overview | "Show all 7" | Geist | 12.5/18.75 400 | 0 | t3 | no | Type::PANEL_ROW t3 | size 12.5px `round-18.html:2958`. Ink `--t3` `round-18.html:2966` |
| Drawer | Title | Geist | 14/21 600, ls -0.14 | -0.14 | shimmer or t1 | no | Type::TITLE | `.ins-tt b` size `round-18.html:2536`, weight `round-18.html:2536`, track `round-18.html:2536` |
| Drawer | Sub line | Geist | 12/18 400 | 0 | t3 | no | Type::NOTE figs | `.ins-tt i` size `round-18.html:2537`, ink `round-18.html:2537` |
| Drawer | Agent chips | Geist | 12/18 500 | 0 | t3, bg on the open one | yes | Type::LABEL figs | size 12px on `.ins-ch` `round-18.html:2539`. Weight 500 and tabular from `.num` `round-18.html:428` and `round-18.html:18` |
| Drawer | "Prompt from" | Geist | 12/18 400 | 0 | t3 | no | Type::NOTE | `.ic18-from` size `round-18.html:3536`, ink `round-18.html:3536` |
| Drawer | Prompt bubble | Geist | 13.5/20.925 400 | 0 | t1 | no | Type::BUBBLE | same as the user bubble: size `round-18.html:104`, line 1.55 `round-18.html:201` |
| Drawer | Meta worktree | Geist Mono | 11.5/17.25 500 | 0 | t2 | no | Type::CODE_SMALL_STRONG t2 | `.ic18-meta b.mono` size `round-18.html:3542`, face `round-18.html:3542` |
| Drawer | Meta model, clock | Geist | 12/18 500 | 0 | t2, t3 | no | Type::LABEL | size 12px on `.ic18-meta` `round-18.html:3539`. Weight 500 `round-18.html:3541` |
| Drawer | Stop link | Geist | 12.5/18.75 500 | 0 | t2 | no | Type::LINK t2 | size 12.5px and weight 500 on `.lnk` `round-18.html:604`. Ink `--t2` |
| Tools | Tab title | Geist | 12.5/18.75 500 | 0 | t1 on, t3 off | no | Type::BAR_BUTTON, t3 off | `.pt-t` size `round-18.html:679`, weight `round-18.html:2007`, ink `round-18.html:2007` |
| Tools | Running head | Geist | 12.5/18.75 500, 400 | 0 | t1, t3 | no | Type::BAR_BUTTON, Type::PANEL_ROW figs | weight 500 and `--t1` on `.rs2-h b` `round-18.html:2178`. The count is 12.5px / 400, tabular where `.num` applies (`round-18.html:18`) |
| Tools | Agent row | Geist | 13/19.5 400 | 0 | t1 | no | Type::STEP | size 13px from the step scale `round-18.html:581`, line 19.5px from `round-18.html:16` |
| Tools | Launcher group | Geist | 11/16.5 500 | 0 | t3 | no | Type::MICRO | `.m18-g` size `round-18.html:3549`, weight `round-18.html:3549`, ink `round-18.html:3549` |
| Tools | Launcher field | Geist | 13/19.5 400 | 0 | t3 | no | Type::CONTROL_QUIET | `.tp18-s input` size `round-18.html:3264`, font `round-18.html:3264`, ink `round-18.html:3264` |
| Menus | Menu row | Geist | 13/16.9 400 | 0 | t1 | no | Type::MENU_ROW | size 13px and `--t1` on `.menu .m18-r` `round-18.html:3324`. Text line 1.3 on `.menu-r > span` `round-18.html:75` (computed 16.9px). The 32px on `round-18.html:3324` is the row box |
| Menus | Menu keys | Geist | 12/18 400 | 0 | t3 | no | Type::MENU_KEY | `.k18-k` size `round-18.html:3328`, font `round-18.html:3328`, ink `round-18.html:3328` |
| Menus | App menu workspace name | Geist | 13/17 600 | 0 | t1 | no | Type::MENU_HEAD | size 13px from the menu row `round-18.html:3324`. Weight 600 on the name. Line 17px is the measured text line |
| Menus | App menu workspace note | Geist | 12/16 400 | 0 | t3 | no | Type::CAPTION | size 12px and `--t3`. Line 16px is the measured text line |
| Menus | Picker model | Geist | 13/19.5 500 | 0 | t1 | no | Type::CONTROL | size 13px from the menu row scale, weight 500 and `--t1` `round-18.html:3270`. Text line 19.5px is 1.5 at `round-18.html:16` |
| Menus | Picker effort | Geist | 13/19.5 400 | 0 | t3 | no | Type::CONTROL_QUIET | size 13px, weight 400, `--t3` `round-18.html:3271`. Line `round-18.html:16` |
| Menus | Picker group | Geist | 11/16.5 500 | 0 | t3 | no | Type::MICRO | `.mp18-g` size `round-18.html:3285`, weight `round-18.html:3285`, ink `round-18.html:3285` |
| Menus | Picker "More Models" | Geist | 13/19.5 400 | 0 | t2 | no | Type::CONTROL_QUIET t2 | size 13px, weight 400, `--t2`. Line `round-18.html:16` |
| Menus | Effort pop-out model | Geist | 13/19.5 600 | 0 | t1 | no | Type::POP_TITLE | weight 600 and `--t1` `round-18.html:3294`. Size 13px, text line 19.5px (`round-18.html:16`). The pop-out box line is not the text line |
| Menus | Effort pop-out provider | Geist | 12/18 400 | 0 | t3 | no | Type::NOTE | `.mp18-xh span` size `round-18.html:3295`, ink `round-18.html:3295` |
| Menus | "Default for new threads" | Geist | 12.5/18.75 500 | 0 | t3 | no | Type::LINK | size 12.5px and weight 500 on `.lnk` `round-18.html:604`. Ink `--t3` |
| Menus | Effort slider words | Geist | 13/19.5 400 and 600; 12/16 400 | 0 | t2, t1, t3 | no | none | `.es18-t b` weight 600 and `--t1` `round-18.html:3305` (13px / 19.5px). `.es18-lab` 12px / 16px / 400 / `--t3` `round-18.html:3308`. Kit control, not a scene call |
| Buttons | Small button | Geist | 12/18 500 | 0 | t1; bg on a primary | no | Type::BUTTON | `.btn.sm` size `round-18.html:86` |
| Buttons | Call to act | Geist | 12/18 600 | 0 | bg2 on plan | no | Type::BUTTON_CTA | size 12px from `.btn.sm` `round-18.html:86`. Weight 600. Ink `--bg2` on `--plan` |
| Buttons | Text link | Geist | 12.5/18.75 500 | 0 | t2 | no | Type::LINK | `.lnk` size `round-18.html:604`, weight `round-18.html:604`, ink `round-18.html:604` |
| Chips | Segment | Geist | 12/18 400 | 0 | t1 on, t2 off | no | Type::SEGMENT | `.seg button` size `round-18.html:93`, ink `round-18.html:93` |
| Chips | Filter chip and its count | Geist | 12.5/18.75 400 | 0 | bg on, t2 off; count t3 | no | Type::CELL | `.fchip` size `round-18.html:786`, ink `round-18.html:786` |
| Chips | Pilot model chip | Geist | 11.5/20 500, 400 | 0 | t1, t2 | no | Type::CHIP, Type::CHIP_QUIET | size 11.5px and line 20px on `.pr18` `round-18.html:3516`. Name weight 500 and `--t1` `round-18.html:3517`. Effort `--t2` `round-18.html:3518` at weight 400 |
| Chips | Kit status and PR chips | Geist | 11.5/17.25 500 | 0 | by state | no | none | size 11.5px `round-18.html:1908` (`.st` 12.5px at `round-18.html:553` loses). Weight 500. Not mounted by a v2 scene |
| Command Center | Page title | Geist | 24/36 600, ls -0.6 | -0.6 | t1 | no | Type::PAGE_TITLE | 24px and track -0.025em (computed -0.6px) `round-18.html:2341`. Weight 600 `round-18.html:2031`. Line 36px is 1.5 at `round-18.html:16`. `.cc .cc-h h1` 22px at `round-18.html:1791` loses |
| Command Center | Tabs | Geist | 13/19.5 500 on, 400 off | 0 | t1, t3 | no | Type::CONTROL, Type::CONTROL_QUIET t3 (page_tab) | `.ccs button` size `round-18.html:2033`, ink `round-18.html:2033` |
| Command Center | Headline figure | Geist | 20/24 600, ls -0.2 | -0.2 | t1 | yes | Type::FIGURE figs | 20px / 24px / 600 / track -0.01em (computed -0.2px) `round-18.html:3420`. Tabular because the node is `b.num` `round-18.html:18`. `round-18.html:3412` does not set this type |
| Command Center | Headline caption | Geist | 12/16 400 | 0 | t3 | no | Type::CAPTION | 12px / 16px / 400 / `--t3` `round-18.html:3421` |
| Command Center | Section title | Geist | 14/21 600, ls -0.14 | -0.14 | t1 | no | Type::TITLE | 14px / 600 / track -0.01em (computed -0.14px) / `--t1` `round-18.html:2621`. Line 21px is 1.5 at `round-18.html:16`. `round-18.html:2622` is the count |
| Command Center | Section note | Geist | 12/18 400 | 0 | t3 | yes | Type::NOTE figs | size 12px, `--t3`, tabular `round-18.html:2622`. Line 18px is 1.5 at `round-18.html:16` |
| Command Center | Ask title | Geist | 13.5/20.25 500 | 0 | t1 | no | Type::CARD_NAME | `.c16-qt b` size `round-18.html:2632`, weight `round-18.html:2632` |
| Command Center | Ask command | Geist Mono | 12/18 400 | 0 | t1 | no | Type::CODE | `.c16-qt code` size `round-18.html:2633`, ink `round-18.html:2633`, face `round-18.html:2633` |
| Command Center | Ask meta, thread link | Geist | 12/18 400; 12/18 500 | 0 | t3; t2 | no | Type::NOTE; Type::LABEL | meta 12px / 400 / `--t3`. Link 12px / 500 / `--t2` `round-18.html:2638` |
| Command Center | Filter field | Geist | 13.5/20.25 400 | 0 | placeholder | no | Type::LEAD | size 13.5px from `.app` `round-18.html:104` (placeholder ink). `.srch input` ink `round-18.html:791`. Line 20.25px is 1.5 at `round-18.html:16` |
| Command Center | Computer name | Geist | 13/18 500 | 0 | t1 | no | Type::ITEM_NAME | weight 500 and line 18px `round-18.html:3432`. Size 13px. Ink `--t1` |
| Command Center | Computer hardware | Geist | 12/16 400 | 0 | t3 | no | Type::CAPTION | `.mx18-n i` size `round-18.html:3433`, line `round-18.html:3433`, ink `round-18.html:3433` |
| Command Center | Transport, latency, CPU | Geist | 12/18 400; 12/18 500 | 0 | t2; t3, t2 | yes | Type::NOTE; Type::LABEL figs | 12px `--t2` `round-18.html:3434` and `round-18.html:3441`. The figure is weight 500 tabular via `.num` `round-18.html:428` and `round-18.html:18` |
| Command Center | Column head "Threads here" | Geist | 12/16 500 | 0 | t3 | no | Type::CAPTION_STRONG | `.mx18-col h4` size `round-18.html:3445`, weight `round-18.html:3445`, line `round-18.html:3445`, ink `round-18.html:3445` |
| Command Center | Computer's thread, setting row | Geist | 13/19.5 400 | 0 | t1 | no | Type::STEP | size 13px, line 19.5px (1.5 at `round-18.html:16`), weight 400, `--t1` |
| Command Center | Usage total | Geist | 24/26.4 600, ls -0.48 | -0.48 | t1 | yes | Type::FIGURE_LARGE figs | 24px / 1.1 (computed 26.4px) / 600 / track -0.02em (computed -0.48px) / `--t1` `round-18.html:3076`. Tabular via `.num` `round-18.html:18`. `.uh16 b` 32px at `round-18.html:2688` loses |
| Command Center | Usage provider | Geist | 13/19.5 500 | 0 | t1 | no | Type::CONTROL | `.ul17-n b` size `round-18.html:3103`, weight `round-18.html:3103`, ink `round-18.html:3103` |
| Command Center | Memory kind | Geist | 12/19 400 | 0 | t2 | no | Type::MEMORY_KIND | `.mm18-k` size `round-18.html:3455`, line `round-18.html:3455`, ink `round-18.html:3455` |
| Command Center | Memory text | Geist | 13/19 400 | 0 | t1 | no | Type::MEMORY | `.mm18-b p` size `round-18.html:3456`, line `round-18.html:3456`, ink `round-18.html:3456` |
| Command Center | Memory stats | Geist | 12/16 400; figure 500 | 0 | t3; t2 | yes | Type::CAPTION figs | 12px / 16px / 400 on the caption. The figure's 500 is `.mm18-st b` `round-18.html:3459`, tabular `round-18.html:18`. One string in the scene draws the figure at 400 |
| Command Center | Memory source thread | Geist | 12/19 500 | 0 | t2 | no | Type::MEMORY_SOURCE t2 | `.mm18-th` size `round-18.html:3462`, line `round-18.html:3462` |
| Command Center | Audit cells | Geist | 12.5/18.75 400; who, time 500 | 0 | t1, t2, t3 | yes | Type::CELL, Type::CELL_STRONG, Type::CODE | `.au16-r` size `round-18.html:2756`, ink `round-18.html:2756` |
| Customize | Page title | Geist | 24/36 600, ls -0.6 | -0.6 | t1 | no | Type::PAGE_TITLE | 24px and track -0.025em (computed -0.6px) `round-18.html:2341`. Weight 600 `round-18.html:2031`. Line 36px is 1.5 at `round-18.html:16`. `.cc .cc-h h1` 22px at `round-18.html:1791` loses |
| Customize | Card name | Geist | 13.5/20.25 500 | 0 | t1 | no | Type::CARD_NAME | `.cu-t b` size `round-18.html:2787`, weight `round-18.html:2787` |
| Customize | Card line | Geist | 12.5/18.75 400 | 0 | t3 | no | Type::CELL | `.cu-t i` size `round-18.html:2790`, ink `round-18.html:2790` |
| Customize | Routine trigger | Geist Mono | 11.5 400 | 0 | t3 | no | Type::CODE t2 | `.cu-path` size `round-18.html:2791`, ink `round-18.html:2791`, face `round-18.html:2791` |
| Customize | Last run word and time | Geist | 12.5/18.75 400; 12/18 400 | 0 | add, del; t3 | no | Type::CELL; Type::NOTE figs | word 12.5px `round-18.html:2797`. Time 12px `--t3` `round-18.html:2796`, tabular when it is a figure |
| Customize | Connector verb, reach | Geist | 12/18 500; 12/18 400 | 0 | t1; t2 | no | Type::LABEL; Type::NOTE | verb 12px / 500 / `--t1`. Reach 12px / 400 / `--t2` `round-18.html:3468` |
| Customize | Section title, count | Geist | 14/21 600; 12/18 400 | 0 | t1; t3 | no | Type::TITLE; Type::NOTE figs | title 14px / 600 / -0.01em (computed track -0.14px) `--t1` `round-18.html:2621`. Count 12px / 400 / tabular `round-18.html:2622`. Line 21px and 18px are 1.5 at `round-18.html:16` |
| Settings | Sheet page title | Geist | 20/30 600, ls -0.5 | -0.5 | t1 | no | Type::SHEET_PAGE | size 20px on `.sheet .set-w h1` `round-18.html:2832` (24px on `.set-w h1` at `round-18.html:2388` loses). Weight 600 `round-18.html:850`. Track -0.025em `round-18.html:2388` (computed -0.5px). Line 30px is 1.5 at `round-18.html:16` |
| Settings | Nav row | Geist | 13/19.5 500 on, 400 off | 0 | t1, t2 | no | Type::CONTROL, Type::CONTROL_QUIET | size 13px. On weight 500 and `--t1`, off weight 400 and `--t2`. Line 19.5px is 1.5 at `round-18.html:16` |
| Settings | Row label | Geist | 13.5/18.225 500 | 0 | t1 | no | Type::LIST_NAME | size 13.5px from `.app` `round-18.html:104` (a pilot row sets the same 13.5px at `round-18.html:2417`). Weight 500 and line 1.35 on `.sr-l` `round-18.html:852` (computed 18.225px) |
| Settings | Row note | Geist | 12.5/16.875 400 | 0 | t3 | no | Type::LIST_NOTE | size 12.5px and `--t3` on `.sr-l i` `round-18.html:852`. Line 1.35 on `.sr-l` at that same line (computed 16.875px) |
| Settings | Group head | Geist | 12/18 500 | 0 | t3 | no | Type::LABEL | `.set-h` size `round-18.html:2391`, weight `round-18.html:2391`, ink `round-18.html:2391` |
| Settings | Provider state | Geist | 12.5/18.75 400 | 0 | t2 | no | Type::CELL | `.pv-st` size `round-18.html:2404`, ink `round-18.html:2404` |
| Settings | Pilot model | Geist | 12.5/18.75 400 | 0 | t3 | no | Type::CELL t3 | `.pil-m` size `round-18.html:2418`, ink `round-18.html:2418` |
| Settings | Create Pilot question | Geist | 20/30 600 | 0 | t1 | no | Type::SHEET_PAGE | same winning rules as the sheet page title: size `round-18.html:2832`, weight `round-18.html:850`, line `round-18.html:16` |
| Settings | Search and text fields | Geist | 13/19.5 400 | 0 | placeholder | no | none | `.s18-q input` size `round-18.html:3475`, font `round-18.html:3475`, ink `round-18.html:3475` |
| Settings | Sheet title "Settings" | Geist | 14/21 600 | 0 | t1 | no | none | `.sheet-h b` size `round-18.html:2824`, weight `round-18.html:2824` |
| Avatar Studio | Title | Geist | 14/21 600 | 0 | t1 | no | Type::TITLE | `.avs-h b` size `round-18.html:2576`, weight `round-18.html:2576` |
| Avatar Studio | Shuffle link | Geist | 12.5/18.75 500 | 0 | t2 | no | Type::LINK | `.avs-f .lnk` size `round-18.html:2600`, ink `round-18.html:2600` |
| Avatar Studio | Cancel and Save | Geist | 12/18 500 | 0 | t1, bg | no | Type::BUTTON | size 12px `.btn.sm` `round-18.html:86`. Weight 500 from `.btn` `round-18.html:83` |
| Pull request | Repo and number | Geist | 12.5/18.75 400, 500 | 0 | t2, t1 | yes | Type::CELL, Type::CELL_STRONG figs | 12.5px. Number weight 500 `--t1` on `.pv18-repo b` `round-18.html:3600`, tabular `.num` `round-18.html:18`. Repo span weight 400 `--t2` |
| Pull request | Title | Geist | 17/22.1 600, ls -0.255 | -0.255 | t1 | no | Type::PR_TITLE | `.pv18-t` size `round-18.html:3604`, weight `round-18.html:3604`, line `round-18.html:3604`, track `round-18.html:3604`, ink `round-18.html:3604` |
| Pull request | Author, updated | Geist | 12.5/18.75 500, 400 | 0 | t1, t3 | no | Type::CELL_STRONG, Type::CELL | size 12.5px `round-18.html:3605`. Author weight 500 `--t1` `round-18.html:3606`. Updated weight 400 `--t3` |
| Pull request | Checkout command, branches, SHA | Geist Mono | 12/18 400 | 0 | t2, t3 | no | Type::CODE | mono 12px. Command `--t2` `round-18.html:3608`. SHA `--t3` `round-18.html:3661`. Line 18px is 1.5 at `round-18.html:16`. Face `.mono` `round-18.html:2395` |
| Pull request | Tabs | Geist | 13/19.5 500 | 0 | t1 on, t2 off | no | Type::CONTROL | `.pv18-tabs button` size `round-18.html:3614`, weight `round-18.html:3614`, ink `round-18.html:3614` |
| Pull request | Checks pill | Geist | 12.5/18.75 500 | 0 | t2 | yes | Type::CELL_STRONG figs t2 | size 12.5px `--t2` `round-18.html:3617`. Weight 500 and tabular from `.num` `round-18.html:428` and `round-18.html:18` |
| Pull request | Description heading | Geist | 14/21.7 600 | 0 | t1 | no | Type::PROSE_HEAD | `.pv18-md h3` size `round-18.html:3641`, weight `round-18.html:3641`, ink `round-18.html:3641` |
| Pull request | Description prose | Geist | 13.5/20.925 400 | 0 | t2 | no | Type::BUBBLE | size 13.5px, line 1.55, `--t2` on `.pv18-md` `round-18.html:3640` (computed 20.925px). `round-18.html:3641` is the heading, not the paragraph |
| Pull request | Inline code in prose | Geist Mono | 12/18.6 400 | 0 | t1 on s1 | no | none | `.pv18-md code` size `round-18.html:3645`, ink `round-18.html:3645`, face `round-18.html:3645` |
| Pull request | Proof table | Geist | 12.5/19.375 500, 400, 500, 600 | 0 | t3, t1, t2, t1 | no | Type::TABLE_HEAD, Type::TABLE, Type::TABLE_STRONG | 12.5px / 19.375px. Header weight 500 `--t3`, cell 400, number 500, strong cell 600 `--t1` |
| Pull request | Commit message | Geist | 13/19.5 400 | 0 | t1 | no | Type::STEP | size 13px, line 19.5px (`round-18.html:16`), weight 400, `--t1` `round-18.html:3662` |
| Pull request | Ages and durations | Geist | 12/18 500 | 0 | t3 | yes | Type::LABEL figs | size 12px `--t3` `round-18.html:3624`. Weight 500 and tabular from `.num` `round-18.html:428` and `round-18.html:18` |
| Pull request | Check name | Geist Mono | 12.5/18.75 400 | 0 | t1 | no | Type::CHECK_NAME | mono 12.5px / 18.75px / 400 / `--t1` |
| Pull request | Check log | Geist Mono | 11.5/18 400 | 0 | t2 | no | Type::LOG | `.pv18-log pre` size `round-18.html:3678`, line `round-18.html:3678`, ink `round-18.html:3678` |
| Pull request | Diff lines and numbers | Geist Mono | 11.5/20 400 | 0 | t2, t3, syntax | no | DIFF | `.hl code` size `round-18.html:1021` |
| Pull request | File name and folder | Geist | 12.5/18.75 400; 12/18 400 | 0 | t1; t3 | no | Type::CELL; Type::NOTE | name 12.5px `--t1` `round-18.html:3684`. Folder 12px `--t3` `round-18.html:3685` |
| Pull request | Review note | Geist | 12.5/18.75 500; 400 | 0 | t1; t2 | no | Type::CELL_STRONG; Type::CELL | name weight 500 `--t1` `round-18.html:3693` at 12.5px. Body weight 400 `--t2` `round-18.html:3694` |
| Pull request | "Watch until it lands" | Geist | 13/19.5 500; 12/18 400 | 0 | t1; t2 | no | Type::CONTROL; Type::NOTE | title weight 500 `--t1` `round-18.html:3655` at 13px / 19.5px. Note 12px `--t2` `round-18.html:3656` |
| New thread | Headline | Geist | 24/36 600, ls -0.6 | -0.6 | t1 | no | Type::PAGE_TITLE | `.na h1` size `round-18.html:1351`, weight `round-18.html:1351`, track `round-18.html:1351` |
| New thread | Line under it | Geist | 13.5/20.25 400 | 0 | t3 | no | Type::LEAD t3 | `.na-sub` size `round-18.html:1352`, ink `round-18.html:1352` |
| New thread | Setup pill | Geist | 12.5/18.75 400 | 0 | t2 | no | Type::PANEL_ROW t2 | `.na-pill` size `round-18.html:1354`, ink `round-18.html:1354` |
| New thread | Starter card | Geist | 12.5/16.875 500; 11.5/17.25 400 | 0 | t1; t3 | no | Type::STARTER_NAME; Type::STARTER_NOTE | name 12.5px / 500 / line 1.35 (computed 16.875px) `--t1` `round-18.html:1372`. Note 11.5px `--t3` `round-18.html:1373`, line 17.25px is 1.5 at `round-18.html:16` |
| Workspace | Message author, time | Geist | 13.5/20.25 600; 12/18 400 | 0 | t1; t3 | no | Type::CRUMB_TITLE; Type::NOTE figs | author weight 600 `round-18.html:277` at 13.5px / 20.25px (`round-18.html:104` and `round-18.html:16`). Time 12px `--t3` `round-18.html:277`, tabular when it is a figure |
| Workspace | Message body | Geist | 13.5/21.6 400 | 0 | t1 | no | Type::BODY | size 13.5px `round-18.html:104`. Line 1.6 (computed 21.6px), same ratio as `.flow p` `round-18.html:198` |
| Workspace | Tool card name, account | Geist Mono | 13/18 600; 12/16 400 | 0 | t1; t3 | no | Type::ITEM_NAME_STRONG; Type::CAPTION_CODE | name 13px / 18px / 600 / `--t1` `round-18.html:3380`. Account mono 12px / 16px / 400 / `--t3` `round-18.html:3381` |
| Workspace | Scope name, detail | Geist | 13/18 500; 12/16 400 | 0 | t1; t3 | no | Type::ITEM_NAME; Type::CAPTION | name 13px / 18px / 500 / `--t1` `round-18.html:3384`. Detail 12px / 16px / 400 / `--t3` `round-18.html:3385` |

Tabular figures are on the grouped selector `.tick, .num, .ds, .dg-e, .cnt, .rl-n` (`round-18.html:18`), on `.grp-n` (`round-18.html:134`), and on later rules that set `tabular-nums` themselves (a shelf meta line `round-18.html:1914`, a tools count `round-18.html:1702`, an overview value `round-18.html:2963`). `.k18 b` is `b.num`, so the headline figure is tabular. A node roles.md does not mark `tnum` does not get it.

Shimmer is a paint, not a second size: `.sh18` (`round-18.html:3241`) clips a gradient from `--t2` to `--t1` to `--t2`. It is applied to a live subagent name and to the step that is running now. A thread title does not use it.
## 4. Lane M, marks

| Mark | Shape | Size | Stroke / fill | Motion |
|---|---|---|---|---|
| Rail workspace `.rl-ws` | rounded rect, letter, not a dither | 32x32, radius `--r-ctl`, 14px, bg `--t1`, colour `--bg` (`round-18.html:117`) | fill | none |
| Rail icon `.rl` | Phosphor-style svg via `ic()` | button 36x36, radius `--r-ctl`, colour `--t3` (`round-18.html:118`) | `currentColor` | colour/background only (lane I) |
| Rail you `.rl-me` | avatar button | 36x36, radius 12 (`round-18.html:2571`) | | hover bg `--s1` (`round-18.html:2572`) |
| Attention count `.rl-n` | pill | h 16, pad `0 4px`, radius `--pill`, 10px (`round-18.html:123`) | bg `--plan`, colour `--onsky` (`round-18.html:2479`) | none |
| Status dot `.pdot` | circle | 6x6 (`round-18.html:1276`) | bg `var(--c)` | none |
| Live dot on Tools `.lv-dot` | circle | 6x6, bg `--sky` (`round-18.html:1285`) | | none |
| Thread working mark | `.spn-ring` dot sheet. 7 by 7 circles in a 24 viewBox when drawn by `shapeSheet`; the ring spinner is the earlier `.spn-ring .l` dip | row placement `UNSPECIFIED` beyond the svg `width`/`height` passed by JS. Subagent mark is 15 (`round-18.html:5577`). Overview mark is 14 (`round-18.html:5581`) | fill `currentColor`. Unlit `.u` opacity .12 (`round-18.html:495`) | `.l` animation `dip`, duration **1.15s** (`animation-duration` `round-18.html:1893` overrides the 640ms shorthand at `round-18.html:497`). Delay `calc(var(--r) * 150ms)` (`round-18.html:1893`). Curve on the shorthand is `cubic-bezier(.45,0,.55,1)`. Only `.is-live` animates (`round-18.html:2848`) |
| Waiting | `.spn-dots`. `SPIN_OF.wait = 'dots'` (`round-18.html:4152`, `app18.js:5`) | same svg size argument | fill `currentColor`, rest opacity .25 (`round-18.html:509`) | `ping` 1.9s `--soft` infinite, delay `calc(var(--i) * 280ms)` (`round-18.html:509`) |
| Subagent shape | `ring`, `square` or `circle` (`round-18.html:4154`, `app18.js:7`). Square and circle are lit cells, not a second metaphor (`round-18.html:4161` area, `app18.js:14-17`) | 15 in the list, 14 in Overview | dot radius 1.05 under 18px, else 1.3 (`app18.js:15`) | same dip as the ring sheet. Name shimmers only while `subLive` (`round-18.html:5577`) |
| Thread title | text only | | colour `--t1` while working (`round-18.html:2863`) | **no** shimmer and **no** top bar. `::before` is `content:none!important; display:none!important; animation:none!important` (`round-18.html:3237`, `app18.css:5`) |
| Thinking `.spn-wave .w` | vertical bars via keyframes `wave` | `UNSPECIFIED` box | fill `currentColor` | `wave` 2.4s `ease-in-out` infinite, delay `calc(var(--i) * -267ms)` (`round-18.html:511`) |
| Stdout `.spn-braille` | one mono cell | `var(--s)` box, font-size `calc(var(--s) * .92)` (`round-18.html:2483`) | `currentColor` | glyph cycle in JS, skipped when `prefers-reduced-motion` (`round-18.html:3962`) |
| Busy control `.spn-arc` | arc | stroke-width 2.5, track opacity .22 (`round-18.html:2850`, `round-18.html:2851`) | `currentColor` | `.is-live` rotates `arc17` 800ms linear (`round-18.html:2852`) |
| Needs-you mark `.spn-needs` | same dot geometry, still | | colour `--sky` (`round-18.html:499`) | no animation on the needs class beyond the shared `.l` rule. Kit copy: "Waits on you: still, in violet" (`round-18.html:6091`) |
| Queued `.spn-rest` | dots | | `.l` opacity .35 (`round-18.html:500`), `.d` opacity .3 (`round-18.html:52`) | still |
| Done `.spn-done` | check icon from `spin('done')` | | colour `--t3` (`round-18.html:514`) | still |
| Failed `.spn-fail` | | | colour `--del` (`round-18.html:53`) | still |
| People | dithered sphere, Bayer 8, lit from the upper left (`app18.js:28-36`, inlined near `round-18.html` people block). Not letter initials | `--s` on `.person` (`round-18.html:28`) | two inks | `UNSPECIFIED` motion on the sphere itself |
| Pilots `.bot18` | geometric `open-bot-avatar` path, eyes, no dither (`round-18.html:4311-4313`). Organic names remap to geometry (`round-18.html:4322-4324`) | caller `size`. Kit board uses the 100 viewBox | fill is the pilot colour | mood offsets `working [2.5,-1.5]`, `needs [0,-2.5]`, `off [0,3]` (`round-18.html:4310`). Blink duration `UNSPECIFIED` in the HTML |
| Send | `arrowup` icon at 15 inside a 30 circle (`round-18.html:5515`, `round-18.html:3257`) | 30x30 button | glyph `--bg` on `--t1` | press scale in lane I |
| Stop | `stop` icon at 12, same 30 circle, class `is-stop` (`round-18.html:5515`). Background stays `--t1` (`app18.css:27`) | 30x30 | | |
| Context ring `.us17-r` | two circles, r 6 in a 16 viewBox, drawn 13x13 (`round-18.html:5521`) | 13 | track stroke-opacity .22, stroke-width 2; value dash `p/100 * 37.7` of 37.7, rotated -90 | none. No percent glyph beside it (`round-18.html:5518`) |
| Usage bar `.us17-b` | 34x4, radius 2, track `--s2`, fill `--t2` (`round-18.html:2910`, `round-18.html:2911`) | | warn fill `--warn` (`round-18.html:2912`) | width is the percent. No animation named |
| Effort dots `.es18-d` | 5x5 circle (`round-18.html:3314`) | | `--t3`; top stop `#8f7cf2` (`app18.css:84`) | none |
| Effort thumb `.es18-th` | width `--th` 24px (`app18.css:72`), radius `--r-sm` (6), bg `--thumb18`, overhang 5px top and bottom (`round-18.html:3316`) | 24 wide | shadow `0 1px 3px rgba(0,0,0,.28), 0 0 0 .5px rgba(0,0,0,.14)` | left 180ms `--easeout` |
| Ultracode fill | Bayer-8 rects, 56 by 5, not ASCII (`round-18.html:4329-4336`) | the track is 30px tall (`round-18.html:3309`) | violet tones | opacity of `.es18-px` 180ms; hidden until `.is-ultra` (`app18.css:81-82`) |

Reduced motion: `@media (prefers-reduced-motion: reduce)` sets `.spn *` and `.shim` `animation: none !important` and `* { transition-duration: 0ms !important }` (`round-18.html:55`). `.sh18` also drops its sweep unless `data-motion=full` (`app18.css:13`). A non-live spinner does not animate (`round-18.html:2848`).

A cap on how many spinners may move at once is `UNSPECIFIED` in the HTML.

## 5. Lane S, surfaces and components

App grid, last unconditional rule: `52px var(--lw) minmax(0,1fr) var(--pw)` (`round-18.html:1165`) with `--lw: 304px` and `--pw: 456px` (`round-18.html:1240`). Agent with the panel open is `52px var(--lw) minmax(0,1fr) minmax(0,1fr)` (`round-18.html:2000`). Snap `"60"` is `3fr 2fr` (`round-18.html:2524`). Snap `"40"` is `2fr 3fr` (`round-18.html:2978`). Command Center, artifacts, settings, customize collapse the list and the panel to `52px 0 minmax(0,1fr) 0` (`round-18.html:1170`, `round-18.html:2778`).

| Piece | Geometry | Colour |
|---|---|---|
| Rail `.rail` | column 52. flex column, gap 4, pad `10px 0 12px`, border-right 1px `--line` (`round-18.html:116`) | `--bg2` |
| List `.list` | width `--lw` (304 default), min-width 0, border-right 1px `--line` (`round-18.html:127`) | `--bg2` |
| List scroll `.ll` | flex 1, pad `6px 10px 28px` (`round-18.html:1596`) | |
| Shelf `.grp` | margin `0 0 22px` (`round-18.html:1863`) | |
| Shelf header `.grp-h` | h 28, pad `0 8px`, gap 8, radius `--r-sm`, width 100% (`round-18.html:1251`) | colour `--t3` |
| Shelf rule `.grp-r` | flex 1, h 1, bg `--line` (`round-18.html:900`) | |
| Row `.ar.card` and `.ar.card.l3` | grid was `20px minmax(0,1fr)` (`round-18.html:1599`). The 3-line row is flex, gap 3, pad `9px 10px 10px`, radius 10 (`round-18.html:1906`). Min-height of generic `.ar` is 64 (`round-18.html:539`); `.ar.card` min-height 0 (`round-18.html:907`) | bg transparent, no shadow (`round-18.html:1257`) |
| Row icon column `.ar-f` | 28 (`round-18.html:540`). Compact density 22 (`round-18.html:561`) | |
| Idle | title `--t2`, weight 450 (`round-18.html:2862`) | bg none |
| Hover | bg `--hov` on `.ll .ar:hover` (`round-18.html:2491`). Working hover also `--hov` (`round-18.html:2860`) | |
| Selected `[aria-current=true]` | bg `--sel` (`round-18.html:2861`), including hover | title `--t1` weight 500 (`round-18.html:2863`). Second line `--t2` |
| Working | title `--t1` weight 500. No wash (`round-18.html:2859` background transparent). No top loader (`round-18.html:3237`) | status `--t2`, spinner `--t1` (`round-18.html:1071`) |
| Waiting | `.st18.is-wait .st18-l` colour `--t2` (`round-18.html:3512`) | dots, not a wash |
| Needs you | title `--t1` weight 500 (`round-18.html:2863`). Older inset `2px` `--sky` on `.ar.card.s-needs` (`round-18.html:1075`) loses if a later rule clears the shadow. `.ar.card` sets `box-shadow: none!important` (`round-18.html:1257`), so the inset does not paint | status colour `--sky` (`round-18.html:1070`) |
| Plan | title `--t1` weight 500 (`round-18.html:2863`) | status `--plan` (`round-18.html:1070`) |
| Failed | not current: title `--t2` weight 450 (`round-18.html:3238`). Current: `--t1` weight 500 | status `--del` (`round-18.html:1070`) |
| Paused | not current: title `--t2` weight 450 (`round-18.html:3238`) | status `--t3` (`round-18.html:1073`) |
| Settled | no `.s-settled` colour rule. Treat as idle (`--t2`, weight 450) | `UNSPECIFIED` as its own class |
| Hover actions `.ar-x` | absolute, top 6, right 6, pad 2, gap 2 in `.ll` (`round-18.html:2871`), radius 8, opacity 0 until hover or focus-within (`round-18.html:1927`, `round-18.html:1930`). Buttons `.ib.xs` are 24x24 in the list (`round-18.html:2872`) | bg `--s1`, or `--s2` when the row is current (`round-18.html:2070`) |
| Top bar `.tb` | h 48, gap 6, pad `0 10px` (`round-18.html:186`) | no bottom border in that rule |
| Reading `.flow` | gap 22 (`round-18.html:197`). Maximum width `UNSPECIFIED` (the composer wrap is 800, not the reading column) | |
| Bubble `.bub` | max-width 78%, pad `9px 14px`, radius `--r-card` (12) (`round-18.html:201`). Your bubble radius 19 (`app18.css:314`) | bg `--s1` |
| Subagent block `.dg` | flex, gap 2, no radius, no shadow, no pad (`round-18.html:970`) | |
| `N more` `.dg-more` | h 32, gap 10, pad `0 8px`, radius `--r-row`, 12.5px, colour `--t3` (`round-18.html:2148`) | copy is `` `${rest.length} more:` `` plus names (`round-18.html:4518`) |
| Inspector `.ins` | top 56, right 12, bottom 12, width `min(400px, calc(100% - 80px))`, radius 16, shadow `--shadow`, z 30 (`round-18.html:2530`). `.ins.ins18` width `min(460px, calc(100% - 80px))` (`round-18.html:3532`, `app18.css:301`) | bg `--bg` |
| Relay `.rl18` | pad `1px 0 1px 10px`, gap 3, inset 1px line (`round-18.html:3719`) | |
| Composer wrap `.cz-w` | width 100%, max-width 800, margin `0 auto`, pad `0 28px 10px` then padding-bottom 14 (`round-18.html:1936`, `round-18.html:1658`, `round-18.html:2076`) | |
| Composer box `.cz.c17` (live `.cz.c18` too) | radius 16, pad 0, gap 0 (`round-18.html:2884`). Focus ring is an inset 1px (`round-18.html:2887`, `round-18.html:2888`) | dark `#181818` (`round-18.html:2885`), light `#ffffff` (`round-18.html:2886`) |
| Plus, mic `.c18-r` | 30x30, pill (`round-18.html:3248`). Plus bg `--s1` (`round-18.html:3250`). Mic on: bg `--s2`, colour `--t1` (`app18.css:20`) | |
| Model pill `.c18-me` | h 30, pad `0 10px 0 12px`, gap 5, pill, bg `--s1` (`round-18.html:3252`) | hover `--s2` (`app18.css:22`) |
| Send / stop `.c18-go` | 30x30, pill (`round-18.html:3257`) | bg `--t1`, colour `--bg` |
| Picker `.menu.mp18` | width 300, pad 6 (`round-18.html:3261`, `app18.css:30`) | menu bg `--bg`, radius `--r-card`, shadow `--shadow`, z 70 (`round-18.html:71`, z `round-18.html:2844`) |
| Picker row `.mp18-r` | h 32, radius `--r-row` (`app18.css:36`) | hover / focus-within / current `--s1` |
| Effort track `.es18-tr` | h 30, radius `--r-ctl`, bg `--s2` (`round-18.html:3309`) | fill mixes `--t1` at 14% into `--s2` (`app18.css:79`) |
| Foot `.us.us17` | h 28, 11.5px, colour `--t3` (`round-18.html:2903`) | |
| Overview `.ov` | width 252, pad `14px 16px 20px 0`, gap 10 (`round-18.html:1288`) | cards `.oc` bg `--bg`, radius `--r-card`, inset line, pad 6 (`round-18.html:1290`, `round-18.html:1535`) |
| Tools tile `.th18-t` | h 44, pad `0 12px`, gap 10, radius 10 (`round-18.html:3340`) | `--card18`, inset `--line` |
| Command card `.k18` | pad `14px 16px`, radius 12, columns `32px 1fr`, gap 12 (`round-18.html:3416`) | `--card18` |
| Machine row `.mx18-h` | h 52, pad `0 14px`, columns `20px 1fr 150px 64px 40px 14px`, gap 12, radius 12 (`round-18.html:3428`) | |
| Memory row `.mm18-r` | columns `96px 1fr 180px`, gap 16, pad `12px 4px`, border-top `--line` (`round-18.html:3454`) | |
| Customize row `.cn18` | columns `32px 140px 1fr auto auto`, gap 14, pad `12px 14px`, radius 12 (`round-18.html:3466`) | `--card18` |
| Settings sheet `.sheet` | width `min(980px, calc(100vw - 48px))`, height `min(680px, calc(100vh - 48px))` (`round-18.html:3472`, `app18.css:241`), radius 20, bg `--bg`, shadow `--shadow` (`round-18.html:2821`) | scrim `.sheet-w` fixed inset 0, z 55 (`round-18.html:2817`) |
| Settings split | `228px minmax(0,1fr)` when `[data-s18]` (`round-18.html:3473`) | |
| Settings search `.s18-q` | h 34, pad `0 10px`, gap 8, radius 9, bg `--s1` (`round-18.html:3474`) | off 4px grid (34, 9) |
| Settings card `.s18-card` | pad `0 16px`, radius 12, margin `0 0 24px` (`round-18.html:3479`) | `--card18`, inset `--line` |
| Sheet header `.sheet-h` | h 52, pad `0 10px 0 20px` (`round-18.html:2823`) | |
| Avatar studio `.avs` | fixed, left 64, bottom 16, width 600, max-width `calc(100vw - 80px)`, radius 18, z 60 (`round-18.html:2573`) | bg `--bg`, shadow `--shadow` |
| Menu `.menu.m18` | min-width 248, pad 6 (`round-18.html:3323`). Tools plus `.tp18` width 280 (`round-18.html:3334`). New message `.nm18` width 280 (`app18.css:317`) | z 70 over sheet z 55 |
| Menu row `.m18-r` | h 32, gap 10, pad `0 10px`, radius `--r-row` (`app18.css:93`) | hover `--s1` |
| Toggle `.tgl` | 36x22, pill, bg `--s3` (`round-18.html:853`). Knob 16x16 at left 3, white (`round-18.html:854`). On: track `--t1`, knob `translateX(14px)` (`round-18.html:855`). Dark on-knob `--bg` (`round-18.html:856`) | |
| Segment `.seg` | gap 2, pad 2, bg `--s1` (`round-18.html:92`). Button pad `3px 10px` (`round-18.html:93`) | pressed colour `--t1`. Fill of the pressed segment `UNSPECIFIED` on `.seg button[aria-pressed=true]` beyond colour |
| Primary button `.btn.pri` | h 30, pad `0 12px`, radius `--r-ctl` (`round-18.html:83`) | bg `--t1`, colour `--bg` (`round-18.html:85`) |
| Secondary `.btn` | same box | bg `--s1`, colour `--t1` |
| Connect `.btn.cta18` | h 30, pad `0 16px`, radius `--r-ctl`, weight 600 (`app18.css:292`) | bg `--plan`, light text `#fff`, dark text `#0e0e0e` (`round-18.html:3525`) |
| Ghost | no `.btn.ghost` rule | `MISSING` |
| Icon button `.ib` | 30x30, radius `--r-ctl` (`round-18.html:87`). `.sm` 28, `.xs` 22 (`round-18.html:89`) | colour `--t2` |
| Chip `.chip` | h 26, gap 6, pad `0 10px`, pill (`round-18.html:90`) | bg `--s1`, colour `--t2` |
| Badge | no `.badge` rule. The rail count is `.rl-n` | |
| Tooltip `.tip` | max-width 260, pad `6px 9px`, radius `--r-sm`, 12px (`round-18.html:1104`) | bg `--t1`, colour `--bg`, z 80 (`round-18.html:2845`) |
| Resize `.rz` | width 9, z 20 (`round-18.html:1171`). List handle at `left: calc(52px + var(--lw))` (`round-18.html:1175`) | |

Pressed buttons scale to .96 (`.btn:active`, `.ib:active`, `.cz-go:active`, `round-18.html:1870`). Disabled `.btn` and `.cz-go` are opacity .4 (`round-18.html:1873`). Disabled Connect stays opacity 1 on `--plan` (`round-18.html:3528`).

## 6. Lane I, interaction and motion

Global focus ring: `button`, `textarea`, `input`, `[role=button]` use `outline: 2px solid var(--sky)` on `:focus-visible` (`round-18.html:21`). Menus, the picker and the effort stops set `outline: 0` and draw their own (`round-18.html:3325`, `app18.css:94`, `round-18.html:2947`).

Under `prefers-reduced-motion: reduce`, every transition duration is 0ms with `!important` (`round-18.html:55`). That beats the 120ms fade cap in `PHILOSOPHY.md:46`. Spinner and shimmer animations stop (`round-18.html:55`). `.sh18` stops unless `data-motion=full` (`app18.css:13`). Hover-action icons under `data-motion=reduced` do not travel; their opacity transition is 120ms linear (`round-18.html:1048`).

Simultaneous animation cap: `UNSPECIFIED` in the HTML and the JS.

| Component | Rest | Hover | Pressed | Focus-visible | Disabled | Selected | Duration | Click / keys |
|---|---|---|---|---|---|---|---|---|
| Rail `.rl` | colour `--t3` | bg `--s1`, colour `--t1` (`round-18.html:119`) | `UNSPECIFIED` on `.rl:active` | outline 2px `--sky` (`round-18.html:21`) | `UNSPECIFIED` | `[aria-pressed=true]` bg `--s2`, colour `--t1` (`round-18.html:120`) | colour and background use the shared control transition 120ms `--easeout` plus transform 90ms where `.ib` applies (`round-18.html:1865`) | `UNSPECIFIED` which control sets `data-view`. Escape and chords are below |
| Row | transparent | `--hov` (`round-18.html:2491`) | `UNSPECIFIED` | the row is `[role=button]` in the key handler | `UNSPECIFIED` | `--sel` (`round-18.html:2861`) | background 120ms `--easeout` (`round-18.html:906`) | Click on `[data-open-row]` outside a button opens the thread (`round-18.html:6749-6750`). Enter or Space on `.ar[role=button]` clicks it (`round-18.html:7123`). Double-click renames when the target is `[data-rename]` (`round-18.html:7075`) |
| Hover actions | opacity 0 | opacity 1 (`round-18.html:1930`) | icon scale .96 via `.ib:active` | focus-within shows them | `.ib[disabled]` in a section is opacity .35 (`round-18.html:1649`) | current row uses `--s2` behind the cluster | opacity `--t-hover` (120ms) `--easeout` (`round-18.html:1927`). Icons delay 0 / 20 / 40 ms (`round-18.html:928`) | `UNSPECIFIED` which of pin, rename, settle, archive is bound on each `.ib` in the last list renderer. Do not invent the set |
| Menu `.menu` | | row `--s1` | `UNSPECIFIED` | row outline 0, bg `--s1` | `.menu-r[disabled]` opacity .45 (`round-18.html:648`) | `aria-pressed` paints the trailing icon `--t1` (`round-18.html:76`) | enter `mIn` `--t-menu` (160ms) `--easeout` (`round-18.html:644`, `round-18.html:488`). Keyframes from opacity 0, translateY(-4px), scale(.98) (`round-18.html:645`) | Escape closes and restores focus (`round-18.html:7106`). ArrowUp/ArrowDown move `.mm-r` when the menu has class `mm` (`round-18.html:7113`). ArrowLeft/ArrowRight change effort (`round-18.html:7114`). Context menu key or Shift+F10 opens `ctxHtml` (`round-18.html:7122`) |
| Model pill | | `--s2` | | | | | 120ms | Click `data-pick=model` calls `mpOpen` (`round-18.html:6757`). Shift+Ctrl/Cmd+M opens the model menu (`round-18.html:7126`) |
| Picker keys | | | | search focuses on open (`app18.js:765`) | | | slider grid rows 180ms `--easeout` (`app18.css:57`) | ArrowDown/ArrowUp on `[data-model17]` (`app18.js` key handler, HTML `round-18.html:6233`). Enter on the query clicks the first row (`round-18.html:6234`). Picking a model sets `MP.edit` and opens the slider (`round-18.html:6774`) |
| Effort | track `--s2` | `UNSPECIFIED` on the track | `.es17-s:active i` scale .9 is the old squares (`round-18.html:2946`), not the es18 thumb | focus ring `0 0 0 2px var(--sky)` on the thumb (`app18.css:87`) | | `aria-checked` on `.es18-hit` | thumb and fill 180ms `--easeout` (`round-18.html:3316`, `app18.css:79`). Reduced: transitions none (`app18.css:88-89`) | Pointer and `data-eff17` clicks. `effSet` writes `--p` and toggles `.is-ultra` only for `Ultracode` (`app18.js:780-784`) |
| Plus / mic | plus `--s1` | `--s2` (`app18.css:18`) | `.ib` scale does not apply; `.c18-r` has no `:active` scale of its own | outline 2px | `UNSPECIFIED` | mic `[aria-pressed=true]` gets `.is-on` | 120ms `--easeout` | `data-czplus18` opens the plus menu (`tpOpen` in `app18.js:790`). `data-mic18` toggles `aria-pressed` (`app18.js:848` area) |
| Send / stop | `--t1` / `--bg` | `UNSPECIFIED` fill change | scale .96 (`round-18.html:1870`) | outline 2px | opacity .4 (`round-18.html:1873`) | stop is the working state, not a toggle colour | 120ms plus transform 90ms (`round-18.html:1865`) | Enter in `.cz textarea` without Shift sends (`round-18.html:7121`). Shift+Enter does not. Escape in an empty composer interrupts a working thread (`round-18.html:7108`) |
| Tooltip | hidden | after 500ms if still hovered (`round-18.html:7140`) | mousedown hides (`round-18.html:7143`) | `:focus-visible` shows immediately (`round-18.html:7142`) | | | enter `tipIn` 120ms `--easeout` (`round-18.html:1104`) | mouseout hides at once. No 300ms warm handoff in this listener (`round-18.html:7141`) |
| Sidebar drag | `--lw` 304 | handle `::after` `UNSPECIFIED` without opening `.rz:hover::after` | capture on pointerdown (`round-18.html:7164`) | focus ring width 3 on `::after`, outline 0 (`round-18.html:1173`, `round-18.html:1174`) | hidden when list is off (`round-18.html:1176`) | | `UNSPECIFIED` width tween. The value jumps with the pointer | Clamp list **232..440**, panel **340..760** (`round-18.html:7163`). Double-click clears the inline property (`round-18.html:7170`). ArrowLeft/ArrowRight step 16px (`round-18.html:7171`) |
| Thread drag | | | | | | | `UNSPECIFIED` | `dragstart` on `[data-drag-row]` or `[data-drag-sec]` (`round-18.html:7182`) |
| Overview peek | closed when tools are closed |  | | focusin opens | | | close delay 240ms (`round-18.html:7175`) | Pointer or focus on `[data-ov-btn]` or `[data-mn] .ov` (`round-18.html:7174-7179`) |
| Screen change | | | | | | | fade 140ms `--easeout` via `.v18-in` (`app18.css:355`). Class removed after 180ms (`app18.js:820`) | Mutation of `data-view`, `data-cur`, `data-chat` |
| Sheet | | | | | | | `sheet16` 220ms `--soft` (`round-18.html:2821`). Reduced: animation none (`round-18.html:2836`) | Settings opens as this sheet. Exact button binding `UNSPECIFIED` beyond the rail/settings control that calls the settings page |
| Audit fold | | | | | | | grid-template-rows 160ms `--easeout` (`app18.css:348`). Fallback timeout 260ms (`app18.js:834`) | |
| Subagent drawer | | | | | | | `ins16` 200ms `--soft` (`round-18.html:2530`) | Message focuses the drawer field (`app18.js:801`). Enter sends (`app18.js:807-809`) |
| Toggle | `--s3` | `UNSPECIFIED` | `UNSPECIFIED` | outline 2px | `UNSPECIFIED` | track `--t1`, knob slides 14px | track 120ms `--easeout` (`round-18.html:853`). Knob `--t-panel` (200ms) `--soft` (`round-18.html:854`) | `UNSPECIFIED` click handler beyond `aria-checked` |
| Primary / secondary button | see lane S | `.btn:not(.pri):hover` exists; colour `UNSPECIFIED` here without a dedicated dump | scale .96, 90ms | outline 2px | opacity .4, no scale (`round-18.html:1873`) | | background 120ms `--easeout` (`round-18.html:1865`) | |
| List keyboard | | | | | | | | Ctrl/Cmd+K opens command palette (`round-18.html:7127`). Ctrl/Cmd+N new agent (`round-18.html:7128`). Ctrl/Cmd+1 Command Center (`round-18.html:7129`). Shift+Tab in the composer cycles permission modes except `full` (`round-18.html:7120`). Digits 1-9 pick a permission row when the menu has class `pm` (`round-18.html:7117`) |
| Composer permission | | | | | | | | The live composer function (`round-18.html:5512-5516`) has plus, model/effort, mic, send. It does not render a permission control |

Clocks: `.tick[data-el]` increments every 1000ms unless reduced motion or `[data-done]` (`round-18.html:3963`).

## 7. Conflicts resolved

HTML wins. Eighteen conflicts.

| # | Topic | Other source | HTML | Winner |
|---|---|---|---|---|
| 1 | Settings sheet | `.claude/skills/nova-design/SKILL.md:56` says `940 x 660` | `min(980px, calc(100vw - 48px))` by `min(680px, calc(100vh - 48px))` (`round-18.html:3472`). Study note "980 by 680" (`round-18.html:6084`). `.claude/skills/nova-gpui/SKILL.md:89` says `980 x 680` | 980 x 680 |
| 2 | Sidebar default and clamp | GPUI skill `260-304`, clamp `220..440` (`nova-gpui/SKILL.md:90`). `units.rs` `SIDEBAR_W` 280, min 220, max 420 (`units.rs:122`, `units.rs:131-132`) | `--lw: 304px` (`round-18.html:1240`). Drag clamp 232..440 (`round-18.html:7163`). `native/scenes/src/v2/mod.rs:42-44` already says 304, 232, 440 | default 304, clamp 232..440 |
| 3 | Ultracode accent | Design skill: ASCII accent at Ultracode (`nova-design/SKILL.md:53`). GPUI skill: zero ASCII (`nova-gpui/SKILL.md:51`). Dead function text still mentions ASCII (`round-18.html:5234`) | The later `effSlider` draws `.es18` and `ULTRA_FILL` Bayer rects (`round-18.html:5529-5536`, `round-18.html:4329-4336`). No `░▒▓█` in that function | pixel dither, no ASCII |
| 4 | What `dots` means | Design skill: `dots` = searching, `wave` = thinking (`nova-design/SKILL.md:32`). GPUI skill: `dots` = waiting (`nova-gpui/SKILL.md:55`) | `SPIN_OF.wait = 'dots'` (`round-18.html:4152`). Kit board also labels a second dots specimen "Searches" (`round-18.html:6091`) | In the app, waiting is dots. Wave remains the thinking specimen on the kit board |
| 5 | Subagent spinner | Design skill: do not mix braille beside ring (`nova-design/SKILL.md:30`). GPUI skill: subagent rows are ring, square or circle, never braille (`nova-gpui/SKILL.md:57`) | `SUB_SHAPES = ['ring','square','circle']` (`round-18.html:4154`). Braille is the command specimen (`round-18.html:6091`) | ring, square, circle on subagents. Braille only for command output |
| 6 | Thread-title shimmer | Design skill: shimmer on the live line (`nova-design/SKILL.md:21`). GPUI skill: shimmer only on subagent titles, never thread titles (`nova-gpui/SKILL.md:52`) | "its title never shimmers" (`round-18.html:4151`, `app18.js:4`). CSS kills the working-row `::before` (`round-18.html:3237`). `.sh18` is applied on the subagent name (`round-18.html:5577`) | no shimmer on thread titles. Shimmer on a live subagent name. 2.4s linear (`round-18.html:3241`) |
| 7 | Top bar height | GPUI skill `44 px` (`nova-gpui/SKILL.md:99`). `HEADER_H` 56 (`units.rs:190`) | `.tb` height 48 (`round-18.html:186`) | 48 |
| 8 | Composer / reading width | GPUI skill about 840 (`nova-gpui/SKILL.md:101`). `CONTENT_COLUMN` 880 (`units.rs:195`) | `.cz-w` max-width 800 (`round-18.html:1936`). Reading `.flow` max-width `UNSPECIFIED` | composer wrap 800. Do not invent 840 or 880 for it |
| 9 | `--sky` vs `Theme::primary` | Kit primary is `#0b63bd` / `#7cc4ff` (`theme.rs:167`, `theme.rs:253`). Early HTML `--sky` was those blues (`round-18.html:13` first assignment, overridden) | Last `--sky` is `#6e56cf` / `#a594ff` (`round-18.html:2476`, `round-18.html:2475`), the same as `--plan` | focus rings and the late `--sky` are violet, same as plan |
| 10 | Selected fill | `Theme::selected` `#eaeaea` / `#262626` (`theme.rs:134`, `theme.rs:221`) | `--sel` `#ececec` / `#242424` (`round-18.html:2476`, `round-18.html:2475`) | `--sel` |
| 11 | Dark hover | `Theme::hover` dark `#1f1f1f` (`theme.rs:223`). GPUI skill sidebar `#191919` (`nova-gpui/SKILL.md:26`) | list hover `--hov` dark `#1b1b1b` (`round-18.html:2475`). Rail/list ground `--bg2` `#0e0e0e` (`round-18.html:13`) | hover `#1b1b1b`, ground `#0e0e0e` |
| 12 | Green | `Theme::ok` `#14753f` / `#3fc27a` (`theme.rs:169`, `theme.rs:255`). Design skill `--add` `#13753C` light text and `#1FB85C` dark (`nova-design/SKILL.md:22`) | Three greens: `--add` `#1fb85c` (`round-18.html:12`), light text `#13753c` (`round-18.html:1515`), `--ok` `#16794a` / `#4ade80` (`round-18.html:1581`, `round-18.html:1580`), `--ok18` `#13753c` / `#1fb85c` (`round-18.html:3595`, `round-18.html:3594`) | use the variable the control already uses. Status text in `.ds` / `.st-f` uses the scoped `--add` / `--del`. PR pass uses `--ok18` |
| 13 | Amber | `Theme::warn` `#a8560c` / `#f0a65a` (`theme.rs:171`, `theme.rs:256`) | `--warn` `#c2410c` / `#fb923c` (`round-18.html:488`, `round-18.html:489`) | `--warn` |
| 14 | Dark composer fill | GPUI skill `t.composer` `#1F1F1F` (`nova-gpui/SKILL.md:27`). Kit `composer_box` dark is `#141414` (`theme.rs:218`) | `.cz-w .cz.c17` is `#181818` (`round-18.html:2885`) | `#181818` dark, `#ffffff` light (`round-18.html:2886`) |
| 15 | Menu motion | GPUI skill: context menus `INSTANT` 0ms (`nova-gpui/SKILL.md:65`). Philosophy: 100+ times a day is 0ms (`PHILOSOPHY.md:30`) | `.menu` runs `mIn` 160ms `--easeout` (`round-18.html:644`) | 160ms ease-out enter |
| 16 | Tooltip delay | Philosophy 400-500 cold, then 0ms for 300ms (`PHILOSOPHY.md:48`). GPUI skill 450 / 300 (`nova-gpui/SKILL.md:68`) | cold 500ms, hide on mouseout, no warm group (`round-18.html:7140-7141`) | 500ms, no warm handoff |
| 17 | Reduced-motion fades | Philosophy caps fades at 120ms and snaps travel to 0 (`PHILOSOPHY.md:46`) | `transition-duration: 0ms !important` on `*` (`round-18.html:55`) | 0ms transitions while the OS reduce flag matches |
| 18 | Sheet vs menu layer | Design skill z 70 over 55 (`nova-design/SKILL.md:56`). Early `.menu` z-index is 50 (`round-18.html:71`) | last `.menu` z-index 70 (`round-18.html:2844`). `.sheet-w` z-index 55 (`round-18.html:2817`). Tooltip z 80 (`round-18.html:2845`) | menu 70, sheet 55, tip 80 |

`units.rs` `WINDOW_W` 1404 and `WINDOW_H` 864 (`units.rs:115-116`) do not appear in the prototype. The study frame is the viewport minus nothing but its own 48px bar. Window size for GPUI is `UNSPECIFIED` by the HTML. Do not treat 1404x864 as a round-18 measurement.

## 8. Checklist

### Lane T

- Body inside `.app` is 13.5px Geist, weight 400, colour `--t1`.
- Shelf header is 11.5px weight 500 `--t3`. Row title is 14px. Idle and not-current failed/paused titles are `--t2` weight 450. Working, needs, plan and the current row are `--t1` weight 500.
- Second line is 12.5px `--t3`, `--t2` when selected.
- Composer field is 14.5px, line-height 1.55. Model pill is 13px.
- Relay is 12px `--t2` with 11.5px names. No middle dot. Separators are gaps.
- `.num`, `.grp-n` and the usage figures that set `tabular-nums` use it. Do not add it to a node the CSS does not.
- Mono is Geist Mono at the size in the table (12px on `.mono`, 11px on the foot mono).

### Lane M

- Working thread: ring sheet, 1.15s dip, clock, title not shimmering, no top hairline animation.
- Waiting: dots, 1.9s ping. Subagents: ring, square or circle at 15px, shimmer on the name only while live.
- Braille only for command output. Arc only on a busy control, 800ms linear, stroke 2.5.
- Needs-you mark is still and violet (`--sky` / `--plan`).
- Send is a 30 circle, arrow-up 15, `--t1` fill. Stop is the stop icon at 12 in the same circle.
- Context ring is 13px, stroke 2, no percent beside it. Usage bar is 34x4 with the percent on the bar's other side.
- Ultracode fill is the Bayer rect strip, thumb 24px `--thumb18`.
- People are dither spheres. Pilots are geometric bots. No initials.

### Lane S

- Grid is 52, then 304, then the reading column, then the panel. Overview is 252 on the ground, not a fourth column with a left rule.
- Thread row radius 10, pad `9px 10px 10px`, gap 3. Selected fill `--sel`. Hover `--hov`. No running wash.
- Composer box radius 16, dark `#181818`, light `#ffffff`, max wrap 800.
- Settings sheet 980x680, radius 20, nav 228, z 55, menus z 70.
- Cards that use `--card18` are `#f9f9f9` / `#1a1a1a` with a 1px inset `--line`, radius 12.
- Buttons: primary inverted `--t1`/`--bg`, secondary `--s1`, Connect `--plan`. No ghost style unless you add a source.
- The 48px study bar, Study/App/Kit switch, kit specimens and toast host are absent.

### Lane I

- Row click opens the thread. Enter/Space activates `.ar[role=button]`.
- Hover actions fade in 120ms and do not push the title.
- Menus enter in 160ms ease-out, not 0ms. Escape closes them.
- Tooltips wait 500ms and do not hand off warm.
- Sidebar drag clamps 232..440. Double-click resets. Arrows step 16.
- Enter sends. Shift+Enter does not. Escape on an empty working composer interrupts.
- Model and effort are one pill. Choosing a model opens the slider. Ultracode is the only `.is-ultra`.
- Reduced motion: transition duration 0, spinner and shimmer animations off.
- Ctrl/Cmd+K, Ctrl/Cmd+N, Ctrl/Cmd+1, Shift+Ctrl/Cmd+M match `round-18.html:7126-7129`.
- Fixture names from the prototype are not compiled into `NovaV2::live`.
