# Nova Design Philosophy & Quantified Interface Laws

> **Purpose:** Ground Nova's Brand Book, HTML studies, and native GPUI kit in **verifiable, quantified design laws** drawn from classical design books, Apple HIG, and top design-engineering canon — so every layout, spacing, color, and motion decision has an objective **rule** and a **reason why**, never guesswork.

---

## 1. The Canon (Primary Sources & Why They Matter)

| Source | Domain | Core Law We Quantify in Nova |
|---|---|---|
| **Apple Human Interface Guidelines (macOS)** | Desktop ergonomics, geometry, physics | Concentricity (`R_outer = R_inner + padding`), optical alignment over math centering, 13–14pt desktop body with zero Ultralight/Thin UI weights, interruptible physics, reduced-motion parity. |
| **Emil Kowalski** (`animations.dev`, Sonner, Vaul) | Motion engineering | **Frequency Law** (100+x/day = 0 ms), **<300 ms ceiling**, **`ease-out` for enter/exit**, **`ease-in` banned** for UI, warm-group tooltip handoff. |
| **Rauno Freiberg** (*Invisible Details of Interaction Design*, `devouringdetails.com`) | Micro-interaction craft | Code as material, zero animation on high-frequency context menus, spatial origin continuity, forgiving pointer/drag bounds. |
| **Karri Saarinen / Linear** (Linear Method, LCH theming) | Desktop engineering workbench | Near-black floor (no `#000000` halation), perceptual surface ladder (LCH/OKLCH), opacity hairlines over drop-shadow soup, **single chromatic accent**, speed as a design feature. |
| **Dieter Rams** (*Ten Principles for Good Design*) | Restraint & honesty | *Weniger, aber besser* ("Less, but better"): subtract dividers, boxes, and chrome until removing one more element breaks comprehension. |
| **Edward Tufte** (*The Visual Display of Quantitative Information*) | Telemetry & density | **Data-Ink Ratio** (maximize data pixels / total pixels), zero chartjunk, tabular numerals (`tabular-nums`), small multiples over boxed stat soup. |
| **Robert Bringhurst** (*The Elements of Typographic Style*) | Typography | Reading measure **45–75 ch**, leading inversely proportional to size, tracking tight on headings / loose on micro-labels, tabular figures for tables and timers. |
| **Adam Wathan & Steve Schoger** (*Refactoring UI*) | Tactical UI guardrails | 4–6 type sizes per view, hierarchy via weight + ink before size, 4px/8px grid, Gestalt proximity (`inner_gap < outer_gap`), de-emphasize secondary chrome. |
| **Don Norman** (*Design of Everyday Things*) & **Jef Raskin** (*The Humane Interface*) | Cognitive ergonomics | **Fitts's Law**, **Hick's Law**, **Doherty Threshold (<400 ms)**, **Nielsen 100 ms instant threshold**, mode-error prevention at the locus of attention. |
| **Community Benchmarks** (`vercel-labs/web-design-guidelines`, `laws-of-ux`, `jakubkrehel/skills`) | Executable agent rules | Turning qualitative taste into mechanical, auditable pass/fail checks that agents and CI can verify on every build. |

---

## 2. Quantified Laws for Nova (Rule + Reason Why + Mechanical Check)

### Law A — Motion & Perceived Speed (Apple HIG + Kowalski + Freiberg + Nielsen)

1. **The Frequency Rule (When NOT to Animate)**
   - **Rule:**
     - **High frequency (100+x/day — context menus, keyboard list selection, tab switching, typing):** `0 ms` (instant snap, zero entry animation).
     - **Medium frequency (tens/day — hover washes, focus rings, disclosure chevrons):** `80–150 ms`.
     - **Low frequency (occasional — popovers, split panels, drawers, route transitions):** `150–260 ms`.
     - **Rare (first-run onboarding, marketing hero):** up to `400 ms`.
   - **Why:** Animation adds latency proportional to repetition. A 200 ms fade on a context menu or row switch feels delightful once and sluggish on the 50th time that hour.
2. **The 300 ms Ceiling & Human Perception Thresholds**
   - **Rule:** No standard interactive UI transition exceeds `260 ms` (hard cap `300 ms`). Direct manipulation feedback responds in `< 100 ms` (Nielsen instant threshold); complex state updates stay `< 400 ms` (Doherty threshold).
   - **Why:** Above 300 ms, the human brain stops perceiving the motion as a direct extension of the click and begins perceiving waiting.
3. **The Easing Law (`ease-in` is Banned)**
   - **Rule:**
     - **Arrivals & Exits:** `ease-out` (e.g., `cubic-bezier(0.22, 1, 0.36, 1)` or `cubic-bezier(0, 0, 0.58, 1)`), with exits at `~0.7x` arrival duration (`80–100 ms`).
     - **On-Screen Spatial Travel (sliding indicators, split panes):** `ease-in-out` (`cubic-bezier(0.42, 0, 0.58, 1)`).
     - **Continuous Loops (shimmer, spinners):** `linear` — and **strictly active-only** (zero idle/decorative animation).
     - **Never use `ease-in` for UI elements.**
   - **Why:** `ease-in` starts slow right when the user's eye is locked on the trigger, creating perceived lag. `ease-out` delivers immediate velocity on frame 1 and settles calmly.
4. **Interruptibility & Reduced Motion**
   - **Rule:** Every transition retargets smoothly from its current interpolated value (never snapping back to 0). Under `prefers-reduced-motion` / Settings Reduced Motion, spatial travel snaps to `0 ms` and opacity fades cap at `<= 120 ms`.
5. **Tooltip Warm-Group Handoff**
   - **Rule:** First tooltip hover waits `400–500 ms` (preventing accidental flicker while moving the mouse across UI). Once a tooltip is open, hovering an adjacent sibling item switches immediately (`0 ms` delay) within a `300 ms` grace window.

---

### Law B — Geometry, Proximity & Data-Ink Ratio (Rams + Tufte + Apple HIG + Refactoring UI)

1. **Spacing Before Lines (Rams / Tufte)**
   - **Rule:** Separate sibling regions with **whitespace first** (`16–28 px`). Add a `1 px` hairline (`rgba(255,255,255,0.07)` dark / `rgba(0,0,0,0.07)` light) **only** when whitespace alone causes two regions to bleed together (e.g., resizable split pane edge or fixed titlebar). Never wrap a list inside a bordered card that is already inside a bordered pane.
   - **Why:** Every non-data pixel (borders, nested boxes, redundant headers) lowers the **Data-Ink Ratio** and increases visual scanning fatigue. (This directly explains why removing the vertical divider on Overview and un-boxing Command Center rows immediately makes Nova feel calmer.)
2. **Gestalt Proximity Inequality (4px / 8px Grid)**
   - **Rule:** Every spacing value sits on the `4 px` grid (`2, 4, 6, 8, 10, 12, 16, 20, 24, 28, 36 px`), and **`inner_gap < outer_gap` strictly** (e.g., `4–6 px` between a label and its value, `12–16 px` between sibling items, `24–32 px` between distinct sections).
   - **Why:** The eye groups by proximity before reading text. When inner and outer gaps are nearly equal, sections blur into "bunched soup."
3. **Concentric Corner Nesting (Apple HIG)**
   - **Rule:** `R_inner = max(4px, R_outer - padding)`.
   - **Why:** Equal inner and outer radii create visibly thicker diagonal corners ("pinched" geometry). Concentric radii keep the visual gap optically constant around 90 degrees.
4. **Optical Alignment Over Mathematical Centering (Apple HIG + Freiberg)**
   - **Rule:** Align icons to text cap-height/baseline, optically nudge asymmetric glyphs (triangles, play icons, circular badges), and **left-align scannable lists** (zero centered rows in sidebars or tables).
   - **Why:** Human eyes scan left-anchored vertical rails rapidly; centered lists destroy the scan rail and make varying title lengths feel chaotic.

---

### Law C — Typography & Numerals (Bringhurst + Apple HIG + Refactoring UI)

1. **Strict Type Budget & Weight Floor**
   - **Rule:** Maximum **4–6 distinct sizes per screen**. Desktop body is `13.5–14 px`; compact UI metadata floors at `11–12 px` (never `< 10 px`). Use **Regular (400), Medium (500), Semibold (600)** only — never Ultralight/Thin (degrades legibility on desktop displays) and never Heavy/Black (shouts).
2. **Reading Measure (Bringhurst)**
   - **Rule:** Conversation prose and document columns cap at **45–75 characters** (`660–780 px` at `14 px`). Full-width operational views (`Command Center`, `Settings`) cap at `1100 px`.
3. **Leading & Tracking Inversion (Bringhurst + Refactoring UI)**
   - **Rule:**
     - Display / Titles (`22–24 px`): tight leading `1.15–1.25`, negative tracking `-0.02em` to `-0.025em`.
     - Body (`14 px`): comfortable leading `1.45–1.55`, neutral tracking `0`.
     - Micro-labels (`11–11.5 px`): leading `1.2`, slight positive tracking `+0.01em`.
4. **Tabular Numerals & Monospace Discipline**
   - **Rule:** Every changing or columnar number (timers, costs, tokens, diffs, PRs, percentages) uses `Geist` with `font-variant-numeric: tabular-nums`. `Geist Mono` is strictly for code, diffs, commands, paths, and terminal output — never buttons or UI headers.

---

### Law D — Color, Surfaces & Contrast (Linear + WCAG 2.2)

1. **The 85–90% Monochrome Rule & Perceptual Surface Ladder**
   - **Rule:** 85–90% of pixels are calibrated neutral surfaces (`#0E0E0E` -> `#141414` -> `#1F1F1F` -> `#262626` dark; `#F7F7F7` -> `#FFFFFF` -> `#F3F3F3` -> `#EAEAEA` light). Never pure `#000000` canvas (causes white-text halation on OLED/high-DPI screens).
2. **Single Chromatic Attention Signal**
   - **Rule:** Violet (`--plan`, `#A594FF` dark / `#6E56CF` light) means **a person must answer** (`Needs you` and `Plan ready`, one warning-circle mark) and nothing else; Sky is retired as a status colour (Round 16). Primary CTAs are inverted monochrome (`--t1` fill, `--bg` text). Semantic colors (green/red/violet/amber) carry deterministic meaning only, never decoration.
3. **Composite WCAG AA Contrast Floor (Measured, Never Guessed)**
   - **Rule:** Every rendered text element passes **`>= 4.5:1`** (normal text) and **`>= 3.0:1`** (large text / UI controls) against its **actual composited background** (including selected rows and tinted washes). Separate status-dot hexes from darker/lighter status-text hexes when needed so both themes pass cleanly.

---

### Law E — Cognitive Load & Mode Safety (Hick + Fitts + Norman + Raskin)

1. **Hick's Law (Choice Compression)**
   - **Rule:** Cap top-level sidebar shelves to 3 (`Pinned`, `Active`, `Settled`). When subagents exceed 4, collapse into a single scannable summary line (`7 agents, 5 running, 2 done`) with 1-click expand. Collapse secondary strips (`Running`) to one summary line by default.
2. **Fitts's Law & Locus of Attention**
   - **Rule:** Place the highest-frequency actions at the exact locus of attention: composer controls (unified Model + Effort trigger, Attach, Send) directly under the input; row actions (`Pin`, `Rename`, `Settle`, `Archive`) appearing in-place on row hover; `Needs you` right-aligned on the status rail. Remove low-utility chrome (e.g., standalone Keyboard icon in the titlebar, permission clutter in the composer).
3. **Mode-Error Prevention (Raskin)**
   - **Rule:** Approval defaults live cleanly in Settings > Approvals and surface inline only when a concrete approval card actually requires action; dangerous no-ask modes (`Bypass` / `Full access`) stay strictly worktree-gated and never silently escalate.

---

## 3. Audit of Nova's Current System Against These Laws

What Nova **already nails**:
- 4 strict timing tiers in `native/kit/src/motion.rs` (all `<= 260 ms`), interruptible `Tween` retargeting, and `App::reduce_motion` parity.
- Round 15's dividerless Overview, right-aligned status rail, 3-shelf thread list, word-only Effort/Permission controls, 7-agent collapse, and 177-check WCAG AA contrast suite.
- Brand Book's 15-page structure, rendered Do/Don't pairs, and zero `U+00B7` discipline.

Three **concrete gaps** this audit uncovered (ready to tighten when we port to GPUI / refine the skill):
1. **`native/kit/src/motion.rs` Line 3 ("Every state change moves")** conflicts with the **Kowalski/Freiberg Frequency Rule** — high-frequency desktop actions (context menus, keyboard row selection, tab switches) should explicitly allow `0 ms` instant response rather than forcing motion on every state change.
2. **`native/kit/src/motion.rs` Line 160 (`POP_OUT = Ease::ms(80, Curve::In)`)** uses `Curve::In` (`ease-in`) — switching exits to `Curve::EaseOut` (or `Soft`) at `80 ms` eliminates the sluggish start on dismissal.
3. **Tooltip warm-group handoff** (`400–500 ms` cold delay -> `0 ms` warm sibling switch within `300 ms`) isn't yet codified as a shared rule in `native/kit` or the Brand Book Interactions page.
4. **Reusable Agent Design Skill (`.claude/skills/nova-design/SKILL.md`):** Turning Section 2 above into a concise, enforceable agent skill ensures every future Opus / Neon / GPUI PR checks these quantified laws automatically before shipping UI.
