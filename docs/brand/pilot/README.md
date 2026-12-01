> **Nov 16 2026:** the logo slots of this package (the default mark, tile and platform icons that `scripts/make-icon.py` installs) now carry the locked Nova owl from `docs/brand/nova`. The thinking and searching faces, and the in-app Pilot marks, are unchanged.

# Sequence Pilot — approved brand package (handoff)

This repo's install path, motion, and platform testing notes: [REPO.md](REPO.md). Replacement inventory: [INVENTORY.md](INVENTORY.md).

Packaged 2026-11-06 from the approved art in `research-personality-proposals` (Max approved: A regular as main, B think for thinking, C listen for searching). The geometry, palette and material are not changed. This folder is assets only. App and website code is not part of it.

## Canonical state mapping (use only these three as product states)
| App state | Source art | Folder | Notes |
|---|---|---|---|
| **DEFAULT** (app icon, favicon, navbar, idle, listening) | A-listen | `states/default/` | The main icon everywhere (download, dock/home screen, website). |
| **THINKING** | B-think | `states/thinking/` | In-app thinking indicator. |
| **SEARCHING** | C-listen | `states/searching/` | In-app searching indicator. Max said C reads a bit "mad" and might later suit a fail or long-loop state. That is **not** mapped here; do not map it to failure on your own. |

`extras/` has all six eye options (A/B/C × listen/think) as tile and mark SVG plus PNG at 32/64/256/1024. They are optional and are not canonical states. `extras/C-listen` is the same art as SEARCHING, and `extras/B-think` is the same art as THINKING.

## Colors
- Ink (slices): `#343648`
- Tile background (lilac): `#DAD3EA`
- Eye core on the tile: `#F4F1FA`
- Mark on dark backgrounds: slices `#DAD3EA` (`*-mark-on-dark*`)
- Tile master only: soft drop shadow and soft eye socket (low-opacity `#3a3358`). Transparent marks are flat ink with no shadow.

## What is in each state folder
- `svg/pilot-<state>-tile-master.svg` is the master app tile (1024 viewBox, rounded rect rx 22.5%). For default/thinking/searching it is **byte-identical** to the approved `A-listen-tile.svg` / `B-think-tile.svg` / `C-listen-tile.svg`.
- `svg/pilot-<state>-mark.svg` and `-mark-on-dark.svg` are the **transparent mark**: no tile, background or shadow rectangle. The eyes are real transparent holes (even-odd), so the page background shows through. Use these for the website navbar/header.
- `tile/{svg,png}/…-tile-{16,24,32,48,64,128,256,512,1024}`: app tile.
- `mark/{svg,png}/…` and `mark-on-dark/{svg,png}/…`: transparent mark at the same sizes.

### Optical small variants vs master
- **128–1024**: rendered from the master vector geometry (2× supersampled, then downsampled).
- **64, 48**: separate small geometry drawn at that size, with slice widths/gaps set in pixels and vector eyes.
- **32, 24, 16**: separate small geometry with **pixel-placed eyes** (each eye is a hand-specified bitmap placed on the pixel grid). Do **not** produce these sizes by scaling down the 1024 PNG. Use the files as they are.
- 16/32/64 tiles are pixel-identical to the small assets Max already reviewed. **24 and 48 are new in this package.** They follow the same rules but Max has not reviewed them on their own.
- Eye containment (minimum distance from eye to the slice edge, in px) is in `validation-build.json`. Tile 16px: 0.72px on every state. Tile 24: ≥0.9. Tile 32: ≥1.21. 48/64: ≥1.14. At 16px the face is necessarily very simplified (a few pixels per eye).

## Platform outputs (`platform/`)
- `web/favicon.ico` (tile; 16/24/32/48/64, PNG entries, optical sizes). `web/favicon-mark.ico` (transparent mark, same sizes). `web/favicon.svg` (transparent mark). `web/apple-touch-icon.png` (180, full-bleed square, opaque). `web/icon-192.png` and `web/icon-512.png` (rounded tile for PWA manifests).
- `windows/pilot-default.ico` (16–256).
- `macos/pilot-default.icns`: hand-assembled container of PNG entries (icp4/icp5/icp6/ic07–ic14). Its structure was parsed and checked, and Pillow reads it, but it has **not** been opened on macOS (there was no `iconutil` on the build box). 128–1024 follow the macOS grid (824/1024 body with a transparent margin). 16/32/64 are the full-bleed optical tiles. Regenerate with `iconutil` from `macos/*.png` if the repo has its own pipeline.
- `ios/pilot-default-ios-square-*.png` (1024/512/180/167/152/120): **full-bleed opaque square with no rounded corners**, because iOS and Android apply their own mask. Use these for AppIcon or adaptive-icon sources, not the rounded tile.
- The cloud agent should regenerate platform icon sets from these files according to the repository's own config (Xcode asset catalog, Tauri/Electron icon config, Android mipmaps, manifest.json, and so on).

## State transitions and motion (intended, no animation file)
- The body (three slices) **stays fixed** between states. Only the eyes change.
- `states/pilot-states.json` has the shared body geometry and each state's eyes, resampled to **64 points per eye, starting at the top-most point, clockwise**, plus a ready `eye_path_d`. That makes DEFAULT (A) → THINKING (B) and → SEARCHING (C) path-compatible for interpolating the `d` attribute or for a morph in code. The coordinates are mark-local (circle center 0,0). Apply the same transform as the mark SVG.
- Respect `prefers-reduced-motion`: switch states instantly with no tween.
- The static DEFAULT is the fallback everywhere: loading, no JS, errors, and any size ≤32px. At small sizes, swap the whole pre-rendered asset instead of morphing.

## Replacement inventory checklist (for the PR)
- [ ] Website: favicon.ico, favicon.svg, apple-touch-icon, manifest icons (192/512), navbar/header logo (transparent mark; on-dark variant for dark themes), og/social image if it uses the old icon
- [ ] Docs/marketing site, if it is a separate app
- [ ] Desktop app: window/dock/taskbar icon (.icns/.ico/PNG set), tray icon if any, installer/DMG/download page icon
- [ ] Mobile app: iOS AppIcon (square source), Android launcher/adaptive icon
- [ ] In-app: avatar/logo components, loading/empty states, thinking/searching indicators (states/thinking, states/searching)
- [ ] Search the repo for old icon filenames/hashes and remove stale copies

## Regenerate
```
pip install cairosvg pillow
python3 src/build.py     # rebuilds states/, extras/, platform/, validation-build.json
python3 src/contact.py   # rebuilds contact-sheet.png and validation-alpha.json
```
`src/pilot.py` holds all the geometry, eyes, pixel bitmaps and the palette. It depends on nothing outside this folder.

## Provenance
- Geometry: the Pilot "three angled pill slices in a circle" family (from the 2026-11-04 marks/tokens mockups). The approved parameters are -45° angle, slice widths 52/76/52, pitch 76, circle radius 110.
- Eyes: research-personality-proposals A (sculpted pill), B (hand-cut), C (optical lid), each with listen and think states.
- `contact-sheet.png` shows default/thinking/searching tiles, the optical sizes at 1×, and the transparent mark on light and dark backgrounds plus navbar mockups. `src/_review-small-zoom.png` is a nearest-neighbour diagnostic only.
