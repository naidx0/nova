# Corners: why GPUI rounded off early, and the fix

This covers the person's note 12 ("corners round off too early in many places") and part of note 13 (squares, buttons,
hover boxes). Lane V measured it on the Mac on Dec 11 2026, on `mac/marks-corners-spec` from `pc/vision-latest`
(7c0c51c2).

## Finding

The cause is in the GPUI quad shader, not in Nova's radius tokens. A vendored patch from Nov 28 2026 ("Continuous
corners") drew every rounded quad as a squircle with Figma's corner smoothing at 60%. It extends each curve to
`r * (1 + s)` along both edges, where `s = clamp(min(half_w, half_h) / r - 1, 0, 0.6)`, and picks a superellipse
exponent that puts the 45 degree point where the circular arc's would be. Round 18 is CSS `border-radius`, which is a
plain circular arc. Round 18 and the brand book never set `corner-shape`. As a result, every card, row wash, hover box,
button, menu, composer and chip in GPUI left its straight edge sooner than the same radius in Chromium:

- The curve visibly starts 1.25 to 1.33 radii from the corner instead of 1 radius. At radius 18 that is 24 px instead of 18.
- On the first pixel row, the edge sits 11 to 18% further in (r 18: 18.5 px against 15.7).
- The open corner area is 8 to 11% larger.
- The 45 degree point is unchanged: 7.50 against 7.49 at r 18.

The diagonal matches and the run along the edge is longer, which is exactly "begins to curve earlier". It reads as a
softer, smaller-looking box.

The other candidates were ruled out by measurement:

| Candidate | Verdict | Evidence |
|---|---|---|
| Radius applied in device px instead of logical px | No | The probe draws in logical px at scale 2. The diagonal inset matches CSS to 0.01 to 0.07 px at every radius |
| GPUI's anti-aliasing | No | After the fix, every row from 0.5 px down is within 0.2 px of Chromium. Only the first device row differs by up to 0.6 CSS px: GPUI samples the SDF at the pixel centre, Skia uses analytic coverage |
| Border inset handling | No (once the arc is back) | With the squircle, the inner edge was a circular quarter-ellipse of `extent - border` inside a squircle outer edge, so the border thinned and thickened around the corner. With the arc, the inner radius is `r - border`, the same as CSS. 1 px border boxes match to at most 6 differing pixels |
| `radius::inner` nesting | Not the cause | One box at one radius already differs. `inner = max(4, outer - pad)` is CSS concentricity |
| Radius tokens a step off | No | `radius18::{CONTROL 8, SMALL 6, TINY 4}`, `CARD 12`, composer 18 and window 14 equal Round 18's `--r-ctl`, `--r-sm`, `--r-xs`, `--r-card`, `--r-cz` and `--r-win` |

## Method

The test card has five radii (4, 6, 8, 12, 18) and two kinds of box: a 120 x 80 black fill, and a white box with a
1 px black border. Each is 20 px from its neighbours on white and drawn at 2x.

- Chromium: `.audit/lane-v/card.html`, shot by `.audit/lane-v/shoot_card.cjs` (Playwright 1.65.2, Chrome Headless
  Shell 159, device scale 2) to `chromium.png`.
- GPUI: `.audit/lane-v/corners-probe/`, a crate that patches in `native/vendor/*` the way `native/Cargo.toml` does. It
  draws the same boxes with `div().rounded(px(r))` and `.border(px(1))` and reads them back through
  `Window::render_to_image` (the `--shot` path), at scale 2 on the built-in display. The outputs are `gpui-before.png`
  (vendored shader at 7c0c51c2) and `gpui-after.png` (with the fix).
- `.audit/lane-v/profile.py` reads the top-left corner of every box. `pixdiff.py` compares all four corners of every
  box with Chromium, pixel by pixel. Run each with `python3 -I`, numpy and pillow.

## Measured profiles (CSS px, at 2x)

The columns:

- **start**: how far along the top edge the first device row is still under 98% ink, which is where the curve visibly
  begins.
- **inset@k**: the edge's 50% crossing measured from the box's side, k px below the top.
- **diag**: the inset along the 45 degree line.
- **open area**: the uncovered area of the 24 x 24 corner square.

The 1 px border rows have the same outer edge to within 0.08 px; they are in `.audit/lane-v/profiles.md`.

| r | renderer | start | inset@0 | inset@0.5 | inset@1 | inset@2 | inset@3 | diag | open area |
|---|---|---|---|---|---|---|---|---|---|
| 4 | Chromium | 4.00 | 2.62 | 1.71 | 0.99 | 0.43 | 0.00 | 1.48 | 3.46 |
| 4 | GPUI before | 5.00 | 2.91 | 1.70 | 1.10 | 0.47 | 0.00 | 1.55 | 3.86 |
| 4 | GPUI after | 3.50 | 2.62 | 1.67 | 1.10 | 0.43 | 0.00 | 1.55 | 3.44 |
| 6 | Chromium | 6.00 | 4.45 | 3.18 | 2.41 | 1.36 | 0.61 | 2.47 | 7.81 |
| 6 | GPUI before | 7.50 | 4.91 | 3.24 | 2.36 | 1.35 | 0.74 | 2.50 | 8.65 |
| 6 | GPUI after | 5.50 | 4.29 | 3.10 | 2.34 | 1.34 | 0.64 | 2.50 | 7.66 |
| 8 | Chromium | 8.00 | 6.04 | 4.70 | 3.80 | 2.50 | 1.57 | 3.47 | 14.06 |
| 8 | GPUI before | 10.50 | 7.04 | 4.96 | 3.82 | 2.44 | 1.58 | 3.43 | 15.44 |
| 8 | GPUI after | 7.50 | 6.03 | 4.62 | 3.71 | 2.44 | 1.56 | 3.43 | 13.70 |
| 12 | Chromium | 12.00 | 9.73 | 7.85 | 6.68 | 5.00 | 3.83 | 4.95 | 31.29 |
| 12 | GPUI before | 16.00 | 11.49 | 8.67 | 7.09 | 5.09 | 3.80 | 4.95 | 34.67 |
| 12 | GPUI after | 11.50 | 9.58 | 7.83 | 6.67 | 5.01 | 3.80 | 4.95 | 30.81 |
| 18 | Chromium | 18.00 | 15.65 | 13.21 | 11.54 | 9.47 | 7.75 | 7.49 | 71.12 |
| 18 | GPUI before | 24.00 | 18.51 | 14.70 | 12.54 | 9.73 | 7.84 | 7.50 | 77.99 |
| 18 | GPUI after | 17.50 | 15.02 | 12.86 | 11.41 | 9.29 | 7.68 | 7.50 | 69.50 |

"start" moves in steps of one device pixel (0.5 CSS px), so 17.5 against 18 is a match.

### Pixel by pixel

This table counts the device pixels across all four corners of each box (24 x 24 CSS px per corner, 2x) whose ink
differs from Chromium's by more than 0.25, and gives the largest difference:

| r | box | before: px > 0.25 | before: max | after: px > 0.25 | after: max |
|---|---|---|---|---|---|
| 4 | fill | 0 | 0.18 | 0 | 0.18 |
| 4 | 1 px border | 0 | 0.19 | 0 | 0.18 |
| 6 | fill | 9 | 0.32 | 0 | 0.12 |
| 6 | 1 px border | 11 | 0.34 | 6 | 0.29 |
| 8 | fill | 48 | 0.41 | 0 | 0.16 |
| 8 | 1 px border | 94 | 0.43 | 0 | 0.15 |
| 12 | fill | 104 | 0.56 | 0 | 0.17 |
| 12 | 1 px border | 195 | 0.60 | 0 | 0.20 |
| 18 | fill | 199 | 0.73 | 6 | 0.28 |
| 18 | 1 px border | 425 | 0.87 | 3 | 0.27 |

### Crops

`.audit/lane-v/corners-sheet.png` shows every radius, fill then border. In each strip, from left to right: Chromium,
GPUI before, GPUI after, at 6x of the 2x shot. Per-radius crops at full size are in `.audit/lane-v/crops/`. At r 12 and
18 the "before" corner visibly tapers into the top edge, and the "after" corner overlays Chromium's.

![corner sheet](../../../.audit/lane-v/corners-sheet.png)

## The fix (committed on this branch)

The fix restores upstream's circular arc in both quad shaders. Nothing else in the kit changes: no token, helper or
compensation is needed, because Nova's radii are already Round 18's.

- `native/vendor/gpui-pre-apple/src/shaders.metal` and `native/vendor/gpui-pre-windows/src/shaders.hlsl`: remove
  `continuous_extent`, `continuous_exponent` and `continuous_sdf_impl`. Then `quad_fragment` and `quad_sdf` use
  `corner_to_point + corner_radius` and `quad_sdf_impl(corner_center_to_point, corner_radius)` again, and the border's
  inner ellipse is `corner_radius - border`. The Metal file is now byte-identical to crates.io `gpui-pre-apple 0.3.11`
  apart from the unrelated path-window patch.
- Each corner pixel also stops paying the squircle's four `pow`s.
- Guard: `native/kit/tests/css_corners.rs` replaces `continuous_corners.rs`. It reads both shaders for the arc and
  checks the arc's formula: the edge is straight from one radius out, and it has already left the box's line at 0.9
  radius. It failed on 7c0c51c2 and passes with the fix.
- `native/vendor/README.md` records the drop.
- Comments in `kit/src/markdown.rs` and `kit/tests/code_chips.rs` that said "continuous corner" now say rounded.

Pilot and house marks keep their own superellipse (`kit/src/marks/house.rs`, `shapes.rs`). Those are paths, not quads,
and Round 18 draws marks from their own SVG paths.

**Not verified here:** the Windows HLSL change has the same edit and is held to it by the same guard, but it was not
rendered on DirectX. The PC lane should run the probe there (it uses only GPUI and the platform crate) or the v2 scene
shots, and look at one card at r 12.

## Note 13 (squares, buttons, hover boxes)

This finding covers part of note 13. Every hover wash, square button and row highlight is a GPUI quad, so each took the
squircle. A 28 px control with `--r-ctl` 8 curved over 10.5 px of each edge instead of 8, which made squares look
"almost there". The fix above corrects their corners.

The other half of note 13 is separate. Hover fills that are too tight (padding, and reach past the glyph) are layout:
box size and padding. The corner fix does not change them. Match those against Round 18's computed hover boxes with
`tools/fidelity/v2_hover.py`.

## Follow-ups for the frontend lane

1. Re-shoot every `v2-*` scene in light and dark after this lands and re-run `tools/fidelity/v2_elements.py`. The
   radius findings there should fall.
2. Run the Windows check above.
