#!/usr/bin/env python3
"""moves.py <film.jsonl> [from ms] [to ms]: what the words of a talk do from picture to picture.
Each line of words is found again in the next picture by what it says (several with the same words: in their order)."""
import json, sys
from collections import defaultdict
def load(p):
    return [json.loads(x) for x in open(p)]
def key(lines):
    n = defaultdict(int); out = {}
    for y, x, w, h, says in lines:
        k = says.strip()
        if not k: continue
        # clocks and counters change from picture to picture
        if len(k) < 9 and any(c.isdigit() for c in k): k = '<clock>'
        i = n[k]; n[k] += 1
        out[(k, i)] = (y, x, w)
    return out
def main():
    f = load(sys.argv[1]); lo = float(sys.argv[2]) if len(sys.argv) > 2 else 0; hi = float(sys.argv[3]) if len(sys.argv) > 3 else 1e12
    was = None; moves = []  # (ms, {key: (dy, dx)}, gone, came, scroll change)
    for it in f:
        seen = it['seen']; now = key(seen['lines'])
        if was is not None:
            d = {}
            for k, v in now.items():
                if k in was[0]:
                    dy, dx = v[0] - was[0][k][0], v[1] - was[0][k][1]
                    if abs(dy) > 0.3 or abs(dx) > 0.3: d[k] = (round(dy, 1), round(dx, 1), round(v[0]))
            gone = [k for k in was[0] if k not in now]; came = [k for k in now if k not in was[0]]
            if (d or gone or came or it['what']) and lo <= it['ms'] <= hi:
                moves.append((it['ms'], d, gone, came, it['what'], round(seen['y'] - was[1], 1), round(seen['most'] - was[2], 1)))
        was = (now, seen['y'], seen['most'])
    for ms, d, gone, came, what, sy, most in moves:
        what = [w for w in what if w not in ('words', 'mark', 'command prints')]
        ys = sorted({v[0] for v in d.values()}); xs = sorted({v[1] for v in d.values() if v[1]})
        if not (what or d or gone or came): continue
        print(f"{ms:8.0f} moved {len(d):2d} dy {ys[:4]}{'…' if len(ys) > 4 else ''} dx {xs[:3]} scroll {sy:+} high {most:+}" +
              (f" | {what}" if what else '') + (f" | gone {[k[0][:28] for k in gone][:5]}" if gone else '') + (f" | came {[k[0][:28] for k in came][:5]}" if came else ''))
main()
