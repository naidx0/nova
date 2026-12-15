#!/usr/bin/env python3
"""Draw the ten Pilot silhouettes with one system, and write them into src/app18.js between the BOTS markers.

    python src/pilot_shapes18.py          # Round 18's BOTS in src/app18.js
    python src/pilot_shapes18.py --kit    # the kit's soft presets in native/kit/src/marks/bot_avatar.rs

The kit's own outlines (circle, squircle, hexagon, octagon, diamond, burst in src/base17.html) are 180 point polylines
of about 5,800 square units on the 100 grid. The four new ones (capsule, prism, chevron, lozenge) are drawn the same way:
a polygon with one corner radius, resampled to 180 even points, scaled to the same area and centred. Every eye follows
one rule: 13 units each side of the centre line, at the middle of the material there, radius 5.5.

With --kit it writes the kit's catalog instead (docs/design/v2/PILOT-MARKS.md sections 3 and 4): each preset is its
polygon on the 100 grid with every corner filleted at its radius, 16 steps a corner (the same fillet as
`nova_kit::marks::bot_avatar::soften`), scaled so its long side spans 8..92 (section 10), and open-bot-avatar's pill
eyes at scale 1.3, 22 apart, at the preset's eye height under the same scale.
"""
import json
import math
import re
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASE = (HERE / "base17.html").read_text(encoding="utf-8")
i = BASE.index("SHAPES=") + len("SHAPES=")
KIT_BASE, _ = json.JSONDecoder().raw_decode(BASE[i:])
N, AREA, RADIUS, EYE_DX, EYE_R = 180, 5800.0, 9.0, 13.0, 5.5


def parse(d):
    return [tuple(map(float, p.split())) for p in re.findall(r"[ML]([\d.\-]+ [\d.\-]+)", d)]


def area(pts):
    return abs(sum(x1 * y2 - x2 * y1 for (x1, y1), (x2, y2) in zip(pts, pts[1:] + pts[:1]))) / 2


def resample(pts, n=N):
    seg = [math.dist(a, b) for a, b in zip(pts, pts[1:] + pts[:1])]
    total, out, at, k, acc = sum(seg), [], 0.0, 0, 0.0
    for j in range(n):
        want = total * j / n
        while acc + seg[k] < want:
            acc += seg[k]
            k += 1
        t = (want - acc) / seg[k] if seg[k] else 0
        a, b = pts[k], pts[(k + 1) % len(pts)]
        out.append((a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t))
    return out


def rounded(poly, r=RADIUS, steps=24):
    """Fillet every corner of a simple polygon with radius r, as a dense polyline."""
    out, n = [], len(poly)
    for j in range(n):
        p0, p1, p2 = poly[j - 1], poly[j], poly[(j + 1) % n]
        v1 = (p0[0] - p1[0], p0[1] - p1[1]); v2 = (p2[0] - p1[0], p2[1] - p1[1])
        l1, l2 = math.hypot(*v1), math.hypot(*v2)
        u1, u2 = (v1[0] / l1, v1[1] / l1), (v2[0] / l2, v2[1] / l2)
        ang = math.acos(max(-1, min(1, u1[0] * u2[0] + u1[1] * u2[1])))
        t = min(r / math.tan(ang / 2), l1 / 2.2, l2 / 2.2); rr = t * math.tan(ang / 2)
        a, b = (p1[0] + u1[0] * t, p1[1] + u1[1] * t), (p1[0] + u2[0] * t, p1[1] + u2[1] * t)
        bis = (u1[0] + u2[0], u1[1] + u2[1]); bl = math.hypot(*bis); dc = rr / math.sin(ang / 2)
        c = (p1[0] + bis[0] / bl * dc, p1[1] + bis[1] / bl * dc)
        sa, sb = math.atan2(a[1] - c[1], a[0] - c[0]), math.atan2(b[1] - c[1], b[0] - c[0])
        d = (sb - sa + math.pi) % (2 * math.pi) - math.pi
        out += [(c[0] + rr * math.cos(sa + d * s / steps), c[1] + rr * math.sin(sa + d * s / steps)) for s in range(steps + 1)]
    return out


def stadium(w, h, steps=60):
    r = h / 2; cx = (100 - w) / 2 + r; out = []
    out += [(cx + (w - 2 * r) + r * math.cos(-math.pi / 2 + math.pi * s / steps), 50 + r * math.sin(-math.pi / 2 + math.pi * s / steps)) for s in range(steps + 1)]
    out += [(cx + r * math.cos(math.pi / 2 + math.pi * s / steps), 50 + r * math.sin(math.pi / 2 + math.pi * s / steps)) for s in range(steps + 1)]
    return out


def fit(pts):
    """Scale to the kit's area about the centroid, then centre the bounding box on 50, 50."""
    cx = sum(p[0] for p in pts) / len(pts); cy = sum(p[1] for p in pts) / len(pts); k = math.sqrt(AREA / area(pts))
    pts = [(cx + (x - cx) * k, cy + (y - cy) * k) for x, y in pts]
    xs, ys = [p[0] for p in pts], [p[1] for p in pts]; dx, dy = 50 - (min(xs) + max(xs)) / 2, 50 - (min(ys) + max(ys)) / 2
    return [(x + dx, y + dy) for x, y in pts]


def span(pts, x):
    ys = []
    for (x1, y1), (x2, y2) in zip(pts, pts[1:] + pts[:1]):
        if (x1 - x) * (x2 - x) <= 0 and x1 != x2:
            ys.append(y1 + (y2 - y1) * (x - x1) / (x2 - x1))
    ys.sort()
    return ys[0], ys[1]


def eyes(pts):
    y = sum(sum(span(pts, 50 + s * EYE_DX)) / 2 for s in (-1, 1)) / 2
    return [[round(50 - EYE_DX, 2), round(y, 2), EYE_R], [round(50 + EYE_DX, 2), round(y, 2), EYE_R]]


KIT_RADIUS_STEPS = 16


def ring(n, r, cx, cy, start_deg):
    return [(cx + r * math.cos(math.radians(start_deg + 360 * k / n)), cy + r * math.sin(math.radians(start_deg + 360 * k / n))) for k in range(n)]


def circle(cx, cy, r, n=72):
    return [(cx + r * math.cos(2 * math.pi * k / n), cy + r * math.sin(2 * math.pi * k / n)) for k in range(n)]


def kit_stadium(x0, x1, y0, y1, steps=32):
    r = (y1 - y0) / 2; cy = (y0 + y1) / 2; out = []
    out += [(x1 - r + r * math.cos(-math.pi / 2 + math.pi * s / steps), cy + r * math.sin(-math.pi / 2 + math.pi * s / steps)) for s in range(steps + 1)]
    out += [(x0 + r + r * math.cos(math.pi / 2 + math.pi * s / steps), cy + r * math.sin(math.pi / 2 + math.pi * s / steps)) for s in range(steps + 1)]
    return out


def star(points, outer, inner):
    return [(50 + (outer if k % 2 == 0 else inner) * math.cos(math.radians(-90 + 180 * k / points)),
             50 + (outer if k % 2 == 0 else inner) * math.sin(math.radians(-90 + 180 * k / points))) for k in range(2 * points)]


# docs/design/v2/PILOT-MARKS.md, sections 3 and 4: the kit's soft presets on the 100 grid, in the order the kit offers them
# (a stored id keeps its place, so a Pilot with no stored body keeps its seed's shape). (id, name, outline, eye y), where
# an outline is a polygon filleted at the section 4 radius, or a shape with no corners.
KIT = [
    ("orb", "Orb", circle(50, 50, 42), 50),
    ("block", "Block", rounded([(10, 10), (90, 10), (90, 90), (10, 90)], 18, KIT_RADIUS_STEPS), 50),
    ("diamond", "Diamond", rounded([(50, 8), (92, 50), (50, 92), (8, 50)], 12, KIT_RADIUS_STEPS), 50),
    ("hexagon", "Hexagon", rounded(ring(6, 42, 50, 50, -90), 10, KIT_RADIUS_STEPS), 50),
    ("octagon", "Octagon", rounded(ring(8, 42 / math.cos(math.radians(22.5)), 50, 50, 22.5), 9, KIT_RADIUS_STEPS), 50),
    ("capsule", "Capsule", kit_stadium(8, 92, 26, 74), 50),
    ("pentagon", "Pentagon", rounded(ring(5, 44.2, 50, 54.2, -90), 12, KIT_RADIUS_STEPS), 56),
    ("prism", "Triangle", rounded([(50, 10), (92, 84), (8, 84)], 14, KIT_RADIUS_STEPS), 60),
    ("chevron", "Shield", rounded([(10, 10), (90, 10), (90, 56), (50, 90), (10, 56)], 10, KIT_RADIUS_STEPS), 40),
    ("lozenge", "Lozenge", rounded([(50, 8), (86, 34), (86, 66), (50, 92), (14, 66), (14, 34)], 10, KIT_RADIUS_STEPS), 50),
]
# The retired 16 point star: drawable for stored rows, every point filleted at 4 so it reads as a cog, never offered.
KIT_COG = ("burst", "Cog", rounded(star(16, 42, 35), 4, KIT_RADIUS_STEPS), 50)
# open-bot-avatar's pill eyes at scale 1.3, 22 apart: (x, y, r) with r = 2 x scale, the pill 2r wide and 5.5r tall.
KIT_EYE_DX, KIT_EYE_R = 11.0, 2.6


def band(pts, lo=8.0, hi=92.0):
    """Scale about the box's centre until the long side spans lo..hi, centred on 50 50 (PILOT-MARKS.md section 10: a
    softened triangle is 60 across, the block and shield 80). Returns the points and the map it applies to a height."""
    xs, ys = [p[0] for p in pts], [p[1] for p in pts]
    k = (hi - lo) / max(max(xs) - min(xs), max(ys) - min(ys))
    cx, cy = (min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2
    return [(50 + (x - cx) * k, 50 + (y - cy) * k) for x, y in pts], lambda y: 50 + (y - cy) * k


def kit_entry(k, name, pts, eye_y):
    pts, at = band(pts)
    eye_y = at(eye_y)
    d = "M" + " L".join(f"{x:.2f} {y:.2f}" for x, y in pts) + " Z"
    eyes = f"[({50 - KIT_EYE_DX:.1f}, {eye_y:.2f}, {KIT_EYE_R}), ({50 + KIT_EYE_DX:.1f}, {eye_y:.2f}, {KIT_EYE_R})]"
    return f'BotAvatar {{\n        id: "{k}",\n        name: "{name}",\n        body_path: "{d}",\n        eyes: {eyes},\n    }}'


def write_kit():
    """Write the kit's catalog into native/kit/src/marks/bot_avatar.rs between its markers."""
    rs = HERE.parents[3] / "native" / "kit" / "src" / "marks" / "bot_avatar.rs"
    s = rs.read_text(encoding="utf-8")
    cat = "pub const BOT_AVATARS: &[BotAvatar] = &[\n"
    a = s.index(cat) + len(cat)
    b = s.index("];\n", a)
    s = s[:a] + "".join(f"    {kit_entry(*e)},\n" for e in KIT) + s[b:]
    cog = "pub const COG: BotAvatar = "
    a = s.index(cog) + len(cog)
    b = s.index(";\n", a)
    s = s[:a] + kit_entry(*KIT_COG).replace("\n    ", "\n") + s[b:]
    rs.write_bytes(s.encode("utf-8"))
    for k, _, pts, _ in KIT + [KIT_COG]:
        pts = band(pts)[0]
        xs, ys = [p[0] for p in pts], [p[1] for p in pts]
        print(f"{k:8} area {area(pts):6.0f}  x {min(xs):.1f}..{max(xs):.1f}  y {min(ys):.1f}..{max(ys):.1f}")


def write_app18():
    shapes = {
        "orb": parse(KIT_BASE["circle"]["d"]),
        "block": parse(KIT_BASE["squircle"]["d"]),
        "diamond": parse(KIT_BASE["diamond"]["d"]),
        "hexagon": parse(KIT_BASE["hexagon"]["d"]),
        "octagon": parse(KIT_BASE["octagon"]["d"]),
        "capsule": fit(resample(stadium(100, 60))),
        "burst": parse(KIT_BASE["burst"]["d"]),
        "prism": fit(resample(rounded([(50, 4), (96, 86), (4, 86)], 12))),
        "chevron": fit(resample(rounded([(50, 8), (95, 44), (95, 86), (50, 58), (5, 86), (5, 44)], 8))),
        "lozenge": fit(resample(rounded([(50, 16), (97, 50), (50, 84), (3, 50)], 10))),
    }
    names = {k: k[0].upper() + k[1:] for k in shapes}
    body = "".join(
        f"  {k}: ['{names[k]}', '{'M' + 'L'.join(f'{x:.2f} {y:.2f}' for x, y in pts) + 'Z'}', {json.dumps(eyes(pts))}],\n"
        for k, pts in shapes.items()
    )
    app = HERE / "app18.js"
    s = app.read_text(encoding="utf-8")
    a, b = s.index("const BOTS = {\n") + len("const BOTS = {\n"), s.index("};\n", s.index("const BOTS = {\n"))
    s = s[:a] + body + s[b:]
    app.write_bytes(s.encode("utf-8"))
    for k, pts in shapes.items():
        print(f"{k:8} area {area(pts):6.0f}  eyes y {eyes(pts)[0][1]}")


if __name__ == "__main__":
    if "--kit" in sys.argv[1:]:
        write_kit()
    else:
        write_app18()
