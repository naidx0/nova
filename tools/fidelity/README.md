# Fidelity loop

Compares the new front end's renders with the 206 reference PNGs in
`C:/Users/pcuser/Projects/sequence-reference-final` (set `FIDELITY_REF_DIR` to move it). It reads PNGs only,
so a GPUI build and a web build are checked the same way. The PNGs guide the look; they are not a pixel-perfect
gate (owner, Nov 5 2026), so `check.py` is advisory unless `--strict` is given. Every tool runs at below-normal
priority; the scorer uses 6 worker processes unless told otherwise.

## Setup, once per worktree

```
py -3.13 -m venv tools/fidelity/.venv
tools/fidelity/.venv/Scripts/python -m pip install -r tools/fidelity/requirements.txt
tools/fidelity/.venv/Scripts/python -m pytest tools/fidelity/tests -q      # the controls, about 35 s
```

Below, `fid/score.py` is short for `tools/fidelity/.venv/Scripts/python tools/fidelity/score.py`, run from the
worktree root, and the same for the other tools.

## What is compared

The real app fills the OS window and never draws the references' fake frame (owner, Nov 5 2026). So only the
**window interior** is scored: each scene's `interior` in `scenes.json` is the window inside its 1 px border,
measured from the PNG (2808 x 1728 px for the standard pages, that is 1404 x 864 CSS px at 2x; the long pages
are taller). Inside it, the `mask` rects are what the OS draws: the four rounded corners, the macOS traffic
lights, and on `-win` scenes the minimise, maximise and close zone. Masked pixels take the reference's
values before scoring, so they never count for or against a render (and count as matching in `pct_diff`).

A candidate is one PNG per scene named `<scene>.png` with an id from `scenes.json`: `102.png`, `102-dark.png`,
`102-win.png`, `102-win-dark.png`, `112-chat-search.png` (two pages share 112, so both keep their name). It is
either a **window-interior render** (exactly the `interior` size) or a **full frame** the size of the
reference (cropped to the interior; its backdrop is ignored). Any other size fails that scene, and the reason
names both accepted sizes. Without `--scenes`, a file whose name is no scene id fails too, so a typo
(`102-dark-win.png`) never passes silently; with `--scenes`, other files are listed under `unknown` in `run.json`.
Coordinates in scores, hotspots and heatmaps are window-interior px.

## Files

| File | What it is |
|---|---|
| `scenes.json` | The registry: one entry per reference PNG (id, page, folder, theme, chrome, size, hash, window, interior, mask, regions). Derived by `build_scenes.py`; never edit it by hand. |
| `ratchet.json` | The best recorded scores per scene and the calibrated noise band. Starts with no scenes. |
| `score.py` | Scores a dir of candidates in parallel: `scores.jsonl`, `run.json`, `heatmaps/<scene>.png`. |
| `check.py` | Compares runs with the ratchet. Advisory; `--strict` gates. `--update` raises the ratchet. |
| `report.py` | `report.md` (worst first, per region) and `contact-sheet.png` (1080 px wide). |
| `calibrate.py` | Measures jitter between renders of the same scenes and writes the noise band. |
| `build_scenes.py` | Rebuilds `scenes.json` from the reference folder; `--check` says whether it is current. |
| `tests/` | The controls. |

## A builder lane: the scenes it touched

1. Render the scenes your change touches into a dir of your own, light and dark, and the `-win` variants where
   the reference has them (102, 201, 401, 501, 602). Window-interior renders are the natural output.
2. Score and check only those:

```
fid/score.py C:/dev/fid/<lane> --scenes 102,102-dark
fid/check.py C:/dev/fid/<lane>/_score --require 102,102-dark
```

`check.py` prints a line per finding and exits 0: `REGRESSED 102: sidebar edge_f1 0.99362 -> 0.99 (-0.00362,
band 0.00041)`, `ERROR` (could not score), `REQUIRED-MISSING` (you said you would render it), and as
information `IMPROVED`, `NEW`, `STALE`, `MISSING`. Add `--strict` where a finding should stop the lane (exit 1).

3. To see it: `fid/report.py C:/dev/fid/<lane>/_score` writes `report.md` and `contact-sheet.png` next to the
   scores; attach the sheet to the lane's report. The heatmap marks red where pixels differ and blue where a
   reference edge has no candidate edge within 1 CSS px; yellow boxes are the hotspots, numbered by size.

Lanes never run `--update` or `--accept`.

## A wave check: every scene, sliced across parallel checkers

Render all scenes at the wave's head, then run N scorers at once, each on a slice, and check them together:

```
fid/score.py <renders> --slice 1/3 --workers 2 --out <runs>/s1
fid/score.py <renders> --slice 2/3 --workers 2 --out <runs>/s2
fid/score.py <renders> --slice 3/3 --workers 2 --out <runs>/s3
fid/check.py <runs> --require all
fid/report.py <runs> --worst 12
```

`check.py` and `report.py` merge every `scores.jsonl` under the dirs they are given. Slices are disjoint and
cover every scene (`tests/test_score.py`). One scorer with 6 workers already does all 206 scenes in under 40 s
(Speed, below), so slicing pays when renders arrive from several lanes or machines.

## After a merge: the orchestrator raises the ratchet

```
fid/score.py <renders of the merged head> --out <run>
fid/check.py <run> --update
git commit -m "fidelity: ratchet after <merge>" -- tools/fidelity/ratchet.json
```

`--update` keeps, per metric and per region, the better of the recorded best and this run, and records scenes
seen for the first time. It never lowers a number. To take an intended change (a reviewed design change, a
replaced reference): `fid/check.py <run> --update --accept 102,102-dark`.

- The reference folder changed: run `fid/build_scenes.py` (then `--check` prints OK). Scenes whose PNG changed
  show as `STALE` and are not compared until `--accept` records them afresh.
- The renderer changed (GPUI against web, a new GPU driver, fonts): render the same scenes twice or more, each
  in a fresh process, and run `fid/calibrate.py <dir1> <dir2> ... --write --note "<what rendered them>"`
  (seconds, not minutes).

## Metrics

| Metric | What it measures | Better |
|---|---|---|
| `pct_diff` | % of pixels whose YIQ colour difference is over 0.05 on pixelmatch's scale (pixelmatch's default is 0.1; 0.05 still counts a missing 8 % hairline). The headline. | lower |
| `ssim` | Mean SSIM of the grey image at 1x (CSS px), 7 x 7 windows. | higher, 1.0 = same |
| `edge_f1` | Sobel edges at 1x, each matched to an edge of the other image within 1 CSS px (2 device px), both ways. Structure, tolerant of anti-aliasing and 1 px drift. | higher, 1.0 = same |
| `pct_t16`, `mean_abs` | The GPUI spike's numbers (max channel difference over 16; mean absolute difference), for continuity. | lower |

Every metric is also computed per region, and `hotspots` lists the five largest clusters of differing pixels
(16 px cells) with their box and the region they fall in. A scene regresses when any of the three compared
metrics, for the page or for any region, gets worse by more than the band. One number is not enough: on the
web spike render, painting out the Home icon *lowered* `pct_diff` (that icon was already drawn off by a pixel),
while the sidebar's `edge_f1` fell by 0.0036.

## Regions and masks

`build_scenes.py` measures them from each PNG, in full-frame device px: the window from its border against the
backdrop (#dce0e7 light, #1a1c21 dark), the corner radius from where the top border starts, the traffic
lights as the saturated pixels in the window's top-left corner, the sidebar from the long vertical hairline,
the page header from the long horizontal hairline under it, the Windows buttons from the three glyphs at the
right end of the header strip, and the composer as the lowest box that has a send button (a filled disc 22 to
42 CSS px across) with any tray stacked on it. Later regions win where two overlap. Found in 206 scenes:
window and interior 206, content 206, sidebar 198, page_header 198, titlebar 198, composer 92, traffic-light
mask 188 (every mac scene with a sidebar, and no other), window-button mask 10 of 10 `-win` scenes. The 8 scenes without a
sidebar are 005 and the onboarding pages 010 to 012. In 201-win the window buttons touch the header's own
buttons, so its zone is taken from 102-win (marked `from`). Known misses: the composer of 211 is not found;
the automation inputs of 301 and 310 count as composers. Re-measuring a sample gives exactly what
`scenes.json` holds (`tests/test_registry.py`).

## Noise band

`calibrate.py` renders nothing itself: it scores two or more renders of the same scenes, takes the largest
spread of each metric between them (the jitter), plants a 20 x 20 px (10 x 10 CSS px) wrong-colour block at
the centre of each region of the first render, and sets band = max(3 x jitter, half the smallest effect of
such a block). So a defect that size anywhere still shows, and a renderer that wobbles widens the band.

Calibrated on Nov 5 2026 from five renders of scene 102 by the spike's web baseline (`spike/web/index.html`
served over http://127.0.0.1, headless Chrome 156, 1440 x 900 at 2x, a fresh browser each time), scored inside
the window. All five were byte-identical, to each other and to `spike/shots/web-102.png`: jitter 0.

| Level | Metric | Jitter | Smallest block effect | Band |
|---|---|---:|---:|---:|
| page | pct_diff | 0 | 0.0046 | 0.0023 |
| page | ssim | 0 | 0.00007 | 0.00003 |
| page | edge_f1 | 0 | 0.00036 | 0.00018 |
| region | pct_diff | 0 | 0.0116 | 0.0057 |
| region | ssim | 0 | 0.00029 | 0.00014 |
| region | edge_f1 | 0 | 0.00083 | 0.00041 |

Not measured: GPUI. The spike's built exe has no `shot` feature, and building it means a heavy cargo run in a
target dir another lane is using. Render two or more scenes twice with the real front end and rerun
`calibrate.py --write` before reading much into small regressions.

## Speed

All 206 scenes, this PC (16 logical CPUs), workers at below-normal priority while a game was running.
`self` scores each reference against itself (nothing differs, no heatmaps written); `perturbed` scores
every reference shifted 2 px right and 3 levels brighter (every pixel differs, every scene gets a heatmap):
the expensive case.

| Workers | self | perturbed | Commit |
|---:|---:|---:|---|
| 1 | 97.6 s | 124.9 s | c9cdd7d68 (full frame) |
| 4 | 39.1 s | 41.8 s | c9cdd7d68 (full frame) |
| 6 | 32.4 s | 36.7 s | c9cdd7d68 (full frame) |
| 8 | 30.4 s | 35.0 s | c9cdd7d68 (full frame) |
| 6 (default) | 36.7 s | 39.0 s | window interior, this README's commit |

Target was the full set under 60 s: met from 4 workers up. Beyond 4 the game, not the scorer, is the limit.
Per scene, 0.5 to 0.6 s of one core: two PNG decodes (0.2 s), SSIM (0.13 s), pixels (0.09 s), heatmap (0.1 s).
The old layout audit took 23 min.

## The GPUI spike, scene 102

`spike/shots/gpui-102.png` (sha256 06d3b7f0e4fd871a) and `web-102.png` (43c1385b11b1e668), copied to
`out/spike/<gpui|web>/102.png` (full frames) and scored as scene 102 inside the window, traffic lights masked:

| Render | pct_diff | ssim | edge_f1 (P / R) | pct_t16 | mean_abs | worst region (pct_diff) |
|---|---:|---:|---:|---:|---:|---|
| GPUI | 3.1929 | 0.93603 | 0.96368 (0.951 / 0.977) | 3.2183 | 3.227 | composer 7.33 |
| Web (Chrome) | 2.8028 | 0.94426 | 0.96985 (0.962 / 0.978) | 2.8013 | 2.732 | composer 4.61 |

| Region | GPUI pct_diff / ssim / edge_f1 | Web pct_diff / ssim / edge_f1 |
|---|---|---|
| content | 2.7322 / 0.94068 / 0.94670 | 2.4854 / 0.94441 / 0.95332 |
| sidebar | 4.1793 / 0.92669 / 0.98726 | 3.9208 / 0.93726 / 0.99318 |
| page_header | 2.2752 / 0.95676 / 0.99141 | 1.8181 / 0.97335 / 0.98838 |
| titlebar | 0.6315 / 0.98401 / 0.99170 | 0.5902 / 0.98365 / 0.98503 |
| composer | 7.3337 / 0.87928 / 0.98591 | 4.6076 / 0.93279 / 0.99737 |

The largest hotspot in both is the doc popover over the thread (content, interior px 1040, 592, 1168 x 416).
Web is closer on every page-level metric. The spike's own `diff.py` on the same files gives `pct_diff_t16` 3.2
(GPUI) and 2.8 (web) on the full frame, matching this tool's full-frame `pct_t16` (3.1988, 2.8016); the 2.85
in its stored `web-102.json` predates the current `web-102.png`. Its `edge_f1_r2` allows 2 CSS px; this one 1.

## Exit codes

| Tool | 0 | 1 | 2 |
|---|---|---|---|
| `score.py` | every candidate scored | a candidate could not be scored (size, unreadable, name is no scene) | usage: no candidates, unknown `--scenes` id, bad `--slice` |
| `check.py` | advisory (findings printed), or `--strict` with none | `--strict` and a regression, an error or a missing `--require` scene | usage: no run, unknown id, runs scored with other settings, no band |
| `report.py` | written | | no run found |
| `build_scenes.py --check` | `scenes.json` is current | it is stale | |
| `calibrate.py` | band measured (and written with `--write`) | | fewer than two render dirs, or no shared scene |
