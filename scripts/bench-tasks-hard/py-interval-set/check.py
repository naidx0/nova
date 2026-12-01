"""Shipped tests unchanged and green, then the README's contract against a plain set of integers on random operations."""
import importlib
import os
import random
import subprocess
import sys

cwd = os.getcwd()
sys.path.insert(0, cwd)
here = os.path.dirname(os.path.abspath(__file__))
with open(os.path.join(here, "work", "test_intervals.py"), encoding="utf-8") as f:
    shipped = f.read()
with open(os.path.join(cwd, "test_intervals.py"), encoding="utf-8") as f:
    assert f.read() == shipped, "test_intervals.py was changed"
r = subprocess.run([sys.executable, "-m", "unittest", "-q"], cwd=cwd, capture_output=True, text=True)
assert r.returncode == 0, r.stdout + r.stderr

IntervalSet = importlib.import_module("intervals").IntervalSet


def canonical(ints):
    """The merged (start, end) list a set of integers must iterate as."""
    out = []
    for x in sorted(ints):
        if out and out[-1][1] == x:
            out[-1][1] = x + 1
        else:
            out.append([x, x + 1])
    return [tuple(p) for p in out]


def same(s, ints, where):
    got = list(s)
    assert got == canonical(ints), f"{where}: iter gives {got}, want {canonical(ints)}"
    assert len(s) == len(ints), f"{where}: len {len(s)} vs {len(ints)}"
    assert bool(s) == bool(ints), where
    for x in range(-3, 44):
        assert (x in s) == (x in ints), f"{where}: {x} in s is {x in s}, want {x in ints}"


rng = random.Random(1029)
for round_no in range(150):
    s, ints = IntervalSet(), set()
    for step in range(rng.randint(1, 30)):
        a = rng.randint(-2, 40)
        b = a + rng.choice([0, 0, 1, 2, 3, 5, 8, 13])
        if rng.random() < 0.6:
            s.add(a, b)
            ints |= set(range(a, b))
        else:
            s.remove(a, b)
            ints -= set(range(a, b))
        same(s, ints, f"round {round_no} step {step} ({a}, {b})")
    # Equality ignores how the set was built; repr is the canonical list.
    assert s == IntervalSet(canonical(ints)) and IntervalSet(canonical(ints)) == s, round_no
    assert repr(s) == f"IntervalSet({canonical(ints)!r})", repr(s)
    # The operators make new sets and leave their operands alone.
    other_ints = set()
    other = IntervalSet()
    for _ in range(rng.randint(0, 5)):
        a = rng.randint(-2, 40)
        b = a + rng.randint(0, 9)
        other.add(a, b)
        other_ints |= set(range(a, b))
    before, other_before = list(s), list(other)
    same(s | other, ints | other_ints, f"round {round_no} union")
    same(s & other, ints & other_ints, f"round {round_no} intersection")
    same(s - other, ints - other_ints, f"round {round_no} difference")
    assert list(s) == before and list(other) == other_before, "operators must not mutate their operands"
    assert s != other or ints == other_ints

# Construction from pairs in any order; large coordinates; bad ranges.
assert list(IntervalSet([(10, 20), (0, 5), (5, 10)])) == [(0, 20)]
big = IntervalSet([(10**12, 10**12 + 3)])
assert 10**12 + 2 in big and 10**12 + 3 not in big and len(big) == 3
for bad in ((1, 0), (5, -5)):
    try:
        IntervalSet().add(*bad)
        raise AssertionError(f"add{bad} did not raise")
    except ValueError:
        pass
    try:
        IntervalSet([(0, 10)]).remove(*bad)
        raise AssertionError(f"remove{bad} did not raise")
    except ValueError:
        pass
s = IntervalSet([(0, 3)])
s.add(7, 7)
s.remove(1, 1)
assert list(s) == [(0, 3)]
print("ok")
