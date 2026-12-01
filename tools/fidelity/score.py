"""Score candidate renders against the reference PNGs, one process per scene.

Usage: python score.py <candidate_dir> [--out DIR] [--scenes 102,102-dark] [--slice K/N]
                       [--workers 6] [--no-heatmaps] [--self]

A candidate dir holds <scene>.png files named by the ids in scenes.json (102.png, 102-win-dark.png),
either full frames like the references or window-interior renders (the app fills the OS window and draws
no fake frame, owner Nov 5 2026). Only the window interior is scored; the OS-drawn parts in `mask`
(corners, traffic lights, window buttons) never count. Coordinates in the output are interior px.
Writes <out>/scores.jsonl (one line per scene), <out>/run.json and <out>/heatmaps/<scene>.png for
every scene with any differing pixel (an identical render has none).
--self scores every reference against itself (the speed benchmark and the perfect-score control).
Exit 0: every candidate scored. 1: a candidate could not be scored (wrong size, unreadable, a file
name that is no scene). 2: usage (no candidates, unknown --scenes id, bad --slice).

Metrics (all also per region):
  pct_diff   % of pixels whose YIQ colour difference exceeds 0.05 on pixelmatch's scale (its default is
             0.1; 0.05 still counts a missing 8 % hairline). The headline: lower is better.
  ssim       mean SSIM of the grey image at 1x (CSS px), 7x7 box windows. Higher is better.
  edge_f1    Sobel edges at 1x matched within 1 CSS px (2 device px) both ways. Higher is better.
  pct_t16, mean_abs: the GPUI spike's numbers (max channel difference > 16; mean absolute).
hotspots: the 5 largest clusters of differing pixels (16 px cells), each with its box and region.
"""
import argparse
import hashlib
import json
import sys
import time
from concurrent.futures import ProcessPoolExecutor, as_completed
from datetime import datetime, timezone
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import DEFAULT_WORKERS, HERE, below_normal_priority, load_registry, ref_dir  # noqa: E402

PIX_T = 0.05
YIQ_MAX = 35215.0
EDGE_T = 60.0
EDGE_TOL_CSS = 1
SSIM_WIN = 7
CELL = 16
CELL_MIN = 4
PARAMS = {"pix_t": PIX_T, "edge_t": EDGE_T, "edge_tol_css": EDGE_TOL_CSS, "ssim_win": SSIM_WIN, "cell": CELL}
OTHER = "other"


def label_map(h, w, regions):
    """Region index per pixel (0 = other), later regions drawn over earlier ones."""
    names = [OTHER]
    lab = np.zeros((h, w), np.uint8)
    for r in regions:
        if r["name"] not in names:
            names.append(r["name"])
        lab[r["y"]:r["y"] + r["h"], r["x"]:r["x"] + r["w"]] = names.index(r["name"])
    return lab, names


_YIQ = np.array([[0.29889531, 0.58662247, 0.11448223],
                 [0.59597799, -0.27417610, -0.32180189],
                 [0.21147017, -0.52261711, 0.31114694]], np.float64)
_W = np.array([0.5053, 0.299, 0.1957])
# The largest YIQ delta a pixel can reach when no channel moves by more than 1 (a corner of the cube):
# a pixel whose channels all moved by PRE or less can never pass the threshold, so it is not converted.
_CORNER = max(float(_W @ (_YIQ @ np.array(sg)) ** 2) for sg in np.array(np.meshgrid([-1, 1], [-1, 1], [-1, 1])).T.reshape(-1, 3))
PRE = int(np.floor(np.sqrt(YIQ_MAX * PIX_T * PIX_T / _CORNER)))


def pixel_diff(c, r):
    """Compare two RGB uint8 arrays. Returns the YIQ mask (pixelmatch's colour metric over PIX_T), the
    max-channel > 16 mask, the any-change mask and the summed absolute channel difference."""
    ad = np.maximum(c, r)
    ad -= np.minimum(c, r)
    m = np.maximum(np.maximum(ad[..., 0], ad[..., 1]), ad[..., 2])
    any_d = m > 0
    t16 = m > 16
    abs_sum = float(ad.sum(dtype=np.uint64))
    yiq = np.zeros(m.shape, bool)
    idx = np.flatnonzero(m > PRE)
    if idx.size:
        d = c.reshape(-1, 3)[idx].astype(np.float32) - r.reshape(-1, 3)[idx]
        dr, dg, db = d[:, 0], d[:, 1], d[:, 2]
        y = 0.29889531 * dr + 0.58662247 * dg + 0.11448223 * db
        i = 0.59597799 * dr - 0.27417610 * dg - 0.32180189 * db
        q = 0.21147017 * dr - 0.52261711 * dg + 0.31114694 * db
        yiq.ravel()[idx] = (0.5053 * y * y + 0.299 * i * i + 0.1957 * q * q) > YIQ_MAX * PIX_T * PIX_T
    return yiq, t16, any_d, abs_sum


def to_interior(rects, x, y, w, h):
    """Rects from full-frame px to window-interior px, clipped to the interior."""
    out = []
    for r in rects:
        x0, y0 = max(0, r["x"] - x), max(0, r["y"] - y)
        x1, y1 = min(w, r["x"] + r["w"] - x), min(h, r["y"] + r["h"] - y)
        if x1 > x0 and y1 > y0:
            out.append({**r, "x": x0, "y": y0, "w": x1 - x0, "h": y1 - y0})
    return out


def load_pair(cand_path, ref_path, regions, frame):
    """The reference cropped to the window interior, and the candidate: a full frame (cropped the same way)
    or a window-interior render. Masked rects (corners, traffic lights, window buttons: the OS draws them)
    take the reference's pixels, so they never count. Returns arrays, 1x greys and interior regions."""
    with Image.open(ref_path) as im:
        ref = im.convert("RGB")
    with Image.open(cand_path) as im:
        cand = im.convert("RGB")
    if frame:
        x, y, w, h = frame["interior"]
        if cand.size == ref.size:
            cand = cand.crop((x, y, x + w, y + h))
        elif cand.size != (w, h):
            raise ValueError(f"size mismatch: candidate {cand.width}x{cand.height}; "
                             f"want {w}x{h} (window interior) or {ref.width}x{ref.height} (full frame)")
        ref = ref.crop((x, y, x + w, y + h))
        regions = to_interior(regions, x, y, w, h)
    elif cand.size != ref.size:
        raise ValueError(f"size mismatch: candidate {cand.width}x{cand.height}, reference {ref.width}x{ref.height}")
    r = np.asarray(ref)
    c = np.array(cand)
    if frame:
        for m in to_interior(frame["mask"], x, y, w, h):
            c[m["y"]:m["y"] + m["h"], m["x"]:m["x"] + m["w"]] = r[m["y"]:m["y"] + m["h"], m["x"]:m["x"] + m["w"]]
    gc = np.asarray(Image.fromarray(c).convert("L").reduce(2), dtype=np.float32)
    gr = np.asarray(ref.convert("L").reduce(2), dtype=np.float32)
    return c, r, gc, gr, regions


def _box(x, k):
    """Mean over every k x k window (valid part), as k shifted adds per axis: exact enough in float32."""
    h, w = x.shape
    r = x[:, 0:w - k + 1].copy()
    for j in range(1, k):
        r += x[:, j:w - k + 1 + j]
    out = r[0:h - k + 1].copy()
    for j in range(1, k):
        out += r[j:h - k + 1 + j]
    return out * np.float32(1.0 / (k * k))


def ssim_map(a, b, k=SSIM_WIN):
    a = a.astype(np.float32)
    b = b.astype(np.float32)
    ma, mb = _box(a, k), _box(b, k)
    mab = ma * mb
    m2 = ma * ma + mb * mb
    c1, c2 = np.float32((0.01 * 255) ** 2), np.float32((0.03 * 255) ** 2)
    num = (2 * mab + c1) * (2 * (_box(a * b, k) - mab) + c2)
    den = (m2 + c1) * (_box(a * a + b * b, k) - m2 + c2)
    return num / den


def edges(g):
    p = np.pad(g, 1, mode="edge")
    sx = p[:, 2:] - p[:, :-2]
    sy = p[2:, :] - p[:-2, :]
    gx = sx[:-2] + 2 * sx[1:-1] + sx[2:]
    gy = sy[:, :-2] + 2 * sy[:, 1:-1] + sy[:, 2:]
    return gx * gx + gy * gy > EDGE_T * EDGE_T


def dilate(mask, r=EDGE_TOL_CSS):
    """Square dilation by r px (separable max over shifts)."""
    out = mask.copy()
    for d in range(1, r + 1):
        out[:, d:] |= mask[:, :-d]
        out[:, :-d] |= mask[:, d:]
    row = out.copy()
    for d in range(1, r + 1):
        out[d:, :] |= row[:-d, :]
        out[:-d, :] |= row[d:, :]
    return out


def _f1(ec, er, em_c, em_r):
    if ec + er == 0:
        return 1.0, 1.0, 1.0
    p = em_c / ec if ec else 0.0
    r = em_r / er if er else 0.0
    return (2 * p * r / (p + r) if p + r else 0.0), p, r


def hotspots(diff, lab, names, top=5):
    h, w = diff.shape
    gh, gw = -(-h // CELL), -(-w // CELL)
    pad = np.zeros((gh * CELL, gw * CELL), np.int32)
    pad[:h, :w] = diff
    cells = pad.reshape(gh, CELL, gw, CELL).sum(axis=(1, 3))
    flag = cells >= CELL_MIN
    seen = np.zeros_like(flag)
    found = []
    for cy, cx in zip(*np.nonzero(flag)):
        if seen[cy, cx]:
            continue
        stack, comp = [(cy, cx)], []
        seen[cy, cx] = True
        while stack:
            y, x = stack.pop()
            comp.append((y, x))
            for dy in (-1, 0, 1):
                for dx in (-1, 0, 1):
                    ny, nx = y + dy, x + dx
                    if 0 <= ny < gh and 0 <= nx < gw and flag[ny, nx] and not seen[ny, nx]:
                        seen[ny, nx] = True
                        stack.append((ny, nx))
        ys = [p[0] for p in comp]
        xs = [p[1] for p in comp]
        px = int(sum(cells[p] for p in comp))
        found.append((px, min(ys), min(xs), max(ys) + 1, max(xs) + 1))
    found.sort(reverse=True)
    out = []
    for px, y0, x0, y1, x1 in found[:top]:
        Y0, X0, Y1, X1 = y0 * CELL, x0 * CELL, min(h, y1 * CELL), min(w, x1 * CELL)
        sub = lab[Y0:Y1, X0:X1][diff[Y0:Y1, X0:X1]]
        region = names[int(np.bincount(sub, minlength=len(names)).argmax())] if sub.size else OTHER
        out.append({"x": int(X0), "y": int(Y0), "w": int(X1 - X0), "h": int(Y1 - Y0), "px": px, "region": region})
    return out


def _sha(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()[:16]


def heatmap(path, ref_g, diff, miss_edges, regions, spots):
    """1x picture: the reference in pale grey, red where pixels differ, blue where a reference edge has
    no candidate edge near it, regions outlined, hotspots boxed and numbered."""
    base = (255 - (255 - ref_g) * 0.3).astype(np.uint8)
    rgb = np.repeat(base[..., None], 3, axis=2)
    h, w = ref_g.shape
    d1 = diff[:h * 2, :w * 2].reshape(h, 2, w, 2).any(axis=(1, 3))
    rgb[d1] = (226, 40, 40)
    rgb[miss_edges] = (30, 80, 220)
    im = Image.fromarray(rgb)
    dr = ImageDraw.Draw(im)
    for r in regions:
        dr.rectangle([r["x"] // 2, r["y"] // 2, (r["x"] + r["w"]) // 2 - 1, (r["y"] + r["h"]) // 2 - 1], outline=(150, 150, 150))
    font = ImageFont.load_default(size=16)
    for n, s in enumerate(spots, 1):
        if s["w"] * s["h"] > 0.4 * h * w * 4:
            continue  # a cluster around the whole frame would box the page; it is still in the JSON
        box = [s["x"] // 2 - 3, s["y"] // 2 - 3, (s["x"] + s["w"]) // 2 + 2, (s["y"] + s["h"]) // 2 + 2]
        dr.rectangle(box, outline=(240, 170, 0), width=3)
        dr.text((box[0] + 2, max(0, box[1] - 18)), str(n), fill=(200, 120, 0), font=font)
    im.save(path, compress_level=1)


def score_pair(cand_path, ref_path, regions, heatmap_path=None, frame=None):
    """Score one candidate PNG against its reference, inside the window when `frame` (interior, mask) is
    given. Coordinates in the result are window-interior px then. Raises ValueError on a size mismatch."""
    t0 = time.perf_counter()
    c, r, gc, gr, regions = load_pair(cand_path, ref_path, regions, frame)
    h, w = r.shape[:2]
    lab, names = label_map(h, w, regions)
    nl = len(names)
    diff, t16, any_d, abs_sum = pixel_diff(c, r)
    sm = ssim_map(gc, gr)
    half = SSIM_WIN // 2
    lab1 = lab[: gr.shape[0] * 2:2, : gr.shape[1] * 2:2]
    lab_s = lab1[half:half + sm.shape[0], half:half + sm.shape[1]]
    ec, er = edges(gc), edges(gr)
    ecd, erd = dilate(ec), dilate(er)

    def by(mask, labels):
        return np.bincount(labels[mask], minlength=nl).astype(np.int64)

    n_px = np.bincount(lab.ravel(), minlength=nl)
    n_diff = by(diff, lab)
    n_t16 = by(t16, lab)
    s_sum = np.bincount(lab_s.ravel(), weights=sm.ravel(), minlength=nl)
    s_n = np.bincount(lab_s.ravel(), minlength=nl)
    e_c, e_r = by(ec, lab1), by(er, lab1)
    m_c, m_r = by(ec & erd, lab1), by(er & ecd, lab1)

    f1, p, rc = _f1(int(ec.sum()), int(er.sum()), int((ec & erd).sum()), int((er & ecd).sum()))
    res = {
        "size": [w, h],
        "pct_diff": round(100.0 * float(diff.sum()) / diff.size, 4),
        "ssim": round(float(sm.mean()), 5),
        "edge_f1": round(f1, 5),
        "edge_precision": round(p, 5),
        "edge_recall": round(rc, 5),
        "pct_t16": round(100.0 * float(t16.sum()) / t16.size, 4),
        "mean_abs": round(abs_sum / (h * w * 3), 3),
        "pct_any": round(100.0 * float(any_d.sum()) / any_d.size, 4),
        "regions": {},
    }
    for i, name in enumerate(names):
        if n_px[i] == 0:
            continue
        rf1 = _f1(int(e_c[i]), int(e_r[i]), int(m_c[i]), int(m_r[i]))[0]
        res["regions"][name] = {
            "pct_diff": round(100.0 * float(n_diff[i]) / float(n_px[i]), 4),
            "ssim": round(float(s_sum[i] / s_n[i]), 5) if s_n[i] else 1.0,
            "edge_f1": round(rf1, 5),
            "pct_t16": round(100.0 * float(n_t16[i]) / float(n_px[i]), 4),
            "px": int(n_px[i]),
        }
    res["hotspots"] = hotspots(diff, lab, names)
    res["heatmap"] = None
    if heatmap_path and res["pct_any"] > 0:  # an identical render has nothing to show
        heatmap(heatmap_path, gr, diff, er & ~ecd, regions, res["hotspots"])
        res["heatmap"] = Path(heatmap_path).name
    res["ms"] = int((time.perf_counter() - t0) * 1000)
    return res


def _job(job):
    line = {"scene": job["scene"]}
    try:
        line["status"] = "ok"
        line.update(score_pair(job["cand"], job["ref"], job["regions"], job.get("heatmap"), job.get("frame")))
        line["ref_sha"] = job["ref_sha"]
        line["cand_sha"] = _sha(job["cand"])
    except ValueError as e:
        line = {"scene": job["scene"], "status": "error", "reason": str(e)}
    except OSError as e:
        line = {"scene": job["scene"], "status": "error", "reason": f"cannot read candidate: {e}"}
    return line


def parse_slice(text):
    k, n = (int(x) for x in text.split("/"))
    if not (1 <= k <= n):
        raise ValueError
    return k, n


def plan(registry, cand_dir, scenes=None, sl=None, self_mode=False, root=None):
    """Which scenes to score, which are missing, and which candidate files name no scene."""
    order = [s["id"] for s in registry["scenes"]]
    by_id = {s["id"]: s for s in registry["scenes"]}
    if self_mode:
        files = {sid: Path(root) / by_id[sid]["file"] for sid in order}
    else:
        files = {p.stem: p for p in sorted(Path(cand_dir).glob("*.png"))}
    unknown = sorted(k for k in files if k not in by_id)
    wanted = scenes if scenes else [sid for sid in order if sid in files] + unknown
    if sl:
        k, n = sl
        universe = scenes if scenes else order + unknown
        wanted = [sid for i, sid in enumerate(universe) if i % n == k - 1 and (scenes or sid in files)]
        missing = [sid for i, sid in enumerate(universe) if i % n == k - 1 and sid not in files and sid in by_id]
    else:
        missing = [sid for sid in (scenes or order) if sid not in files]
    todo = [sid for sid in wanted if sid in files]
    return todo, missing, unknown, files


def main(argv=None):
    ap = argparse.ArgumentParser(description="Score candidate PNGs against the references.")
    ap.add_argument("candidate_dir", nargs="?")
    ap.add_argument("--out")
    ap.add_argument("--scenes", help="comma-separated scene ids (default: every <scene>.png in the dir)")
    ap.add_argument("--slice", help="K/N: score every Nth scene starting at the Kth (parallel checkers)")
    ap.add_argument("--workers", type=int, default=DEFAULT_WORKERS)
    ap.add_argument("--no-heatmaps", action="store_true")
    ap.add_argument("--self", action="store_true", help="score every reference against itself")
    ap.add_argument("--ref-dir")
    ap.add_argument("--registry")
    args = ap.parse_args(argv)
    below_normal_priority()
    registry = load_registry(args.registry) if args.registry else load_registry()
    by_id = {s["id"]: s for s in registry["scenes"]}
    root = ref_dir(args.ref_dir)
    if not args.self and (not args.candidate_dir or not Path(args.candidate_dir).is_dir()):
        print(f"usage: candidate dir not found: {args.candidate_dir}")
        return 2
    scenes = [s.strip() for s in args.scenes.split(",") if s.strip()] if args.scenes else None
    bad = [s for s in scenes or [] if s not in by_id]
    if bad:
        print(f"usage: not scene ids in scenes.json: {', '.join(bad)}")
        return 2
    try:
        sl = parse_slice(args.slice) if args.slice else None
    except ValueError:
        print(f"usage: --slice wants K/N with 1 <= K <= N, got {args.slice}")
        return 2
    todo, missing, unknown, files = plan(registry, args.candidate_dir, scenes, sl, args.self, root)
    if not todo:
        print(f"usage: no candidate PNGs to score in {args.candidate_dir} (missing {len(missing)})")
        return 2
    out = Path(args.out) if args.out else (HERE / "out" / "self" if args.self else Path(args.candidate_dir) / "_score")
    (out / "heatmaps").mkdir(parents=True, exist_ok=True)
    lines = {sid: {"scene": sid, "status": "error", "reason": "not a scene id in scenes.json (name files <scene>.png)"} for sid in todo if sid not in by_id}
    jobs = []
    for sid in todo:
        if sid not in by_id:
            continue
        s = by_id[sid]
        jobs.append({
            "scene": sid,
            "cand": str(files[sid]),
            "ref": str(root / s["file"]),
            "ref_sha": s["sha256"],
            "regions": s["regions"],
            "frame": {"interior": s["interior"], "mask": s["mask"]} if s.get("interior") else None,
            "heatmap": None if args.no_heatmaps else str(out / "heatmaps" / f"{sid}.png"),
            "px": s["width"] * s["height"],
        })
    jobs.sort(key=lambda j: -j["px"])  # tall pages first, so no worker ends on one
    t0 = time.perf_counter()
    started = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    if args.workers <= 1:
        for j in jobs:
            lines[j["scene"]] = _job(j)
    else:
        with ProcessPoolExecutor(max_workers=args.workers, initializer=below_normal_priority) as ex:
            futs = [ex.submit(_job, j) for j in jobs]
            for f in as_completed(futs):
                ln = f.result()
                lines[ln["scene"]] = ln
    seconds = round(time.perf_counter() - t0, 2)
    rank = {sid: i for i, sid in enumerate(s["id"] for s in registry["scenes"])}
    ordered = sorted(lines.values(), key=lambda ln: (rank.get(ln["scene"], 10 ** 6), ln["scene"]))
    with open(out / "scores.jsonl", "w", encoding="utf-8", newline="\n") as f:
        for ln in ordered:
            f.write(json.dumps(ln, ensure_ascii=True) + "\n")
    errors = [ln for ln in ordered if ln["status"] != "ok"]
    run = {
        "started": started,
        "seconds": seconds,
        "workers": args.workers,
        "candidate_dir": str(Path(args.candidate_dir).resolve()) if args.candidate_dir else "references (--self)",
        "slice": args.slice,
        "scored": len(ordered) - len(errors),
        "errors": [e["scene"] for e in errors],
        "missing": missing,
        "unknown": unknown,
        "params": PARAMS,
    }
    with open(out / "run.json", "w", encoding="utf-8", newline="\n") as f:
        json.dump(run, f, indent=1)
    ok = [ln for ln in ordered if ln["status"] == "ok"]
    print(f"scored {len(ok)} scenes in {seconds} s with {args.workers} workers; {len(errors)} errors; "
          f"{len(missing)} not rendered; out {out}")
    for e in errors:
        print(f"ERROR {e['scene']}: {e['reason']}")
    for ln in sorted(ok, key=lambda x: -x["pct_diff"])[:5]:
        print(f"  {ln['scene']}: pct_diff {ln['pct_diff']} ssim {ln['ssim']} edge_f1 {ln['edge_f1']}")
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
