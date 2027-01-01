#!/usr/bin/env python3
"""reads.py <film.jsonl>...: how much there is to read while an agent works, second by second.
In sight: words in the talk. New: words of lines that were not there in the picture before. Short: words that went again in less than a second."""
import json, sys
def load(p):
    return [json.loads(x) for x in open(p)]
def words(s): return len([w for w in s.split() if any(c.isalnum() for c in w)])
def run(p):
    f = load(p); first = {}; last = {}; rows = []; seen_all = {}
    base = None
    for it in f:
        seen = it['seen']; ends = seen['ends']
        now = {}
        for y, x, w, h, says in seen['lines']:
            k = says.strip()
            if not k or y + h < 0 or y > ends: continue
            now[k] = now.get(k, 0) + 1
        if base is None: base = set(now)
        ms = it['ms']
        for k in now:
            if k not in first: first[k] = ms
            last[k] = ms
        rows.append((ms, now, it['drawn'], it['what']))
    end = rows[-1][0]
    # by second
    out = []
    was = rows[0][1]
    sec = {}
    for ms, now, drawn, what in rows:
        s = int(ms // 1000)
        d = sec.setdefault(s, dict(sight=0, lines=0, new=0, n=0, drawn=0))
        d['n'] += 1; d['drawn'] += bool(drawn)
        d['sight'] += sum(words(k) * v for k, v in now.items() if k not in base)
        d['lines'] += sum(v for k, v in now.items() if k not in base)
        for k in now:
            if k not in was:
                # a line that grows is not new as a whole
                grown = max((words(o) for o in was if k.startswith(o[:max(4, len(o) - 3)]) or o.startswith(k[:max(4, len(k) - 3)])), default=0)
                d['new'] += max(0, words(k) - grown)
        was = now
    short = [(first[k], last[k] - first[k], k) for k in first if k not in base and last[k] < end - 50 and last[k] - first[k] < 1000 and words(k) > 1]
    return sec, short, end
res = [run(p) for p in sys.argv[1:]]
print('second | ' + ' | '.join(f'{p.split("/")[-2]:>28}' for p in sys.argv[1:]))
for s in range(max(int(r[2] // 1000) + 1 for r in res)):
    cells = []
    for sec, _, _ in res:
        d = sec.get(s)
        cells.append(f"words {d['sight'] / d['n']:5.0f} lines {d['lines'] / d['n']:4.1f} new {d['new']:3d} drawn {100 * d['drawn'] // d['n']:3d}%" if d else ' ' * 44)
    print(f'{s:6d} | ' + ' | '.join(cells))
for p, (sec, short, end) in zip(sys.argv[1:], res):
    n = sum(d['n'] for d in sec.values())
    print(p.split('/')[-2], f"mean words in sight {sum(d['sight'] for d in sec.values()) / n:.0f}, lines {sum(d['lines'] for d in sec.values()) / n:.1f}, new words {sum(d['new'] for d in sec.values())}, drawn {100 * sum(d['drawn'] for d in sec.values()) / n:.0f}% of the pictures, lines that went within a second {len(short)}")
    for at, life, k in short[:14]: print(f'    {at / 1000:5.1f} s for {life:4.0f} ms: {k[:70]}')
