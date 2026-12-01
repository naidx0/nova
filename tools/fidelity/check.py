"""Compare a scoring run with the ratchet: report scenes that got worse than their recorded best.

Usage: python check.py <run_dir or scores.jsonl> [...] [--strict] [--require 102,102-dark|all]
                       [--update] [--accept 102,...] [--ratchet tools/fidelity/ratchet.json]

Advisory by default (owner, Nov 5 2026: the PNGs guide the look, they are not a pixel gate): every
finding is printed and the exit is 0. --strict turns regressions, errors and missing required scenes
into exit 1.

Several runs (slices from parallel checkers) are merged; a later line for a scene wins.
A scene is REGRESSED when any metric (pct_diff, ssim, edge_f1), for the page or for one of its
regions, is worse than the ratchet's best by more than the noise band (calibrate.py measures it).
IMPROVED when one got better by more than the band and none got worse. NEW when the ratchet has
no entry yet. STALE when the reference PNG changed since the entry was recorded (not compared).
ERROR when a candidate could not be scored. MISSING when a scene was not rendered.
--update raises the ratchet: each metric keeps the better of its best and this run, new scenes are
added; nothing is ever lowered except for scenes named in --accept (an intended change, or a
STALE scene), which are set to this run's values.
Exit 0: advisory, or --strict with no regression, error or missing required scene. 1: --strict and one
of those. 2: usage (no run found, unknown --require id, runs scored with other metric settings).
"""
import argparse
import json
import sys
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from common import RATCHET_PATH, load_registry, run_lines, write_json  # noqa: E402
from score import PARAMS  # noqa: E402

METRICS = ("pct_diff", "ssim", "edge_f1")


def load_ratchet(path=RATCHET_PATH):
    p = Path(path)
    if not p.exists():
        return {"version": 1, "params": PARAMS, "noise_band": None, "scenes": {}}
    return json.loads(p.read_text(encoding="utf-8"))


def worse_by(metric, best, now):
    """How much worse `now` is than `best` (negative when better)."""
    return round(now - best if metric == "pct_diff" else best - now, 6)


def better(metric, a, b):
    return min(a, b) if metric == "pct_diff" else max(a, b)


def _entry(line, source):
    return {
        "ref_sha": line["ref_sha"],
        **{m: line[m] for m in METRICS},
        "regions": {n: {m: v[m] for m in METRICS} for n, v in line["regions"].items()},
        "updated": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "source": source,
    }


def compare(lines, ratchet, order, require=()):
    band = ratchet["noise_band"]
    out = {k: [] for k in ("regressed", "improved", "same", "new", "stale", "errors", "missing", "required_missing")}
    known = set(order)
    for sid in [*order, *sorted(k for k in lines if k not in known)]:
        line = lines.get(sid)
        if line is None:
            out["missing"].append(sid)
            if sid in require:
                out["required_missing"].append(sid)
            continue
        if line["status"] != "ok":
            out["errors"].append((sid, line.get("reason", "")))
            continue
        entry = ratchet["scenes"].get(sid)
        if entry is None:
            out["new"].append((sid, line))
            continue
        if entry["ref_sha"] != line["ref_sha"]:
            out["stale"].append((sid, entry["ref_sha"], line["ref_sha"]))
            continue
        worse, gains = [], []
        pairs = [("page", m, entry[m], line[m], band["scene"][m]) for m in METRICS]
        for name, best in entry["regions"].items():
            if name in line["regions"]:
                pairs += [(name, m, best[m], line["regions"][name][m], band["region"][m]) for m in METRICS]
        for where, m, best, now, b in pairs:
            d = worse_by(m, best, now)
            if d > b:
                worse.append((where, m, best, now, d, b))
            elif -d > b:
                gains.append((where, m, best, now, d, b))
        if worse:
            out["regressed"].append((sid, worse, gains))
        elif gains:
            out["improved"].append((sid, gains))
        else:
            out["same"].append(sid)
    return out


def update(ratchet, lines, order, accept=(), source=""):
    """Raise the ratchet with this run. Returns the ids whose entry changed."""
    changed = []
    for sid in order:
        line = lines.get(sid)
        if not line or line["status"] != "ok":
            continue
        entry = ratchet["scenes"].get(sid)
        if entry is None or sid in accept:
            ratchet["scenes"][sid] = _entry(line, source)
            changed.append(sid)
            continue
        if entry["ref_sha"] != line["ref_sha"]:
            continue  # stale: only --accept resets it
        before = json.dumps(entry, sort_keys=True)
        for m in METRICS:
            entry[m] = better(m, entry[m], line[m])
        for name, now in line["regions"].items():
            best = entry["regions"].setdefault(name, {m: now[m] for m in METRICS})
            for m in METRICS:
                best[m] = better(m, best[m], now[m])
        if json.dumps(entry, sort_keys=True) != before:
            entry["updated"] = datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
            entry["source"] = source
            changed.append(sid)
    return changed


def _fmt(items):
    return "; ".join(f"{w} {m} {best} -> {now} ({now - best:+.6g}, band {b:g})" for w, m, best, now, d, b in items)


def run_params(paths):
    found = []
    for p in map(Path, paths):
        files = [p.parent / "run.json"] if p.is_file() else list(p.glob("**/run.json"))
        for f in files:
            if f.exists():
                found.append(json.loads(f.read_text(encoding="utf-8")).get("params"))
    return found


def main(argv=None):
    ap = argparse.ArgumentParser(description="Compare a scoring run with the ratchet.")
    ap.add_argument("runs", nargs="+")
    ap.add_argument("--ratchet", default=str(RATCHET_PATH))
    ap.add_argument("--require", default="")
    ap.add_argument("--update", action="store_true")
    ap.add_argument("--accept", default="")
    ap.add_argument("--registry")
    ap.add_argument("--strict", action="store_true", help="exit 1 on a regression, an error or a missing --require scene")
    args = ap.parse_args(argv)
    registry = load_registry(args.registry) if args.registry else load_registry()
    order = [s["id"] for s in registry["scenes"]]
    try:
        lines = run_lines(args.runs)
    except FileNotFoundError as e:
        print(f"usage: {e}")
        return 2
    ratchet = load_ratchet(args.ratchet)
    if not ratchet.get("noise_band"):
        print(f"usage: {args.ratchet} has no noise band; run calibrate.py --write first")
        return 2
    for params in run_params(args.runs):
        if params and params != ratchet["params"]:
            print(f"usage: a run was scored with {params}, the ratchet with {ratchet['params']}; they are not comparable")
            return 2
    require = order if args.require == "all" else [s for s in args.require.split(",") if s]
    accept = [s for s in args.accept.split(",") if s]
    unknown = [s for s in require + accept if s not in order]
    if unknown:
        print(f"usage: not scene ids in scenes.json: {', '.join(unknown)}")
        return 2

    res = compare(lines, ratchet, order, set(require))
    accepted = set(accept)
    regressed = [r for r in res["regressed"] if r[0] not in accepted]
    scored = len(res["regressed"]) + len(res["improved"]) + len(res["same"]) + len(res["new"]) + len(res["stale"])
    b = ratchet["noise_band"]["scene"]
    print(f"fidelity check: {scored} scored, {len(res['improved'])} improved, {len(regressed)} regressed, "
          f"{len(res['new'])} new, {len(res['stale'])} stale, {len(res['errors'])} errors, {len(res['missing'])} not rendered "
          f"(page band: pct_diff {b['pct_diff']:g}, ssim {b['ssim']:g}, edge_f1 {b['edge_f1']:g})")
    for sid, worse, gains in res["regressed"]:
        tag = "ACCEPTED" if sid in accepted else "REGRESSED"
        print(f"{tag} {sid}: {_fmt(worse)}" + (f" | also better: {_fmt(gains)}" if gains else ""))
    for sid, gains in res["improved"]:
        print(f"IMPROVED {sid}: {_fmt(gains)}")
    for sid, line in res["new"]:
        print(f"NEW {sid}: pct_diff {line['pct_diff']} ssim {line['ssim']} edge_f1 {line['edge_f1']} (no ratchet entry yet)")
    for sid, old, new in res["stale"]:
        print(f"STALE {sid}: reference changed ({old} -> {new}); --update --accept {sid} records it afresh")
    for sid, reason in res["errors"]:
        print(f"ERROR {sid}: {reason}")
    if res["missing"]:
        shown = ", ".join(res["missing"][:12]) + (" ..." if len(res["missing"]) > 12 else "")
        print(f"MISSING {len(res['missing'])} not rendered: {shown}")
    for sid in res["required_missing"]:
        print(f"REQUIRED-MISSING {sid}: --require names it but the run has no score for it")
    if args.update:
        changed = update(ratchet, lines, order, accepted, source=", ".join(Path(r).as_posix() for r in args.runs))
        write_json(args.ratchet, ratchet)
        print(f"ratchet updated: {len(changed)} scenes recorded or raised in {args.ratchet}")
    failed = bool(regressed or res["errors"] or res["required_missing"])
    if failed and not args.strict:
        print("advisory: findings above do not fail the run (--strict makes them exit 1)")
    return 1 if failed and args.strict else 0


if __name__ == "__main__":
    sys.exit(main())
