# Sequence Pilot in this repo

Canonical package README: [README.md](README.md). Geometry and regen: `src/pilot.py`, `src/build.py`, `src/contact.py`. Do not edit approved art or state semantics.

## Mapping

| Product state | Source art | Use |
|---|---|---|
| DEFAULT | A regular / listen | App icon, favicon, navbar, idle, listening |
| THINKING | B-think | Live `WorkingRow` and `ChatStatus` when the turn is thinking (`Item.k === "live"` / `chatStatusState`) |
| SEARCHING | C-listen | `ChatStatus` when the last running step is search\|read\|web (core `work_state`). Not Ctrl+K. Not a failure state. |

The four-square mascot remains the work/wait/error **agent activity** mark (exact paths: `docs/brand/pilot/INVENTORY.md`). Native GPUI Researcher/Scout/Atlas/Iris kit marks stay generated; they already show Idle/Thinking/Searching/Working via `live_mark`. Sequence product identity in GPUI is the bundle icon. `og/sequence.png` is a product screenshot, not a logo.

## Pipeline

```
python3 scripts/make-icon.py          # install runtime copies
python3 src/build.py                  # from this folder: rebuild the package
python3 native/tools/bundle_macos.py  # SequenceNova.icns from platform/macos PNGs
```

`scripts/make-icon.py` copies optical SVGs and validated `platform/` binaries, then rasterises Tauri `32x32.png` (optical tile), `128x128.png` and `icon.png` (master 2× then Lanczos). It does not redraw eyes.

## Optical sizes

16/32/64 tiles match the reviewed small assets. **24 and 48 are newly derived** in this package (same rules, not reviewed on their own). This PR inspected them at 4× (geometry holds, pixel eyes on 24, vector eyes on 48) but does not wire them. The Solid mark uses 16 (sidebar) and 32 (empty chat) only.

## Motion

`states/pilot-states.json` has a shared body and 64-point eye outlines so DEFAULT→THINKING can morph. The app crossfades the exact optical SVGs (opacity only). `html.still` and `prefers-reduced-motion` switch instantly. At ≤32px the whole optical file is swapped; there is no path morph.

## Platform testing

- Windows `.ico` and web favicons/apple-touch/PWA icons: copied from `platform/` (Pillow-assembled, PNG entries).
- macOS `.icns`: package container was parsed and Pillow can read it; **it has not been opened on a Mac** (no `iconutil` on the build box). Native `write_icns` uses the same PNGs: 128–1024 padded (824/1024), 16/32/64 full-bleed optical. Confirm in Finder/Dock before a Mac release.
- iOS square sources are in `platform/ios/` for a future AppIcon catalog. This repo has no iOS/Android app target.

## What is not in git from the zip

Bulk 128–1024 PNG dumps and `extras/*/png` stay out of the tree. Extra eye-option SVG masters are in `extras/` (optional, not product states). Regenerating the package writes them locally.
