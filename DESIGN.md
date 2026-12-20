---
name: "Nova v2 Design System"
version: "2.11-alpha"
brand: "nova"
spec: "google-labs/design.md"
default_theme: "dark"

colors:
  dark:
    canvas_deep: "#0A0A0A"
    canvas: "#101010"
    surface_1: "#1A1A1A"
    surface_2: "#222222"
    surface_3: "#2C2C2C"
    border_subtle: "rgba(255, 255, 255, 0.08)"
    border_strong: "rgba(255, 255, 255, 0.14)"
    text_primary: "#F5F5F5"
    text_secondary: "#BDBDBD"
    text_muted: "#999999"
    accent_sky: "#7CC4FF"
    accent_sky_wash: "rgba(124, 196, 255, 0.12)"
    on_accent_sky: "#0A0A0A"
    status_add: "#1FB85C"
    status_danger: "#F2452E"
    status_warn: "#FB923C"
    status_plan: "#A594FF"
    provider_claude: "#D97757"
    provider_codex: "#8E8E93"
    provider_xai: "#6F86D9"
  light:
    canvas_deep: "#F7F7F7"
    canvas: "#FFFFFF"
    surface_1: "#F3F3F3"
    surface_2: "#EAEAEA"
    surface_3: "#DFDFDF"
    border_subtle: "rgba(0, 0, 0, 0.07)"
    border_strong: "rgba(0, 0, 0, 0.13)"
    text_primary: "#141414"
    text_secondary: "#474747"
    text_muted: "#5E5E5E"
    accent_sky: "#0B63BD"
    accent_sky_wash: "rgba(11, 99, 189, 0.08)"
    on_accent_sky: "#FFFFFF"
    status_add: "#1FB85C"
    status_danger: "#F2452E"
    status_warn: "#C2410C"
    status_plan: "#6E56CF"
    provider_claude: "#C2603F"
    provider_codex: "#6E6E6E"
    provider_xai: "#27408F"
  projects:
    nova: "#3E63DD"
    nova_site: "#A8693F"
    seq_relay: "#0B9488"

typography:
  sans:
    family: "'Geist', system-ui, -apple-system, sans-serif"
    weights: [400, 500, 600]
    features: "tabular-nums on all metrics, timers, counts, diffs, and costs"
  mono:
    family: "'Geist Mono', ui-monospace, SFMono-Regular, monospace"
    weights: [400, 500]
    usage: "Strictly code, git commands, branch names, file paths, terminal output, and diffs"
  scale:
    display_new_thread: { size: "24px", weight: 600, line_height: "1.2", letter_spacing: "-0.025em" }
    page_title: { size: "22px", weight: 600, line_height: "1.25", letter_spacing: "-0.02em" }
    kpi_figure: { size: "24px", weight: 600, line_height: "1.1", letter_spacing: "-0.02em" }
    wordmark: { size: "15px", weight: 500, line_height: "1.0", letter_spacing: "-0.025em" }
    body: { size: "14px", weight: 400, line_height: "1.5" }
    row_title: { size: "13.5px", weight: 500, line_height: "20px" }
    control: { size: "12.5px", weight: 500, line_height: "1.2" }
    meta: { size: "12px", weight: 400, line_height: "1.35" }
    section_label: { size: "11.5px", weight: 500, line_height: "1.2" }
    micro_label: { size: "11px", weight: 500, line_height: "1.2", letter_spacing: "0.01em" }
    code: { size: "12px", weight: 400, line_height: "1.55" }

layout:
  shell_columns:
    rail: "52px"
    thread_list_default: "304px"
    thread_list_bounds: ["232px", "440px"]
    main_stage: "minmax(0, 1fr)"
    overview_float: "252px"
    tools_panel_default: "456px"
    tools_panel_bounds: ["340px", "760px"]
  reading_measure:
    thread_chat: "780px"
    new_thread: "660px"
    command_center: "1100px"
  spacing_base: "4px"
  spacing_scale: ["2px", "4px", "6px", "8px", "10px", "12px", "14px", "16px", "20px", "24px", "28px", "36px"]

radii:
  window: "14px"
  composer: "14px"
  card: "12px"
  row: "8px"
  control: "8px"
  small: "6px"
  tag: "4px"
  pill: "999px"

elevation:
  dark_floating_shadow: "0 12px 40px rgba(0, 0, 0, 0.50), 0 0 0 1px rgba(255, 255, 255, 0.08)"
  light_floating_shadow: "0 12px 40px rgba(0, 0, 0, 0.12), 0 0 0 1px rgba(0, 0, 0, 0.08)"
  tooltip_shadow: "0 4px 14px rgba(0, 0, 0, 0.14)"

motion:
  hover: { duration: "120ms", curve: "cubic-bezier(0, 0, 0.58, 1)" }
  menu_in: { duration: "160ms", curve: "cubic-bezier(0, 0, 0.58, 1)" }
  menu_out: { duration: "100ms", curve: "cubic-bezier(0, 0, 0.58, 1)" }
  fold: { duration: "220ms", curve: "cubic-bezier(0.22, 1, 0.36, 1)" }
  panel: { duration: "200ms", curve: "cubic-bezier(0.42, 0, 0.58, 1)" }
  sheet: { duration: "240ms", curve: "cubic-bezier(0.32, 0.72, 0, 1)" }
  shimmer: { duration: "2400ms", curve: "linear" }

icons:
  library: "Phosphor Regular (MIT)"
  grid: "256x256"
  stroke_fill: "currentColor"
  sizes: [12, 14, 15, 16, 17, 18, 20]
---

# Nova v2 Design System (`DESIGN.md`)

A native-feeling, solo-founder-first (team-ready second) multi-agent coding workbench and mission control built in Rust + GPUI. Drop this file directly into **Google Stitch**, **Claude Code**, **Cursor**, or **Codex** so every generated screen shares one palette, type hierarchy, geometric identity, layout rhythm, and restraint.

---

## Overview

Nova v2 fuses three deliberate visual influences into one calm, razor-sharp dark engineering instrument:

1. **SpaceX Mission Control Clarity (Aerospace Telemetry):** High-contrast monochrome surfaces, crisp 1px structural hairlines, tabular numbers that never jitter while ticking, clear live machine/slot telemetry, and zero decorative noise. Every pixel earns its place on screen; calm silence is the default until an approval or failure demands your eyes.
2. **Grok Build / xAI Dark Engineering Precision (Cool Obsidian):** Deep true-neutral obsidian grounds (`#0A0A0A` and `#101010`, never muddy blue-gray or purple-washed dark mode), surgical contrast for primary text (`#F5F5F5`), clean execution traces, fast keyboard-first flow, and tight composer ergonomics built for hours of heavy coding.
3. **T3 Code Thread Ergonomics (Focused Sequencing):** Borderless, airy thread rows organized into collapsible `Pinned`, `Active`, and `Settled` shelves (or grouped `By project` / `By status`), where live work shows concise two-line metadata (project dot, machine, diffstats, subagents, PR) and completed work steps back into quiet single-line history.

**Brand Identity (`nova` + Orbital Aperture):**
- Wordmark is lowercase `nova` in `Geist` Medium (`500`, `-0.025em` tracking).
- Brand mark is **Orbital Aperture**: an exact 4-fold rotationally symmetric 8-triangle aperture forming a crisp negative-space diamond at its center. Monochrome (`currentColor`) in both dark and light themes — never gradient-filled, never playful cartoon eyes in the core workspace chrome.
- **Focused environments first:** Minimize what competes for attention at any moment. Keep the thread conversation clean and readable, let thread context float quietly beside it, and keep all 8 tools immediately accessible inline (never hidden behind centered modal pop-ups).

---

## Colors

**The 85-90% Neutral Canvas Rule:** 85% to 90% of every Nova v2 screen is pure neutral monochrome (`#0A0A0A`, `#101010`, `#1A1A1A`, `#222222` in dark mode; `#F7F7F7`, `#FFFFFF`, `#F3F3F3`, `#EAEAEA` in light mode). Color is a scarce, deterministic telemetry signal — never decoration.

### Cool Obsidian Palette (Dark Mode — Default)

| Token | Value | Role |
| --- | --- | --- |
| `canvas_deep` (`--bg2`) | `#0A0A0A` | Outer chrome, top bar, recessed frames, subtle footer strips |
| `canvas` (`--bg`) | `#101010` | Primary app ground (thread list, conversation stream, main stage) |
| `surface_1` (`--s1`) | `#1A1A1A` | Floating Overview cards, KPI tiles, Command Center cards, hover states, input pills |
| `surface_2` (`--s2`) | `#222222` | Active/selected thread row, pressed controls, secondary hover inside cards |
| `surface_3` (`--s3`) | `#2C2C2C` | Inactive slot cells, dense track fills |
| `border_subtle` (`--line`) | `rgba(255, 255, 255, 0.08)` | Primary structural hairlines, pane dividers, card outlines |
| `border_strong` (`--line2`) | `rgba(255, 255, 255, 0.14)` | Composer boundary, hover outlines, active segmented control borders |
| `text_primary` (`--t1`) | `#F5F5F5` | Headings, active thread titles, primary values, primary CTA fill (`#F5F5F5` bg with `#141414` text) |
| `text_secondary` (`--t2`) | `#BDBDBD` | Body prose, secondary labels, inactive tab text, icons |
| `text_muted` (`--t3`) | `#999999` | Timestamps, metadata, placeholders, section labels, settled thread titles |

### Light Mode Parity

| Token | Value | Role |
| --- | --- | --- |
| `canvas_deep` (`--bg2`) | `#F7F7F7` | Outer chrome, top bar, recessed panels |
| `canvas` (`--bg`) | `#FFFFFF` | Primary ground and elevated cards (paired with `border_subtle`) |
| `surface_1` (`--s1`) | `#F3F3F3` | Hover rows, quiet chips, subtle wells |
| `surface_2` (`--s2`) | `#EAEAEA` | Selected thread row, active pill fill |
| `text_primary` (`--t1`) | `#141414` | Primary text and primary button fill (`#141414` bg with `#FFFFFF` text) |
| `text_secondary` (`--t2`) | `#474747` | Body prose and secondary labels |
| `text_muted` (`--t3`) | `#5E5E5E` | Metadata and timestamps (at least 5:1 on every light surface and row state) |

### Single Attention Accent & Semantic Telemetry

**Hard Rule:** **Sky (`#7CC4FF` dark / `#0B63BD` light) means "Needs you" (and live tool focus), and nothing else.** Never use Sky for generic primary buttons, marketing gradients, or decorative highlights. Primary buttons are inverted monochrome (`--t1` background, `--bg` text).

| State / Signal | Dark Hex | Light Hex | Exclusive Job |
| --- | --- | --- | --- |
| **Needs you / Live tool** (`--sky`) | `#7CC4FF` | `#0B63BD` | Approval gates, unread action badge, live tool pulse dot, focus ring |
| **Failed / Deletion / Bypass** (`--del`) | `#F2452E` | `#F2452E` | Failed runs, clippy/test errors, removed diff lines (`-88`), Bypass permission dot |
| **Done / Added / Online** (`--add`) | `#1FB85C` | `#1FB85C` | Added diff lines (`+412`), live dev server dot (`localhost:4310`), Accept edits dot, Done badge |
| **Plan ready / Thinking** (`--plan`) | `#A594FF` | `#6E56CF` | Plan-ready threads, Plan permission dot, thinking/plan spans in Traces |
| **Ahead of pace / Running command** (`--warn`) | `#FB923C` | `#C2410C` | Plan limit meters ahead of pace (`Runs out in 53m`), command execution spans in Traces |

### Provider & Project Dot Accents

- **Providers (usage charts only):** Claude `#D97757` (warm terracotta), Codex `#8E8E93` (neutral titanium), xAI `#6F86D9` (telemetry indigo).
- **Project Dots (`6px` circles on thread metadata):** `nova` `#3E63DD`, `nova-site` `#A8693F`, `seq-relay` `#0B9488`.

### Contrast Requirements

- All primary and secondary text must pass **WCAG AA (>= 4.5:1)** on its surface (`#F5F5F5` on `#101010` = 17.6:1; `#BDBDBD` on `#101010` = 10.1:1; `#999999` on `#101010` = 6.7:1). `scripts/brand-v2.test.mjs` holds `--t2`, `--t3` and `--quiet` at 5:1 or better on every surface and row state.
- Never drop readable labels below `#999999` on dark or `#5E5E5E` on light.

---

## Typography

Two fonts only. Zero display novelty fonts, zero Inter fallback clutter.

1. **`Geist` (Sans — Everything People Read):**
   - Weights used: **Regular (`400`)**, **Medium (`500`)**, **Semibold (`600`)**. Never use Bold (`700`) or Black (`800`).
   - All numeric readouts (timers `4m 13s`, costs `$18.42`, token counts `64.2k`, percentages `78%`, diff counts `+412 -88`, PR numbers `#352`, span durations `2m 24s`) stay in `Geist` with **`font-variant-numeric: tabular-nums`** so columns lock vertically and ticking counters never jitter.
2. **`Geist Mono` (Mono — Code & Machine Artifacts Only):**
   - Used strictly for inline commands (`git push origin v2/stage-tabs`), code blocks, diff hunks, terminal output, and file paths inside inspector drawers. Never use monospace for UI buttons, section headers, or narrative copy.

### Type Scale

| Level | Font | Size | Weight | Line Height | Tracking | Usage |
| --- | --- | --- | --- | --- | --- | --- |
| New Thread Headline | Geist | `24px` | `600` | `1.2` | `-0.025em` | "What should we build?" |
| KPI Figure | Geist | `24px` | `600` | `1.1` | `-0.02em` | Command Center KPI tiles (`4`, `5`, `$18.42`) |
| Page Title | Geist | `22px` | `600` | `1.25` | `-0.02em` | Command Center, Artifacts, Settings, Activity |
| Wordmark | Geist | `15px` | `500` | `1.0` | `-0.025em` | Top-left `nova` lockup next to Orbital Aperture |
| Body & Chat | Geist | `14px` | `400` | `1.5` | `0` | Conversation prose, composer input |
| Thread & Row Title | Geist | `13.5px` | `500` | `20px` | `-0.005em` | Active thread rows, Needs You items, titlebar crumb |
| Controls & Tabs | Geist | `12.5px` | `500` | `1.2` | `0` | Buttons, Tools grid, Overview rows, Model/Perm controls |
| Metadata & Captions | Geist | `12px` | `400` | `1.35` | `0` | Second-line thread metadata, timestamps, trace stats |
| Section Headers | Geist | `11.5px` | `500` | `1.2` | `0` | `Pinned`, `Active`, `Settled`, `Needs you`, `Computers` |
| Micro Labels | Geist | `11px` | `500` | `1.2` | `0.01em` | Card headers (`Tools`, `Environment`, `Context`), time ticks |
| Code & Terminal | Geist Mono | `12px` / `11.5px` | `400` | `1.55` | `0` | Diff hunks, terminal lines, approval commands |

---

## Layout

Nova v2 is a full-viewport desktop workbench (`height: 100vh; min-height: 0; overflow: hidden`) built on a **4-column CSS grid** with user-resizable split edges:

```
+------+-------------------+------------------------------+------------------+
| Rail | Thread / Workspace| Main Stage (Titlebar + Chat  | Docked Tools     |
| 52px | List (304px)      | + Native Floating Overview   | Panel (456px)    |
|      | [232px..440px]    |   252px when panel closed)   | [340px..760px]   |
+------+-------------------+------------------------------+------------------+
```

### Column & Measure Specifications

- **Far-left Space Rail (`52px` fixed):** Workspace switcher tile (`A` / `Y`) at top, primary spaces (`Threads`, `Workspace`), subtle divider, operational views (`Command Center` with Sky count pill, `Artifacts`), flexible spacer, utility actions (`Search Ctrl K`, `Settings`), user avatar at bottom.
- **Sidebar List (`304px` default, resizable `232px` to `440px`):** Locked to `var(--lw)` across Threads, Workspace, and New Thread so the sidebar never jumps width. Drag-resize handle (`9px` hit target, `3px` Sky indicator on hover/drag; double-click resets).
- **Main Stage (`minmax(0, 1fr)`):**
  - Top Titlebar (`44px` height, `1px solid var(--line)` bottom): Sidebar toggle, quiet breadcrumb (`nova / Stage tabs keyed by ArtifactId`), collaborator avatars (team mode), `More`, and a single quiet `Tools` button (with live Sky dot when active).
  - Conversation Stream: Centered at **`780px` max-width** (`padding: 22px 28px 40px`) for effortless code & prose scanning.
  - Native Floating Overview (`252px` wide, `gap: 10px`, `padding: 14px 16px 20px 0`): Floats beside the conversation stream when the viewport allows (`container width > 740px`). Auto-hides cleanly when narrow or when the user focuses full-width tools.
  - Composer Dock: Anchored cleanly to the bottom of the conversation column (`max-width: 780px`, `padding: 0 28px 18px`) with a `22px` soft fade above it so scrolled messages never hard-clip.
- **Docked Tools Panel (`456px` default, resizable `340px` to `760px`, closed by default):** Opens smoothly beside the thread whenever the user clicks any of the 8 tools in the Overview `Tools` card or clicks `Tools` in the titlebar. Includes a full-width expand toggle (`data-full="on"`).
- **Full-Width Views (`Command Center`, `Artifacts`, `Settings`):** Collapse the thread list and tools panel (`52px 0 minmax(0, 1fr) 0`) and center content at **`1100px` max-width** (`padding: 28px 36px 48px`).
- **Spacing Rhythm:** Base `4px` unit (`4, 6, 8, 10, 12, 16, 20, 24, 28, 36px`). Thread sections separated by `16px`; cards inside Overview separated by `10px`; Command Center grid columns separated by `24px`.

---

## Elevation & Depth

Nova v2 uses **Cool Obsidian tonal stepping + 1px hairlines** instead of drop-shadow stacks or glassmorphism blur.

### Surface Ladder (Dark Mode)

1. **Level 0 — Recessed Chrome (`#0A0A0A`):** Outer frame, header bar, inline code wells inside cards, meter tracks.
2. **Level 1 — Primary Ground (`#101010`):** Thread list, main chat canvas, Command Center page background.
3. **Level 2 — Quiet Surface (`#1A1A1A` + `inset 0 0 0 1px rgba(255,255,255,0.08)`):** Floating Overview cards, Command Center KPI tiles and section cards, hover state on borderless thread rows, New Thread setup pills and starter cards.
4. **Level 3 — Active / Selected Surface (`#222222`):** Selected thread row, active tab pill, hover state inside Level 2 cards.
5. **Level 4 — Floating Overlays (`#101010` + `0 12px 40px rgba(0,0,0,0.50), 0 0 0 1px rgba(255,255,255,0.08)`):** Strictly reserved for anchored popovers (`View` menu, `Model Picker`, `Permission Picker`, context menus, `Ctrl K` search palette). Never apply heavy shadows to inline cards or thread rows.

### Border Restraint

- **Thread rows are 100% borderless.** Zero `1px` box outlines, zero curved left brackets around individual thread items. Selection and hover communicate via subtle background fills (`--s1` / `--s2`).
- **Structural cards** (Overview cards, Command Center cards, Starter cards) use crisp `inset 0 0 0 1px var(--line)` hairlines with zero drop shadow in dark mode.
- **Composer** uses `inset 0 0 0 1px var(--line2)` at rest and adds a subtle `0 0 0 3px rgba(255,255,255,0.08)` ring on `:focus-within`.

---

## Shapes

### 1. Concentric Corner Nesting Rule

Every nested corner obeys one strict formula:

```
inner_radius = max(4px, outer_radius - padding)
```

| Element | Radius | Derivation |
| --- | --- | --- |
| App window frame | `14px` (`--r-win`) | Outer viewport shell |
| Composer container | `14px` (`--r-cz`) | Primary input focus well |
| Cards, popovers, Overview panels | `12px` (`--r-card`) | `padding: 6px` -> inner rows are `6px` |
| Thread rows, Command Center rows, buttons | `8px` (`--r-row`, `--r-ctl`) | Quiet interactive targets |
| Inner card rows, compact buttons, diff hunks, keycaps | `6px` (`--r-sm`) | Nested inside `12px` cards (`12 - 6 = 6px`) |
| Project tiles, inline code badges, slot bars | `4px` (`--r-xs`) | Minimum geometric corner |
| Chips, status dots, send button, user avatars | `999px` (`--pill`) | Strictly for pills, dots, and human circles |

### 2. Brand Mark Geometry: Orbital Aperture

The **Orbital Aperture** mark is a 4-fold rotationally symmetric aperture constructed from 8 sharp triangular facets (4 large sweeping outer blades + 4 smaller inner notch accents) enclosing a clean 45-degree negative-space diamond at center `(50, 50)`:

- Inner diamond vertices at radius `31.14` (`d = 0.6769 * R`, `R = 46`): `(50, 18.86)`, `(81.14, 50)`, `(50, 81.14)`, `(18.86, 50)`.
- Outer blade tips rotated symmetrically at `a = 0.3397 * R` from each cardinal axis.
- Canonical inline SVG (crisp from `16px` favicon to `512px` hero):

```xml
<svg viewBox="0 0 100 100" fill="currentColor" aria-hidden="true">
  <polygon points="18.86,50.00 50.00,18.86 34.37,4.00"/>
  <polygon points="50.00,18.86 65.63,4.00 73.12,21.14"/>
  <polygon points="50.00,18.86 81.14,50.00 96.00,34.37"/>
  <polygon points="81.14,50.00 96.00,65.63 78.86,73.12"/>
  <polygon points="81.14,50.00 50.00,81.14 65.63,96.00"/>
  <polygon points="50.00,81.14 34.37,96.00 26.88,78.86"/>
  <polygon points="50.00,81.14 18.86,50.00 4.00,65.45"/>
  <polygon points="18.86,50.00 4.00,34.37 21.14,26.88"/>
</svg>
```

**Mark Usage Sizes:** `22px` in top bar lockup, `46px` on New Thread cockpit, `52px`+ in Kit / Brand sheets. Minimum clear space = `0.35x` mark width on all sides.

### 3. Iconography: Phosphor Regular

- **Single library:** `@phosphor-icons/core` **Regular** weight only (MIT license), `viewBox="0 0 256 256"`, `fill="currentColor"`. Never mix Filled, Duotone, Lucide, or Heroicons.
- **Canonical size ladder:** `12px` (chevrons, small ticks), `14px` (Overview rows, Tools grid, row actions, metadata), `15px` (panel headers, compact buttons), `16px` (menu rows, plan header), `17px`-`18px` (titlebar controls), `20px` (Space Rail navigation).
- **Key semantic icon bindings:**
  - Spaces: `code` (Threads), `chats-circle` (Workspace), `squares-four` (Command Center), `browsers` (Artifacts), `magnifying-glass` (Search), `gear-six` (Settings).
  - Tools (the 8 canonical tools): `app-window` (Preview), `git-diff` (Changes), `folder-simple` (Files), `terminal-window` (Terminal), `globe` (Browser), `list-checks` (Plan), `chat-circle` (Side chat), `chart-bar-horizontal` (Traces).
  - Infrastructure: `laptop` (Mac/laptop), `desktop` (Mac mini / desktop), `hard-drives` (Linux server), `git-branch` (worktree/branch), `git-pull-request` (PR), `sliders-horizontal` (View customization), `note-pencil` (New thread).
- **Zero emoji-style icons in permission pickers:** Do not put waving hands, magic wands, folded maps, or lightning bolts in the composer's permission control. Use crisp `7px` semantic dots instead.

### 4. Geometric Activity Marks (oxyn Spinners)

Instead of generic circular loading rings or cartoon mascots inside coding threads, each class of agent work uses a dedicated `24x24` geometric dot/arc mark (`currentColor`, switching to a `5x5` dot pitch below `18px` so dots stay crisp):

- **Working / Waiting on subagents (`ring`):** Lit dot ring (`1.5 <= d <= 3.3`), gentle row-by-row dip.
- **Running command (`arc`):** Three concentric broken arcs counter-rotating.
- **Reading files (`bars`):** Radial tick ring with clockwise opacity swell.
- **Searching (`dots`):** Concentric dot rings with outward ping.
- **Thinking (`wave`):** Tapered vertical pill bars on summed sine waves.
- **Editing (`square`):** Dot grid sweeping outward by Chebyshev distance.
- **Planning (`plan`):** Dot grid sweeping inward.
- **Needs you / Queued (`needs` / `rest`):** **Completely still.** Nothing that waits on a human ever animates (`needs` sits still in Sky; `queued` sits still in muted gray).
- **Terminal stdout (`braille`):** Monospace ASCII braille spinner (`⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏`) at `90ms` cadence.

---

## Motion & Micro-interaction

Motion is brief, purposeful, interruptible, and mirrors `native/kit/src/motion.rs` (checked against Apple HIG):

| Interaction | Duration | Curve | Notes |
| --- | --- | --- | --- |
| Hover & button press | `120ms` | `cubic-bezier(0, 0, 0.58, 1)` (`EaseOut`) | Background fills, text color transitions |
| Menu / popover enter | `160ms` | `cubic-bezier(0, 0, 0.58, 1)` | Exits faster at `100ms` |
| Section fold / accordion | `220ms` | `cubic-bezier(0.22, 1, 0.36, 1)` (`Soft`) | Collapsible `Pinned`/`Active`/`Settled`, diff hunks, thoughts |
| Panel & sidebar toggle | `200ms` | `cubic-bezier(0.42, 0, 0.58, 1)` (`Glide`) | Docked Tools panel open/close |
| Drawer / sheet | `240ms` | `cubic-bezier(0.32, 0.72, 0, 1)` (`Drawer`) | Full-height side views |
| Live step shimmer | `2400ms` | `linear` | **Strictly on the single line currently executing**, never on whole cards |
| Target flash | `900ms` | `EaseOut` | Brief highlight when jumping from a step or Trace span to a file/diff |
| Tooltips | `380ms` delay | `120ms EaseOut` | Inverted surface (`--t1` bg, `--bg` text), 1 short sentence |

**Reduced Motion Contract:** Under `prefers-reduced-motion: reduce` (or `Settings > Appearance > Motion: Reduced`), all spinners, pulses, and shimmers halt immediately, layout transitions snap to `0ms`, and only soft opacity fades under `120ms` remain.

---

## Voice & Content Strategy

### Copy Rules

- **Direct, terse engineering prose.** No exclamation marks, no cheerful filler ("Awesome! Let's dive in!"), no marketing hype inside the workbench.
- **Sentence case everywhere** (`Needs you`, `Plan ready`, `Ready to review`, `What should we build?`, `Ask for a change`). Never use ALL CAPS section headings.
- **Strictly NO middle dot character (`U+00B7`) anywhere** in UI copy, metadata rows, docs, or code. Separate inline items using deliberate flex gaps (`8px` or `10px`) or slashes (`/`) for repo/thread breadcrumbs.
- **Provider-native terminology:** Permission modes speak each CLI's real vocabulary — Claude Code (`Ask`, `Accept edits`, `Plan`, `Auto`, `Bypass`), Codex (`Read only`, `Ask`, `Auto`, `Full access`), Nova harness (`Ask`, `Accept edits`, `Full access`).
- **One concept, one word:** Always say `Threads` (not Chats/Sessions), `Tools` (not Inspectors/Widgets), `Computers` (not Nodes/Runners), `Settle` (not Archive/Close), `Needs you` (not Pending Action).

### Keyboard Shortcuts & Keycaps

Keycaps render in `11px` `Geist`, `height: 18px`, `padding: 0 5px`, `border-radius: 4px`, `background: var(--s1)`, `box-shadow: inset 0 0 0 1px var(--line2)`, `color: var(--t3)`.

| Shortcut | Action |
| --- | --- |
| `Ctrl K` / `Cmd K` | Global Command Palette (search Threads, Channels, Artifacts, Go to) |
| `Ctrl N` / `Cmd N` | New Thread cockpit |
| `Ctrl 1` / `Cmd 1` | Command Center |
| `Ctrl Shift M` | Open Model Picker (Up/Down pick model, Left/Right adjust Effort, Enter applies) |
| `Shift Tab` | Cycle safe permission modes in composer (`Bypass` / `Full access` is menu-only, worktree-only) |
| `1` to `5` | Direct-select permission mode while Permission Picker is open |
| `Enter` / `Shift Enter` | Send (or Queue while running) / Insert newline |
| `Esc` | Close active popover/palette; when composer is empty during an active run, interrupt agent |
| `Shift F10` / Right-click | Context menu on any thread row, plan step, message, file, diff, tool tab, or artifact |

---

## Components

### 1. Thread List & T3 View Customization

- **Sections:** Collapsible headers (`height: 28px`, label + `1px` hairline rule + tabular count + chevron). Default order: `Pinned`, `Active` (sorted by priority: `Needs you` -> `Failed` -> `Working` -> `Plan ready` -> `Queued` -> `Paused`), and collapsed `Settled` shelf (first 10 rows + `Show N more`).
- **Live Thread Row (`.ar.card`):** Borderless (`padding: 9px 10px`, `gap: 4px`, `border-radius: 8px`).
  - Line 1: Title (`13.5px` Medium, truncates cleanly) + right-aligned status (`Needs you` in Sky, `Failed` in Red, live spinner + ticking duration `4m 13s`, `Plan ready` in Violet, `Queued 2nd` in Muted). On hover, status cross-fades cleanly (`150ms`) into `Pin`, `Settle`, and `More` icon buttons.
  - Line 2 (toggleable): `6px` project color dot + project name (`flex: none`), computer name (`Mac mini`), diffstat (`+412 -88`), active subagent count (`3 agents`), and right-aligned PR (`#352`). On `Needs you` or `Failed`, line 2 replaces metadata with the exact approval summary or error line.
- **Settled Thread Row (`.ar.slim`):** Single quiet `34px` row (`color: var(--t3)`, brightens on hover/select) with relative age (`1h`, `Yesterday`) or green `Done` badge if unread.
- **View Customization Menu (`sliders` button):** Live toggles for `Group by` (`Inbox`, `By project`, `By status`), `Sort` (`Priority`, `Most recent`, `Longest running`), and `Row details` (`Second line`, `Diffstats`, `Computer & PR`, `Expand settled`, `Compact rows`).

### 2. Native Floating Overview + Inline 8-Tool Launcher

Floats at `252px` width beside the conversation in quiet `.oc` cards (`background: var(--s1)` in dark, `var(--bg)` in light, `border-radius: 12px`, `padding: 6px`, `inset 0 0 0 1px var(--line)`):

1. **Tools Card (Top — Zero Modal Pop-ups):** 2-column x 4-row compact grid (`height: 30px` per button) displaying all 8 tools immediately on screen: `Preview`, `Changes`, `Files`, `Terminal`, `Browser`, `Plan`, `Side chat`, `Traces`. Whichever tool the agent is actively using carries a subtle Sky wash + `5px` Sky live dot. Clicking any tool opens the docked right panel directly to that tab.
2. **Environment Card:** Computer + transport (`Mac mini` / `LAN direct`, clickable to migrate worktree), branch + diffstat (`v2/stage-tabs` `+412 -88`, jumps to `Changes`), PR + check tally (`#352` `9/15`).
3. **Running Card:** Live dev servers/watchers first (`localhost:4310 seqd dev` with pulsing `7px` emerald dot, opens Terminal/Browser), followed by up to 3 active subagents (clicking expands in-place in chat) + `N more`.
4. **Context Card:** `3px` progress bar with `80%` compaction tick, tabular `%`, and quiet `Compact` link on card hover.
5. **Provider Usage Card:** Compact window rows (`Session`, `Weekly`) with `3px` bar, even-pace vertical tick, `%`, and warning caption (`Runs out in 53m`) only when ahead of pace.
6. **Output Card:** Artifacts generated by the thread (`UI Checklist v5`), clicking opens in docked `Preview`.

### 3. Composer, Permission Picker & Model Picker

- **Composer:** Tight single-row auto-growing textarea (`min-height: 24px`, max `208px`, `border-radius: 14px`, `padding: 10px 12px`). When a Plan is active, a sleek single-line running plan bar docks directly onto the top edge of the composer (`Key the tab map by ArtifactId in seq-shell` `2 of 7 ^`), expanding upward on click.
- **Bottom control row:** Left `+` attach button, flexible spacer, quiet `Permission` trigger (`7px` semantic dot + label: hollow gray ring `Ask`, emerald `Accept edits`, violet `Plan`, sky `Auto`, red `Bypass`), `Model` trigger (model name + 5-bar stepped effort meter), and `32px` circular monochrome Send/Stop button (`#F5F5F5` bg / `#141414` icon in dark).
- **Model Picker (`.menu.mm`, `520px` wide):** Top search bar (`Search models` + `Ctrl Shift M`), provider groups (`Claude` + `Your plan, through the Claude CLI` — **strictly zero usage meters inside the picker**), crisp 4-column rows (`112px` model name | flexible description | right-aligned context `1M`/`400K`/`256K` | `15px` checkmark), interactive segmented Effort track (`Low`..`Max effort`), and footer (`Make it the default` + keyboard hint).

### 4. Docked Tools Panel & Traces Execution Waterfall

- **Panel Header (`44px`):** Open tool tabs with close `x`, inline `+` anchored dropdown menu to open additional tools (never a centered overlay modal), full-width expand toggle, and panel close `x`.
- **Traces Inspector (`tTraces`):**
  - Summary strip: `4m 12s elapsed`, `10 spans`, `64.2k tokens`, `$0.78`, `Opus 5.5`.
  - Filter pills: `All`, `Tools`, `Subagents`, `Waits`.
  - 4-tick proportional time ruler (`0:00` .. `End`) with subtle vertical grid lines.
  - Indented hierarchical waterfall rows (`162px` label | fluid timeline lane | `48px` tabular duration) color-coded by span type (`read` gray, `plan`/`think` violet, `edit`/`done` green, `run` amber, `needs` sky, `wait` muted).
  - Anchored bottom detail drawer for the selected span: title, model tag, `+start` offset, duration, token breakdown, monospace command/file summary, and direct `Jump to changes/terminal/files/plan` button.

### 5. New Thread Cockpit

- Centered vertically inside the Main Stage (`max-width: 660px`, sidebar kept locked at `304px`).
- `46px` monochrome **Orbital Aperture** mark + `What should we build?` (`24px` Semibold) + muted 1-line prompt hint.
- Inline interactive setup pills (`30px` pills): **Project** (`nova v`), **Computer** (`This Mac v`), and **Isolation toggle** (`New worktree` / `Current branch`).
- Same tight composer as active threads.
- 3-column scannable starter cards (`border-radius: 12px`, `surface_1`, bold title + muted repo/context subtitle) that populate the composer on click.

### 6. Command Center (Inbox, Threads, Usage, Activity)

- **Header:** `Command Center` (`22px` Semibold) left, segmented tab strip (`Inbox` with Sky badge, `Threads`, `Usage`, `Activity`) right.
- **KPI Strip (Inbox):** 4 structured `surface_1` cards (`Need you` in Sky, `Working`, `Queued`, `Spent today`), each clickable to filter.
- **Inbox 2-column layout (`1.25fr / 1fr`, `24px` gap):**
  - Left: **Needs you** card (semantic dot, thread title, monospace command or budget reason, crisp `Decline` / `Approve` or `Retry` actions) + **Ready to review** card (status mark, title, `Plan ready` or `PR #349`).
  - Right: **Computers** card (icon, name, transport pill `This computer` / `LAN direct` / `Direct QUIC` / `Relay`, slot cells, `1/3` ratio) + **Plan limits** card with stacked 2-row aligned meters (Line 1: Provider + Window label + right-aligned `%`; Line 2: full-width `4px` bar with pace tick; Line 3: aligned warning + reset countdown directly underneath).
- **Usage Tab:** Distinct analytics cards — `Plan windows & pacing` (full pacing copy + reset timers), `Last 7 days` stacked bar chart with provider legend (`Claude`, `Codex`, `xAI`), `Today by provider`, and `By model` horizontal bars.

### 7. Workspace (Channels, People-Only Messages, Activity)

- **Sidebar:** `Activity` chronological feed at top, `Channels` (`#launch`, `#design-review`, `#ops`), and **`Messages` strictly limited to real People** (`Maya Chen`, `Jonas Weber`, `Priya Rao`) — zero Pilots in DMs.
- **Routing Pilots:** Pilots are invoked in Channels or Activity via `@Name` or the quiet `Route to` pill bar sitting cleanly above the chat composer.

---

## Do's and Don'ts

### Do

- **Do** default to Cool Obsidian dark mode (`#101010` ground, `#0A0A0A` outer chrome, `#1A1A1A` cards) and verify light-mode parity (`#FFFFFF` / `#F7F7F7` / `#F3F3F3`) on every screen.
- **Do** keep thread rows 100% borderless with generous spacing (`9px 10px` padding, `2px` vertical margin) and clean hover/selected surface fills.
- **Do** keep the floating right **Overview** native beside active threads with all 8 tools directly visible inline in the `Tools` card.
- **Do** reserve Sky (`#7CC4FF` / `#0B63BD`) exclusively for `Needs you` approvals, active focus rings, and live-tool indicators.
- **Do** use `Geist` with `tabular-nums` for all numbers, timers, and costs, and restrict `Geist Mono` to code, diffs, commands, and terminal lines.
- **Do** follow the concentric radius rule (`inner = max(4px, outer - padding)`) everywhere.
- **Do** keep primary CTAs inverted monochrome (`#F5F5F5` fill + `#141414` text in dark; `#141414` fill + `#FFFFFF` text in light).

### Don't

- **Don't** spawn box borders (`1px solid`), tinted cards, or curved left brackets around every thread row in the sidebar.
- **Don't** hide the 8 tools behind a centered fullscreen modal pop-up or blurred backdrop overlay.
- **Don't** bloat the empty composer textarea (keep it sleek at `rows="1"` and let it grow as the user types).
- **Don't** put usage progress meters inside the Model Picker provider headers.
- **Don't** use emojis or emoji-like icons (waving hands, magic wands, lightning bolts, maps) in `Ask` / permission pickers — use `7px` semantic dots.
- **Don't** use the middle dot character (`U+00B7`) anywhere in copy, metadata, or separators — use spacing gaps instead.
- **Don't** put Pilots inside Workspace `Messages` (Messages are for people; Pilots belong to Threads, Channels `@mentions`, and `Route to`).
- **Don't** use purple/blue AI gradients, neon glow borders, Inter font, drop-shadow soup on inline cards, or cartoon mascot faces inside active coding threads.
