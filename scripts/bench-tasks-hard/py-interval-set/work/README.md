# intervals

`IntervalSet` in intervals.py is a set of integers stored as half-open intervals `[start, end)`.

- `IntervalSet(pairs=())`: starts with the given `(start, end)` pairs added.
- `add(start, end)`, `remove(start, end)`: add or remove every integer `x` with `start <= x < end`. `start == end` is a
  no-op; `start > end` raises `ValueError`.
- `x in s`: membership of one integer.
- `iter(s)`: the covered integers as `(start, end)` tuples, sorted, non-empty, disjoint and merged: touching intervals
  are one interval, so `[1, 3)` plus `[3, 5)` iterates as `(1, 5)`.
- `len(s)`: how many integers are covered.
- `s == t`: same covered integers, however they were built. `bool(s)`: non-empty.
- `s | t`, `s & t`, `s - t`: new sets (union, intersection, difference); the operands are untouched.
- `repr(s)`: `IntervalSet([(1, 5), (8, 9)])`.

Run `python -m unittest` for the tests.
