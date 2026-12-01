"""Derive scenes.json from the reference folder. Never edit scenes.json by hand: rerun this.

Usage: python build_scenes.py [--ref-dir DIR] [--check] [--workers N]

One scene per PNG. File names are <folder>/<id>-<name>[-win][-dark].png. The page id is the
numeric id (102, 113b) unless two pages share it (112), then it is <id>-<name>. The scene id is
the page id plus -win and -dark as the file has them: 102, 102-dark, 102-win, 102-win-dark.

Regions are measured from each PNG (device px, x y w h), drawn in list order (a later region wins
where two overlap); pixels in no region are reported as `other` (the desktop around the window,
or the whole page when no app shell was found):
  content      the main column under the page header
  sidebar      the left column under the title bar strip
  page_header  the main column's top strip, down to its hairline
  titlebar     the sidebar column's top strip (traffic lights, search) and, on Windows chrome,
               the three window buttons at the right end of the header strip
  composer     the bordered box at the bottom of the main column (pill, tray, queue row)
The real app fills the OS window and draws no fake frame, so each scene also has `interior` (the window
inside its 1 px border, the area that is scored) and `mask` (rounded corners, the macOS traffic lights, the
Windows buttons: drawn by the OS, so they never count).
--check exits 1 when scenes.json differs from what the folder gives now.
"""
import argparse
import hashlib
import re
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import DEFAULT_WORKERS, SCALE, SCENES_PATH, below_normal_priority, ref_dir, write_json  # noqa: E402

NAME_RE = re.compile(r"^(?P<num>\d+[a-z]?)-(?P<slug>.+?)(?P<win>-win)?(?P<dark>-dark)?$")
BORDER = 24  # window border step against the desktop backdrop (light: 220 to 143, dark: 26 to 45)
HAIR = 4  # hairline step (light: 247 to 227, dark: 15 to 32)


def parse_name(stem):
    m = NAME_RE.match(stem)
    if not m:
        raise ValueError(f"unexpected reference file name: {stem}.png")
    return m.group("num"), m.group("slug"), bool(m.group("win")), bool(m.group("dark"))


def list_pngs(root):
    return sorted(p.relative_to(root).as_posix() for p in Path(root).glob("*/*.png"))


def coverage(registry, root):
    """What a registry gets wrong about a reference folder: PNGs it lacks, entries with no PNG, repeated ids."""
    from collections import Counter

    on_disk = set(list_pngs(root))
    listed = [s["file"] for s in registry["scenes"]]
    ids = Counter(s["id"] for s in registry["scenes"])
    return {
        "unlisted": sorted(on_disk - set(listed)),
        "gone": sorted(set(listed) - on_disk),
        "dupe_ids": sorted(i for i, n in ids.items() if n > 1),
    }


def _hd(a):
    """|a[:, x] - a[:, x-1]|, max over channels; column 0 is 0."""
    d = np.zeros(a.shape[:2], np.int16)
    d[:, 1:] = np.abs(a[:, 1:] - a[:, :-1]).max(axis=2)
    return d


def _vd(a):
    d = np.zeros(a.shape[:2], np.int16)
    d[1:, :] = np.abs(a[1:, :] - a[:-1, :]).max(axis=2)
    return d


def find_window(a):
    h, w = a.shape[:2]
    lefts, rights = [], []
    for fy in (0.3, 0.5, 0.7):
        row = a[int(h * fy)]
        d = np.abs(row[1:] - row[:-1]).max(axis=1)
        hits = np.flatnonzero(d[:200] > BORDER)
        lefts.append(int(hits[0]) + 1 if hits.size else -1)
        hits = np.flatnonzero(d[w - 201:] > BORDER)
        rights.append(w - 201 + int(hits[-1]) + 1 if hits.size else -1)
    col = a[:, int(w * 0.6)]
    d = np.abs(col[1:] - col[:-1]).max(axis=1)
    top_hits = np.flatnonzero(d[:200] > BORDER)
    bot_hits = np.flatnonzero(d[h - 201:] > BORDER)
    if -1 in lefts or -1 in rights or not top_hits.size or not bot_hits.size:
        return None
    if max(lefts) - min(lefts) > 2 or max(rights) - min(rights) > 2:
        return None
    left, right = min(lefts), max(rights)  # the border column belongs to the window
    top = int(top_hits[0]) + 1
    bottom = h - 201 + int(bot_hits[-1]) + 1
    return left, top, right, bottom


def find_sidebar(a, win):
    left, top, right, bottom = win
    sub = a[top + 150:bottom - 60]
    d = _hd(sub)
    x0, x1 = left + 150, min(left + 1200, right - 150)
    frac = (d[:, x0:x1] > HAIR).mean(axis=0)
    hits = np.flatnonzero(frac >= 0.5)
    if not hits.size:
        return None
    enter = x0 + int(hits[0])
    near = [x0 + int(i) for i in hits if 0 < x0 + int(i) - enter <= 4]
    return near[-1] if near else enter + 2  # first column of the main area


def find_header(a, win, main_left):
    left, top, right, bottom = win
    x0 = (main_left if main_left else left) + 20
    sub = a[top + 40:top + 300, x0:right - 20]
    d = _vd(sub)
    frac = (d > HAIR).mean(axis=1)
    hits = np.flatnonzero(frac >= 0.6)
    if not hits.size:
        return None
    enter = int(hits[0])
    near = [int(i) for i in hits if 0 < int(i) - enter <= 4]
    return top + 40 + (near[-1] if near else enter + 2)  # first row under the hairline


def win_buttons(a, main_left, top, header_end, right):
    """Left edge of the minimise, maximise, close zone at the right end of the header strip."""
    strip = a[top + 4:header_end - 4, main_left:right - 8]
    bg = np.median(strip.reshape(-1, 3), axis=0)
    ink = (np.abs(strip - bg).max(axis=2) > 30).any(axis=0)
    xs = np.flatnonzero(ink)
    if xs.size < 3:
        return None
    groups = np.split(xs, np.flatnonzero(np.diff(xs) > 16) + 1)
    if len(groups) < 3:
        return None
    centres = [(g[0] + g[-1]) / 2 for g in groups[-3:]]
    p1, p2 = centres[1] - centres[0], centres[2] - centres[1]
    if not (60 <= p1 <= 140 and abs(p1 - p2) <= 6):
        return None
    return main_left + int(round(centres[0] - (p1 + p2) / 4))


def _long_runs(mask_row, min_len, gap=4):
    xs = np.flatnonzero(mask_row)
    if xs.size < min_len:
        return None
    segs = np.split(xs, np.flatnonzero(np.diff(xs) > gap) + 1)
    best = max(segs, key=lambda s: s[-1] - s[0])
    if best[-1] - best[0] + 1 < min_len:
        return None
    return int(best[0]), int(best[-1]) + 1


def _edges(a, x0, x1, y0, y1, min_len=500):
    """Long horizontal edges in a[y0:y1, x0:x1]: (y, start, end), a 2 px hairline counted once."""
    d = _vd(a[y0:y1, x0:x1]) > 5
    out = []
    for y in range(1, d.shape[0]):
        r = _long_runs(d[y], min_len)
        if not r:
            continue
        if out and y0 + y - out[-1][0] <= 3:
            continue
        out.append((y0 + y, x0 + r[0], x0 + r[1]))
    return out


def _send_button(a, t, b, e):
    """A filled disc 22 to 42 CSS px across at the right end of the box between rows t and b."""
    box = a[t + 6:b - 5, max(0, e - 170):e + 40]
    if box.size == 0:
        return False
    fill = np.median(box.reshape(-1, 3), axis=0)
    m = np.abs(box - fill).max(axis=2) > 60
    cols = np.flatnonzero(m.sum(axis=0) >= 6)
    if not cols.size:
        return False
    for g in np.split(cols, np.flatnonzero(np.diff(cols) > 2) + 1):
        sub = m[:, g[0]:g[-1] + 1]
        rows = np.flatnonzero(sub.sum(axis=1) >= 6)
        if not rows.size:
            continue
        w, h = g[-1] - g[0] + 1, rows[-1] - rows[0] + 1
        fillr = sub[rows[0]:rows[-1] + 1].mean()
        if 44 <= w <= 84 and 44 <= h <= 84 and abs(w - h) <= 10 and fillr >= 0.55:
            return True
    return False


def _border(a, y, x_out, x_in):
    """First column from x_out towards x_in where the row steps (a box's side border), or None."""
    row = a[y]
    step = 1 if x_in > x_out else -1
    for x in range(x_out, x_in, step):
        if np.abs(row[x] - row[x - step]).max() > 5:
            return x
    return None


def find_composer(a, main_left, right, header_end, bottom):
    """The lowest box with a send button, plus a tray stacked on it (a box with both side borders)."""
    edges = _edges(a, main_left, right - 8, header_end + 4, bottom - 2)
    for i in range(len(edges) - 1, 0, -1):
        by, bs, be = edges[i]
        ty, ts, te = edges[i - 1]
        overlap = min(be, te) - max(bs, ts)
        if not (60 <= by - ty <= 260 and overlap >= 0.8 * min(be - bs, te - ts)):
            continue
        if not _send_button(a, ty, by, max(be, te)):
            continue
        s, e, top_y = min(bs, ts), max(be, te), ty
        for ry, rs, re_ in reversed(edges[:i - 1]):
            if top_y - ry > 200 or rs < s - 6 or re_ > e + 6:
                break
            ym = (ry + top_y) // 2
            lb = _border(a, ym, rs - 48, rs + 4)
            rb = _border(a, ym, re_ + 48, re_ - 4)
            if lb is None or rb is None:
                break
            top_y = ry
        ym = (ty + by) // 2
        lb = _border(a, ym, max(main_left + 1, s - 80), s)
        rb = _border(a, ym, min(right - 2, e + 80), e)
        x = lb if lb is not None else s
        x2 = rb + 1 if rb is not None else e
        return x, top_y - 2, x2 - x, by + 3 - (top_y - 2)
    return None


def measure_regions(a, chrome):
    a = a.astype(np.int16)
    win = find_window(a)
    if not win:
        return None, []
    left, top, right, bottom = win
    main_left = find_sidebar(a, win)
    header_end = find_header(a, win, main_left)
    regions = []

    def add(name, x, y, x2, y2):
        if x2 > x and y2 > y:
            regions.append({"name": name, "x": int(x), "y": int(y), "w": int(x2 - x), "h": int(y2 - y)})

    col_left = main_left if main_left else left
    add("content", col_left, header_end or top, right, bottom)
    if main_left:
        add("sidebar", left, header_end or top, main_left, bottom)
    if header_end:
        add("page_header", col_left, top, right, header_end)
        if main_left:
            add("titlebar", left, top, main_left, header_end)
        if chrome == "win":
            zl = win_buttons(a, col_left, top, header_end, right)
            if zl:
                add("titlebar", zl, top, right, header_end)
    comp = find_composer(a, col_left, right, header_end or top, bottom)
    if comp:
        x, y, w, h = comp
        add("composer", x, y, x + w, y + h)
    return [left, top, right - left, bottom - top], regions


def measure_frame(a, window):
    """The window interior (inside the 1 px border) and the parts of it the real app never draws:
    the four rounded corners (the desktop shows through) and the macOS traffic lights."""
    if not window:
        return None, []
    a = a.astype(np.int16)
    left, top, w, h = window
    right, bottom = left + w, top + h
    ix, iy, iw, ih = left + 1, top + 1, w - 2, h - 2
    row = a[top, left:left + 80]
    steps = np.flatnonzero(np.abs(row - row[0]).max(axis=1) > BORDER)
    r = int(steps[0]) if steps.size else 0
    mask = []
    if r:
        for x, y in ((ix, iy), (right - 1 - r, iy), (ix, bottom - 1 - r), (right - 1 - r, bottom - 1 - r)):
            mask.append({"name": "corner", "x": x, "y": y, "w": r, "h": r})
    zone = a[iy:iy + 120, ix:ix + 300]
    sat = (zone.max(axis=2) - zone.min(axis=2)) > 80
    ys, xs = np.nonzero(sat)
    if ys.size:
        x0, y0 = max(ix, ix + int(xs.min()) - 8), max(iy, iy + int(ys.min()) - 8)
        mask.append({"name": "traffic_lights", "x": x0, "y": y0, "w": ix + int(xs.max()) + 9 - x0, "h": iy + int(ys.max()) + 9 - y0})
    return [ix, iy, iw, ih], mask


def window_buttons_mask(scene):
    """On Windows chrome the OS draws minimise, maximise and close: mask the measured button zone."""
    return [{"name": "window_buttons", **{k: g[k] for k in "xywh"}} for g in _buttons(scene)] if scene["chrome"] == "win" else []


def describe(args):
    root, rel = args
    path = Path(root) / rel
    data = path.read_bytes()
    folder, fname = rel.split("/")
    num, slug, win, dark = parse_name(fname[:-4])
    im = Image.open(path).convert("RGB")
    chrome = "win" if win else "mac"
    a = np.asarray(im)
    window, regions = measure_regions(a, chrome)
    interior, mask = measure_frame(a, window)
    return {
        "num": num,
        "slug": slug,
        "folder": folder,
        "file": rel,
        "theme": "dark" if dark else "light",
        "chrome": chrome,
        "width": im.width,
        "height": im.height,
        "sha256": hashlib.sha256(data).hexdigest()[:16],
        "window": window,
        "interior": interior,
        "mask": mask,
        "regions": regions,
    }


def _buttons(r):
    return [g for g in r["regions"] if g["name"] == "titlebar" and r["window"] and g["x"] > r["window"][0] + 600]


def borrow_window_buttons(rows):
    """Where the minimise, maximise, close glyphs touch other header controls (201-win), take the zone
    from a Windows scene with the same window and header, and say which one in `from`."""
    donors = {}
    for r in rows:
        for g in _buttons(r) if r["chrome"] == "win" else []:
            donors.setdefault((tuple(r["window"]), g["y"], g["h"]), (g, r["file"]))
    for r in rows:
        if r["chrome"] != "win" or _buttons(r):
            continue
        head = [g for g in r["regions"] if g["name"] == "page_header"]
        if not head or not r["window"]:
            continue
        hit = donors.get((tuple(r["window"]), head[0]["y"], head[0]["h"]))
        if hit:
            g, src = hit
            at = max(i for i, x in enumerate(r["regions"]) if x["name"] in ("page_header", "titlebar")) + 1
            r["regions"].insert(at, {**g, "from": src})


def build(root, workers=DEFAULT_WORKERS):
    rels = list_pngs(root)
    with ProcessPoolExecutor(max_workers=workers, initializer=below_normal_priority) as ex:
        rows = list(ex.map(describe, [(str(root), r) for r in rels]))
    borrow_window_buttons(rows)
    for r in rows:
        r["mask"] += window_buttons_mask(r)
    pages = {}
    for r in rows:
        pages.setdefault(r["num"], set()).add(r["slug"])
    scenes = []
    for r in rows:
        page = r["num"] if len(pages[r["num"]]) == 1 else f"{r['num']}-{r['slug']}"
        sid = page + ("-win" if r["chrome"] == "win" else "") + ("-dark" if r["theme"] == "dark" else "")
        scenes.append({"id": sid, "page": page, "name": r.pop("slug"), **{k: v for k, v in r.items() if k != "num"}})
    scenes.sort(key=lambda s: (s["folder"], s["page"], s["chrome"], s["theme"]))
    return {
        "version": 1,
        "generated_by": "tools/fidelity/build_scenes.py",
        "reference_dir": Path(root).as_posix(),
        "scale": SCALE,
        "count": len(scenes),
        "region_order": "drawn in list order, a later region wins; pixels in no region are `other`",
        "frame": "scores cover `interior` (the window inside its 1 px border); `mask` rects (corners, traffic lights, "
                 "window buttons) are what the OS draws, taken from the reference so they never count",
        "scenes": scenes,
    }


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--ref-dir")
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--workers", type=int, default=DEFAULT_WORKERS)
    ap.add_argument("--out", default=str(SCENES_PATH))
    args = ap.parse_args()
    below_normal_priority()
    reg = build(ref_dir(args.ref_dir), args.workers)
    if args.check:
        current = Path(args.out).read_text(encoding="utf-8") if Path(args.out).exists() else ""
        import json

        fresh = json.dumps(reg, indent=1, ensure_ascii=True) + "\n"
        if current.replace("\r\n", "\n") != fresh:
            print(f"STALE {args.out}: rerun build_scenes.py")
            return 1
        print(f"OK {args.out} matches {reg['count']} reference PNGs")
        return 0
    write_json(args.out, reg)
    with_shell = sum(1 for s in reg["scenes"] if s["regions"])
    print(f"wrote {args.out}: {reg['count']} scenes, {with_shell} with measured shell regions")
    return 0


if __name__ == "__main__":
    sys.exit(main())
