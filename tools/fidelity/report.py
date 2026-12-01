"""Summarise scoring runs: a markdown report (worst first, per-region numbers) and a phone-sized contact
sheet (reference | candidate | heatmap) for the worst scenes.

Usage: python report.py <run_dir> [...] [--out DIR] [--worst 8] [--ratchet tools/fidelity/ratchet.json]
Writes <out>/report.md and <out>/contact-sheet.png (1080 px wide). Default out: the first run dir.
"""
import argparse
import json
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import RATCHET_PATH, below_normal_priority, load_registry, read_jsonl, ref_dir  # noqa: E402

SHEET_W = 1080
MARGIN = 12
GAP = 6
THUMB_W = (SHEET_W - 2 * MARGIN - 2 * GAP) // 3


def load_runs(paths):
    """Score lines (a later run wins) with the run dir and the candidate dir each came from."""
    rows = {}
    for p in map(Path, paths):
        for f in [p] if p.is_file() else sorted(p.glob("**/scores.jsonl")):
            run = json.loads((f.parent / "run.json").read_text(encoding="utf-8")) if (f.parent / "run.json").exists() else {}
            for ln in read_jsonl(f):
                rows[ln["scene"]] = (ln, f.parent, run)
    if not rows:
        raise FileNotFoundError(f"no scores.jsonl under {', '.join(map(str, paths))}")
    return rows


def worst_region(ln):
    regs = [(v["pct_diff"], n) for n, v in ln["regions"].items() if n != "other"] or [(v["pct_diff"], n) for n, v in ln["regions"].items()]
    pct, name = max(regs)
    return f"{name} {pct:.2f}%"


def markdown(rows, order, best, worst_n, missing):
    ok = sorted((r for r in rows.values() if r[0]["status"] == "ok"), key=lambda r: (-r[0]["pct_diff"], r[0]["edge_f1"]))
    errors = [r[0] for r in rows.values() if r[0]["status"] != "ok"]
    out = ["# Fidelity report", ""]
    out.append(f"{len(ok)} scenes scored, {len(errors)} could not be scored, {len(missing)} not rendered. "
               "Worst first by pct_diff (% of pixels that differ visibly); ssim and edge_f1 are 1.0 when perfect. "
               "best: the ratchet's recorded pct_diff.")
    out += ["", "| scene | pct_diff | best | ssim | edge_f1 | worst region | top hotspot (x y w h, device px) |", "|---|---:|---:|---:|---:|---|---|"]
    for ln, _, _ in ok:
        b = best.get(ln["scene"], {}).get("pct_diff")
        hs = ln["hotspots"][0] if ln["hotspots"] else None
        spot = f"{hs['region']} {hs['x']} {hs['y']} {hs['w']} {hs['h']}" if hs else "none"
        out.append(f"| {ln['scene']} | {ln['pct_diff']:.4f} | {'-' if b is None else f'{b:.4f}'} | {ln['ssim']:.5f} | "
                   f"{ln['edge_f1']:.5f} | {worst_region(ln)} | {spot} |")
    out += ["", f"## Regions of the worst {min(worst_n, len(ok))}", ""]
    for ln, _, _ in ok[:worst_n]:
        out += [f"### {ln['scene']}", "", "| region | pct_diff | ssim | edge_f1 | px |", "|---|---:|---:|---:|---:|"]
        for name, v in sorted(ln["regions"].items(), key=lambda kv: -kv[1]["pct_diff"]):
            out.append(f"| {name} | {v['pct_diff']:.4f} | {v['ssim']:.5f} | {v['edge_f1']:.5f} | {v['px']} |")
        out.append("")
    if errors:
        out += ["## Could not be scored", ""] + [f"- {e['scene']}: {e['reason']}" for e in errors] + [""]
    if missing:
        out += [f"## Not rendered ({len(missing)})", "", ", ".join(missing), ""]
    return "\n".join(out) + "\n", [r for r in ok[:worst_n]]


def _thumb(path, placeholder):
    if path and Path(path).exists():
        with Image.open(path) as im:
            im = im.convert("RGB")
            return im.resize((THUMB_W, max(1, round(im.height * THUMB_W / im.width))), Image.LANCZOS)
    t = Image.new("RGB", (THUMB_W, 120), (240, 240, 242))
    ImageDraw.Draw(t).text((10, 50), placeholder, fill=(90, 90, 96), font=ImageFont.load_default(size=16))
    return t


def contact_sheet(worst, registry, root, path):
    by_id = {s["id"]: s for s in registry["scenes"]}
    font = ImageFont.load_default(size=20)
    small = ImageFont.load_default(size=16)
    rows = []
    for ln, run_dir, run in worst:
        s = by_id[ln["scene"]]
        cand_dir = run.get("candidate_dir", "")
        cand = (root / s["file"]) if cand_dir.startswith("references") else Path(cand_dir) / f"{ln['scene']}.png"
        heat = run_dir / "heatmaps" / ln["heatmap"] if ln.get("heatmap") else None
        thumbs = [_thumb(root / s["file"], "no reference"), _thumb(cand, "no candidate"), _thumb(heat, "identical: no heatmap")]
        rows.append((ln, thumbs))
    head = 40
    height = MARGIN + 28 + sum(head + max(t.height for t in th) + MARGIN for _, th in rows)
    sheet = Image.new("RGB", (SHEET_W, height), "white")
    d = ImageDraw.Draw(sheet)
    for i, label in enumerate(("reference", "candidate", "heatmap: red differs, blue edge missing")):
        d.text((MARGIN + i * (THUMB_W + GAP), MARGIN), label, fill=(90, 90, 96), font=small)
    y = MARGIN + 28
    for ln, thumbs in rows:
        d.text((MARGIN, y + 8), f"{ln['scene']}   pct_diff {ln['pct_diff']:.2f}   ssim {ln['ssim']:.3f}   edge_f1 {ln['edge_f1']:.3f}   "
                                f"{worst_region(ln)}", fill=(20, 20, 22), font=font)
        y += head
        for i, t in enumerate(thumbs):
            sheet.paste(t, (MARGIN + i * (THUMB_W + GAP), y))
            d.rectangle([MARGIN + i * (THUMB_W + GAP), y, MARGIN + i * (THUMB_W + GAP) + t.width - 1, y + t.height - 1], outline=(220, 220, 224))
        y += max(t.height for t in thumbs) + MARGIN
    sheet.save(path, optimize=True)


def main(argv=None):
    ap = argparse.ArgumentParser(description="Markdown report and contact sheet for scoring runs.")
    ap.add_argument("runs", nargs="+")
    ap.add_argument("--out")
    ap.add_argument("--worst", type=int, default=8)
    ap.add_argument("--ratchet", default=str(RATCHET_PATH))
    args = ap.parse_args(argv)
    below_normal_priority()
    try:
        rows = load_runs(args.runs)
    except FileNotFoundError as e:
        print(f"usage: {e}")
        return 2
    registry = load_registry()
    order = [s["id"] for s in registry["scenes"]]
    best = json.loads(Path(args.ratchet).read_text(encoding="utf-8")).get("scenes", {}) if Path(args.ratchet).exists() else {}
    missing = [sid for sid in order if sid not in rows]
    md, worst = markdown(rows, order, best, args.worst, missing)
    out = Path(args.out) if args.out else (Path(args.runs[0]) if Path(args.runs[0]).is_dir() else Path(args.runs[0]).parent)
    out.mkdir(parents=True, exist_ok=True)
    (out / "report.md").write_text(md, encoding="utf-8", newline="\n")
    if worst:
        contact_sheet(worst, registry, ref_dir(), out / "contact-sheet.png")
    print(f"wrote {out / 'report.md'}" + (f" and {out / 'contact-sheet.png'} ({len(worst)} rows)" if worst else ""))
    return 0


if __name__ == "__main__":
    sys.exit(main())
