"""Measure render jitter and set the ratchet's noise band.

Usage: python calibrate.py <render_dir> <render_dir> [...] [--write] [--workers 6]

Each render dir holds the same <scene>.png files, rendered separately by the same front end (fresh
process each time). For every metric, at scene and at region level, this prints the largest spread
between renders of one scene (the jitter), and the smallest effect of a 20 x 20 px (10 x 10 CSS px)
wrong-colour block planted in each region of the first render (the smallest defect the band must
still catch). The band is max(3 x jitter, half that smallest effect). --write stores it in ratchet.json.
"""
import argparse
import hashlib
import sys
import tempfile
from concurrent.futures import ProcessPoolExecutor
from datetime import datetime, timezone
from pathlib import Path

import numpy as np
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent))
import score  # noqa: E402
from common import DEFAULT_WORKERS, RATCHET_PATH, below_normal_priority, load_registry, ref_dir, write_json  # noqa: E402
from check import METRICS, load_ratchet  # noqa: E402

BLOCK = 20
PLANT_SCENES = 3


def _score(args):
    cand, ref, regions, frame = args
    r = score.score_pair(cand, ref, regions, None, frame)
    return {**{k: r[k] for k in METRICS}, "regions": {n: {k: v[k] for k in METRICS} for n, v in r["regions"].items()}}


def _planted(args):
    cand, ref, regions, frame, x, y, region = args
    a = np.asarray(Image.open(cand).convert("RGB")).copy()
    a[y:y + BLOCK, x:x + BLOCK] = (255, 0, 140)
    with tempfile.TemporaryDirectory() as d:
        p = Path(d) / "c.png"
        Image.fromarray(a).save(p, compress_level=1)
        r = score.score_pair(p, ref, regions, None, frame)
    return region, {k: r[k] for k in METRICS}, {k: r["regions"][region][k] for k in METRICS} if region in r["regions"] else None


def worse_by(metric, base, now):
    return now - base if metric == "pct_diff" else base - now


def resolution(metric):
    return 0.0001 if metric == "pct_diff" else 0.00001


def main(argv=None):
    ap = argparse.ArgumentParser(description="Measure jitter between renders and set the noise band.")
    ap.add_argument("render_dirs", nargs="+")
    ap.add_argument("--write", action="store_true")
    ap.add_argument("--workers", type=int, default=DEFAULT_WORKERS)
    ap.add_argument("--ratchet", default=str(RATCHET_PATH))
    ap.add_argument("--note", default="", help="what rendered these (stored with the band)")
    args = ap.parse_args(argv)
    if len(args.render_dirs) < 2:
        print("usage: give at least two render dirs of the same scenes")
        return 2
    below_normal_priority()
    reg = load_registry()
    by_id = {s["id"]: s for s in reg["scenes"]}
    root = ref_dir()
    dirs = [Path(d) for d in args.render_dirs]
    common = sorted(set.intersection(*[{p.stem for p in d.glob("*.png")} for d in dirs]) & set(by_id))
    if not common:
        print("usage: the render dirs share no <scene>.png")
        return 2
    frame = {sid: {"interior": by_id[sid]["interior"], "mask": by_id[sid]["mask"]} for sid in common}
    jobs = [(str(d / f"{sid}.png"), str(root / by_id[sid]["file"]), by_id[sid]["regions"], frame[sid]) for sid in common for d in dirs]
    plants = []
    for sid in common[:PLANT_SCENES]:
        s = by_id[sid]
        spots = [(r["x"] + r["w"] // 2, r["y"] + r["h"] // 2, r["name"]) for r in s["regions"]]
        spots = spots or [(s["width"] // 2, s["height"] // 2, score.OTHER)]
        for x, y, name in spots:
            plants.append((str(dirs[0] / f"{sid}.png"), str(root / s["file"]), s["regions"], frame[sid], x - BLOCK // 2, y - BLOCK // 2, name))
    with ProcessPoolExecutor(max_workers=args.workers, initializer=below_normal_priority) as ex:
        scored = list(ex.map(_score, jobs))
        planted = list(ex.map(_planted, plants))
        base = {sid: scored[i * len(dirs)] for i, sid in enumerate(common)}

    jitter = {"scene": dict.fromkeys(METRICS, 0.0), "region": dict.fromkeys(METRICS, 0.0)}
    identical = 0
    for i, sid in enumerate(common):
        runs = scored[i * len(dirs):(i + 1) * len(dirs)]
        shas = {hashlib.sha256(Path(d / f"{sid}.png").read_bytes()).hexdigest() for d in dirs}
        identical += len(shas) == 1
        for m in METRICS:
            vals = [r[m] for r in runs]
            jitter["scene"][m] = round(max(jitter["scene"][m], max(vals) - min(vals)), 6)
            for name in runs[0]["regions"]:
                vals = [r["regions"][name][m] for r in runs if name in r["regions"]]
                jitter["region"][m] = round(max(jitter["region"][m], max(vals) - min(vals)), 6)

    effect = {"scene": dict.fromkeys(METRICS, None), "region": dict.fromkeys(METRICS, None)}
    for (cand, ref, regions, _f, x, y, name), (_, sc, rg) in zip(plants, planted):
        sid = Path(cand).stem
        for m in METRICS:
            for level, now, was in (("scene", sc[m], base[sid][m]), ("region", rg and rg[m], base[sid]["regions"].get(name, {}).get(m))):
                if now is None or was is None:
                    continue
                w = worse_by(m, was, now)
                if w > 0 and (effect[level][m] is None or w < effect[level][m]):
                    effect[level][m] = round(w, 6)

    band = {}
    for level in ("scene", "region"):
        band[level] = {}
        for m in METRICS:
            floor = 0.5 * effect[level][m] if effect[level][m] else resolution(m)
            step = resolution(m)
            value = max(3 * jitter[level][m], floor)
            band[level][m] = round(max(step, np.floor(value / step) * step), 6)

    print(f"{len(common)} scenes x {len(dirs)} renders; {identical} of {len(common)} scenes byte-identical across renders")
    print(f"{'level':7} {'metric':9} {'jitter':>10} {'block effect':>13} {'band':>9}")
    for level in ("scene", "region"):
        for m in METRICS:
            eff = effect[level][m]
            print(f"{level:7} {m:9} {jitter[level][m]:10.5f} {eff if eff is not None else float('nan'):13.5f} {band[level][m]:9.5f}")
    if args.write:
        rat = load_ratchet(args.ratchet)
        rat["noise_band"] = {
            **band,
            "calibration": {
                "measured": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
                "renders": [d.as_posix() for d in dirs],
                "note": args.note,
                "scenes": common,
                "byte_identical_scenes": identical,
                "max_jitter": jitter,
                "smallest_block_effect": effect,
                "rule": "band = max(3 x max jitter, half the smallest effect of a 20 x 20 px wrong-colour block)",
            },
        }
        write_json(args.ratchet, rat)
        print(f"wrote noise band to {args.ratchet}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
