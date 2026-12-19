# Nova v2 UI System & `extract-taste` Design Brief (Track 0)

> Historical. The Good Company brand and the site files this plan names were removed; the brand is `docs/brand/v2/BRAND.md`.

> **Branch:** `vision/nova-rearchitecture`
> **Companion to:** [`NOVA-V2-MASTER-PLAN.md`](./NOVA-V2-MASTER-PLAN.md)
> **Goal:** Before writing GPUI code for Nova v2, produce a **brand-book-caliber, 3-format interactive HTML design exploration** grounded in Nova's real website, new floating-seats sky-washed logo, existing token architecture, and `ibelick/skills` (`extract-taste`) discipline — so we lock down one unmistakable, ultra-clean UI system for the solo founder first and team second.

---

## 1. Ground Truth Assets to Read First

Do not invent Nova's identity from scratch. Read and incorporate the real brand foundation already shipped in this repo:

1. **Nova Website & Brand CSS:**
   - `site/index.html`, `site/src/brand/brand.css`, `site/src/meadow/meadow.css`, `site/src/landing/Compare.tsx`
   - Real fonts: `Funnel Display` (display / hero / stat), `Inter` / `Inter Tight` (UI / prose), `Geist Mono` (receipts, diffs, branches, telemetry, money)
   - Sky plates: `site/public/brand/sky-day.jpg`, `site/public/brand/sky-night.jpg` (for covers/empty states/sign-in, never inside busy work surfaces)
2. **New Floating-Seats Logo & Wordmarks (PR #349):**
   - `docs/brand/concepts/good-company/logo/nova-icon-day.svg` & `nova-icon-night.svg` (four rounded seats with open four-point star, sky-washed, floating full-bleed with no outer white tile)
   - `docs/brand/concepts/good-company/logo/nova-wordmark-on-night.svg`, `nova-wordmark-on-paper.svg`, `nova-eyes.svg`
3. **Current Token & Guard Contract (Strictly Enforced by CI):**
   - `docs/brand/concepts/good-company/BRAND.md` (Good Company cut 5)
   - `docs/brand/concepts/good-company/tokens.json`
   - `docs/design/TOKENS.md`
   - `native/kit/src/{theme.rs, typeface.rs, units.rs, motion.rs}`
   - `crates/seq-guards/tests/{token_map.rs, raw_colours.rs, raw_corners.rs, spacing_grid.rs, type_sizes.rs, no_middle_dot.rs}`
   - **Hard rule:** Zero `U+00B7` middle dots anywhere in code, docs, HTML, or copy. Separators render as clean spatial gaps.

---

## 2. Methodology: `extract-taste` (`ibelick/skills`)

Install or inspect [`ibelick/skills` (`extract-taste`)](https://github.com/ibelick/skills/tree/main/skills/extract-taste):

```sh
npx skills add ibelick/skills --skill extract-taste
```

Apply its specimen-canvas discipline:
- Extract concrete, measured visual grammar (surface ladder, ink contrast levels, type scale + tracking + weights, hairline opacity, corner geometry, button state matrices, spacing rhythm, motion restraint) from our reference tier:
  - **Grok / Grok Build 2.0:** dark obsidian restraint, effortless typography, crisp chat/composer ergonomics, calm high-signal telemetry
  - **T3 Code / T3 Connect:** Environment -> Project -> Branch/Worktree sidebar structure, live thinking/work-log walkthrough, clean diff/files/terminal/PR right pane, multi-machine routing clarity
  - **Cursor Agents Window:** isolated per-conversation right-hand tabs, parallel agent supervision, zero wasted chrome
  - **SpaceX / Aerospace Telemetry:** precision mono readouts, crisp hardware/machine status hierarchy, zero decorative fluff
  - **Nova's own Website & Good Company Identity:** four-seats sky-washed mark, `Funnel Display` + `Inter` + `Geist Mono`, sky (`#7cc4ff`) strictly reserved for "needs you", Pilot color ownership, warm rounded surfaces (not harsh 0px brutalism)

---

## 3. Deliverable: 3 Genuinely Distinct Brand-Book Formats (3 Pages)

**Critical anti-pattern to avoid:** Do NOT make 3 slight tint tweaks of the same layout with different fonts. Each of the 3 formats must have a **genuinely distinct spatial layout, typographic voice, component geometry, and chrome philosophy**, presented like a real interactive brand book (dark mode primary, with clean light mode verification):

### What Every One of the 3 Formats Must Showcase (Real Editable HTML/CSS Specimens)
1. **Page / Section A — Foundations & Brand Book:**
   - Nova logo lockup (real `nova-icon-night.svg` / `nova-wordmark-on-night.svg` geometry), surface ladder swatches at readable scale, and the 5 non-negotiable rules of that format.
   - **Typography Formats:** Full type specimen (`Funnel Display` display/numbers, `Inter` reading/scanning/naming, `Geist Mono` branches/diffs/spend/receipts) with exact px/line-height/weight/tracking.
   - **Button Formats:** All families and interactive states side by side (`rest`, `hover`, `active/press`, `focus-visible`, `disabled`) — Primary filled, Quiet pill, Outline row action, Segmented view switcher (`Code | Workspace`), Filter pills (`Active | Waiting | Settled`), and Approval card decision row (`Approve` / `Decline`).
   - **Icons & Marks:** Hugeicons 1.25px stroke family, logo gradient for third-party providers (Claude, Codex, Gemini, ACP), Pilot marks with live mood/status, and the sky "needs you" signal.
2. **Page / Section B — Core UI Component Specimens (Isolated, Crisp, Interactive):**
   - **Sidebar Specimen:** Compact `32-36px` rows showing both **Code view** (Project/Repo -> Branch/Worktree, `+142 -28` mono diffstat, machine dot, status) and **Workspace view** (Pilots with live cross-device status, Channels with real People + Pilots, Direct People) plus explicit `Active | Waiting | Settled` filter pills (replacing the invisible hover-only archive icon).
   - **Chat Box / Composer Specimen:** 1-line vs 2-layer growth, `@mention` chip with real Pilot/person face, clean tail model/effort picker (`Opus 5.5 Medium`), zero clutter inside/under the box, worktree/machine indicator.
   - **Live Thinking Walkthrough & Approval Specimen:** Real-time compact thinking + grouped tool steps that fold cleanly to `"Worked for 14s"` when settled; sky-hairline approval card with room owner attribution.
   - **Side-by-Side Panels (Persistent Multi-Tab Stage) Specimen:** Switchable tabs (`Changes`, `Page: Launch Plan`, `Page: UI Checklist`, `Files`, `Terminal`, `PR #351`) + unified `+` tab menu, proving how clicking an artifact chip in a Pilot DM opens that exact `ArtifactId` tab beside the chat without leaving the conversation.
3. **Page / Section C — Full Solo-Founder Application Frame + Observability:**
   - Full 3-pane desktop composition (Sidebar + Conversation + Multi-Tab Stage) AND a dedicated **Command Center (`Cmd+1`)** view (Fleet live runs + Needs You, Machines LAN/QUIC/Relay topology proving `Machines != Pilots`, GitHub PRs & CI checks, Usage & restored `$` Cost).

### Suggested 3 Distinct Formats to Explore
- **Format 1 — Obsidian T3 Workbench (Grok Build + T3 Code + Soft Rounded):** Cool obsidian surfaces (`#0c0c0e` / `#111113` / `#18181b` / `#26262a`), T3-grade Project/Branch sidebar + inline diff/PR right Stage, rounded `10-12px` controls, calm high-density solo-founder cockpit.
- **Format 2 — Aerospace Command Deck (SpaceX Telemetry + Cursor Agents Window):** Deep architectural dark ground, ultra-crisp typographic rules, persistent top/side telemetry rail for Fleet & Machines, floating glass/bordered Stage cards, built for supervising 6-8 parallel agents across 3 computers at a glance.
- **Format 3 — Good Company Editorial v2 (Nova Site + Rounded Studio):** Evolves Nova's own website & Good Company neutral surfaces (`#0e0e0e` / `#121212`) with `Funnel Display` editorial poise, generous pill geometry, tactile Pilot presence, and effortless solo-to-team room fluidity — proving how far Nova's native brand language can stretch without losing developer density.

---

## 4. Contract Reconciliation (Required Once One Format Is Chosen)

When the user picks the winning format, reconcile these 5 conflicts between Good Company cut 5 (`BRAND.md`) and `NOVA-V2-MASTER-PLAN.md` in **one atomic commit** so `cargo nextest run -p seq-guards --locked` stays green:
1. Dark surface palette (pure neutral `#121212/#0e0e0e` vs cool obsidian `#111113/#0c0c0e`).
2. Sidebar row height & grouping (`60px` flat list in `sidebar.rs:4105` vs `34px` `Code`/`Workspace` + `Active | Waiting | Settled` pills).
3. Right pane model (single `Side::Page` replacement in `BRAND.md` Rule 17 vs persistent per-room Multi-Tab Stage).
4. Live thinking visibility (coding-only in `BRAND.md` Rule 9 vs coding + Pilot walkthrough).
5. Observability surface (5-station Mission Control Kanban vs top-level `Cmd+1` Command Center).
