#!/usr/bin/env python3
"""Trace the Nano Banana master PNG into the one canonical mark SVG.

    python trace_mark.py <master.png> [--out ../brand/orbital-aperture.svg] [--tol 0.6]

Each blade is one connected ink region. Its outline is the convex hull simplified to the fewest corners that stay
within --tol units (of 100) of the hull, so straight edges stay straight. The blades are then made exactly four-fold:
each set of four rotated copies is averaged and re-rotated, so the file has one blade shape per orbit, not four
slightly different ones. The fit is checked by rasterising the result over the PNG mask (IoU).
"""
import argparse
import math
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage
from scipy.spatial import ConvexHull

ap = argparse.ArgumentParser()
ap.add_argument("png")
ap.add_argument("--out", default=str(Path(__file__).resolve().parent.parent / "brand" / "orbital-aperture.svg"))
ap.add_argument("--tol", type=float, default=0.6)
ap.add_argument("--radius", type=float, default=46.0, help="outer radius in the 100 box")
args = ap.parse_args()

img = np.asarray(Image.open(args.png).convert("L"), dtype=np.float32)
h, w = img.shape
corners = np.concatenate([img[:8, :8].ravel(), img[:8, -8:].ravel(), img[-8:, :8].ravel(), img[-8:, -8:].ravel()])
bg = float(np.median(corners))
ink = np.abs(img - bg) > 96  # crisp monochrome master: ink is far from the ground
ink = ndimage.binary_opening(ink, iterations=1)  # drop antialias specks
# blades may meet at a point; erode until they come apart, then hand every ink pixel back to its nearest blade
for it in range(0, 40):
    core = ndimage.binary_erosion(ink, iterations=it) if it else ink
    lab, n = ndimage.label(core)
    sizes = ndimage.sum(core, lab, range(1, n + 1))
    keep = [i + 1 for i, s in enumerate(sizes) if s > 0.0005 * h * w]
    if len(keep) >= 4 and len(keep) % 4 == 0:
        break
core_lab = np.where(np.isin(lab, keep), lab, 0)
_, (iy, ix) = ndimage.distance_transform_edt(core_lab == 0, return_indices=True)
lab = np.where(ink, core_lab[iy, ix], 0)
print(f"split after {it} erosions: {len(keep)} blades, ground {bg:.0f}")
assert len(keep) >= 4 and len(keep) % 4 == 0, f"expected blades in fours for four-fold symmetry, found {len(keep)}"

mask = np.isin(lab, keep)
ys, xs = np.nonzero(mask)
cx, cy = (xs.min() + xs.max()) / 2, (ys.min() + ys.max()) / 2
rmax = np.sqrt((xs - cx) ** 2 + (ys - cy) ** 2).max()
scale = args.radius / rmax


def to_box(p):
    return np.array([50 + (p[0] - cx) * scale, 50 + (p[1] - cy) * scale])


def dp(points, tol):
    """Douglas-Peucker on a closed polygon."""
    def rec(pts):
        if len(pts) < 3:
            return pts
        a, b = pts[0], pts[-1]
        ab = b - a
        L = np.hypot(*ab) or 1e-9
        d = np.abs(ab[0] * (pts[:, 1] - a[1]) - ab[1] * (pts[:, 0] - a[0])) / L
        i = int(np.argmax(d))
        if d[i] <= tol:
            return np.array([a, b])
        left, right = rec(pts[: i + 1]), rec(pts[i:])
        return np.vstack([left[:-1], right])
    far = int(np.argmax(np.hypot(*(points - points[0]).T)))
    ring = np.vstack([points[: far + 1], points[far:], points[:1]])
    one, two = rec(ring[: far + 1]), rec(ring[far:])
    out = np.vstack([one[:-1], two[:-1]])
    return out


def sharpen(P, min_edge=2.5):
    """A rounded tip shows up as a very short edge: replace it with the corner its two neighbours meet at."""
    P = [np.array(v) for v in P]
    while len(P) > 3:
        n = len(P)
        lens = [np.hypot(*(P[(i + 1) % n] - P[i])) for i in range(n)]
        i = int(np.argmin(lens))
        if lens[i] >= min_edge:
            break
        a0, a1 = P[i - 1], P[i]
        b0, b1 = P[(i + 1) % n], P[(i + 2) % n]
        da, db = a1 - a0, b1 - b0
        den = da[0] * db[1] - da[1] * db[0]
        if abs(den) < 1e-9:
            X = (a1 + b0) / 2
        else:
            t = ((b0[0] - a0[0]) * db[1] - (b0[1] - a0[1]) * db[0]) / den
            X = a0 + t * da
        j = (i + 1) % n
        P[i] = X
        del P[j]
    return np.array(P)


blades = []
for k in keep:
    yy, xx = np.nonzero(lab == k)
    # pixel corners, so the hull hugs the real edge rather than pixel centres
    pts = np.concatenate([np.stack([xx + dx, yy + dy], 1) for dx in (0, 1) for dy in (0, 1)]).astype(float)
    hull = pts[ConvexHull(pts).vertices]
    box = np.array([to_box(p) for p in hull])
    blades.append(sharpen(dp(box, args.tol)))

# four-fold: rotate every blade into the first copy of its orbit and average corresponding corners
rot = lambda p, k: np.array([[50 - (y - 50), 50 + (x - 50)] for x, y in p]) if k == 1 else rot(rot(p, 1), k - 1) if k > 1 else p
ang = lambda P: math.atan2(P[:, 1].mean() - 50, P[:, 0].mean() - 50) % (math.pi / 2)
cent = lambda P: P.mean(0)
used, orbits = set(), []
for i, b in enumerate(blades):
    if i in used:
        continue
    used.add(i)
    group = [b]
    for k in (1, 2, 3):
        target = cent(rot(b, k))
        j = min((j for j in range(len(blades)) if j not in used), key=lambda j: np.hypot(*(cent(blades[j]) - target)))
        used.add(j)
        group.append(rot(blades[j], 4 - k))  # back into b's frame
    counts = [len(g) for g in group]
    ref = min((g for g in group if counts.count(len(g)) == max(map(counts.count, counts))), key=len)
    avg = []
    for v in ref:
        near = [g[np.argmin(np.hypot(*(g - v).T))] for g in group]
        avg.append(np.mean(near, 0))
    orbits.append(np.array(avg))

polys = []
for o in orbits:
    for k in range(4):
        polys.append(rot(o, k))
# corners that blades share become one exact point, and corners on an axis sit on it (both rotation-safe)
allv = np.vstack(polys)
groups = list(range(len(allv)))
find = lambda i: i if groups[i] == i else find(groups[i])
for i in range(len(allv)):
    for j in range(i + 1, len(allv)):
        if np.hypot(*(allv[i] - allv[j])) < 1.0:
            groups[find(j)] = find(i)
snap = {}
for i in range(len(allv)):
    snap.setdefault(find(i), []).append(allv[i])
means = {k: np.mean(v, 0) for k, v in snap.items()}
out, at = [], 0
for P in polys:
    Q = np.array([means[find(at + i)] for i in range(len(P))])
    Q[np.abs(Q - 50) < 0.35] = 50
    out.append(Q)
    at += len(P)
polys = out
polys.sort(key=lambda P: (math.atan2(cent(P)[1] - 50, cent(P)[0] - 50) + math.pi / 2) % (2 * math.pi))

fmt = lambda v: f"{v:.2f}".rstrip("0").rstrip(".")
svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100" fill="currentColor">' + "".join(
    '<polygon points="' + " ".join(f"{fmt(x)},{fmt(y)}" for x, y in P) + '"/>' for P in polys
) + "</svg>\n"
Path(args.out).write_text(svg, encoding="utf-8")

# fit: rasterise the traced polygons in the PNG's frame and compare with its mask
R = Image.new("L", (w, h), 0)
d = ImageDraw.Draw(R)
for P in polys:
    d.polygon([((x - 50) / scale + cx, (y - 50) / scale + cy) for x, y in P], fill=255)
traced = np.asarray(R) > 127
iou = (traced & mask).sum() / (traced | mask).sum()
print(f"{len(polys)} polygons, corners per blade {[len(o) for o in orbits]}, IoU vs master {iou:.4f}")
print(f"wrote {args.out}")
