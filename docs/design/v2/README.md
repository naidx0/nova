# Nova v2 design rounds

Interactive studies for Nova v2, Track 0. Each `round-N.html` is one self-contained page (fonts, icons and script
inlined): open it in a browser. Study lists the feedback and what changed, App is the clickable app, Kit has the rules.

Round twelve (`round-12.html`) is the current one: `src/build12.py` builds it from `round-11.html` plus `src/app12.css`, and `src/itest12.cjs` checks it against `DESIGN.md` in dark and light (92 checks; `PW=<playwright package>` if `playwright` is not resolvable). Round nine was the last full rebuild from sources: Its sources are in `src/`: `build.py` inlines them into one page (set `PKGS` to a
folder holding the unpacked `geist`, `@phosphor-icons/core` and `@iconify-json` packages), `itest.cjs` drives the
interactions with Playwright (70 checks) and `shoot.cjs` shoots every screen light and dark.

These are explorations, not the app: nothing here is wired to `native/`. Pilot shapes come from
`native/kit/src/marks/shapes.rs`, meters and pacing from `pages/home/limits.rs`, motion tokens from the kit's
`motion.rs`. Round eight uses Phosphor Regular (MIT) for every icon (`icons8.cjs` maps them); earlier rounds used Lucide (ISC) plus our own glyphs, and the comparison sheet uses Phosphor (MIT) and Hugeicons' free
set (MIT). Spinners follow oxyn's loaders.
