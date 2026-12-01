"""A set of integers kept as half-open intervals (see README.md)."""
import bisect


class IntervalSet:
    def __init__(self, pairs=()):
        self._starts = []
        self._ends = []
        for start, end in pairs:
            self.add(start, end)

    @staticmethod
    def _check(start, end):
        if start > end:
            raise ValueError(f"start {start} is after end {end}")

    def add(self, start, end):
        self._check(start, end)
        if start == end:
            return
        # Every interval that touches or overlaps [start, end) is merged into it.
        lo = bisect.bisect_left(self._ends, start)
        hi = bisect.bisect_right(self._starts, end)
        if lo < hi:
            start = min(start, self._starts[lo])
            end = max(end, self._ends[hi - 1])
        self._starts[lo:hi] = [start]
        self._ends[lo:hi] = [end]

    def remove(self, start, end):
        self._check(start, end)
        if start == end:
            return
        lo = bisect.bisect_right(self._ends, start)
        hi = bisect.bisect_left(self._starts, end)
        if lo >= hi:
            return
        new_starts, new_ends = [], []
        if self._starts[lo] < start:
            new_starts.append(self._starts[lo])
            new_ends.append(start)
        if self._ends[hi - 1] > end:
            new_starts.append(end)
            new_ends.append(self._ends[hi - 1])
        self._starts[lo:hi] = new_starts
        self._ends[lo:hi] = new_ends

    def __contains__(self, x):
        i = bisect.bisect_right(self._starts, x) - 1
        return i >= 0 and x < self._ends[i]

    def __iter__(self):
        return iter(list(zip(self._starts, self._ends)))

    def __len__(self):
        return sum(e - s for s, e in zip(self._starts, self._ends))

    def __bool__(self):
        return bool(self._starts)

    def __eq__(self, other):
        if not isinstance(other, IntervalSet):
            return NotImplemented
        return list(self) == list(other)

    def __hash__(self):
        return hash(tuple(self))

    def __or__(self, other):
        out = IntervalSet(self)
        for s, e in other:
            out.add(s, e)
        return out

    def __sub__(self, other):
        out = IntervalSet(self)
        for s, e in other:
            out.remove(s, e)
        return out

    def __and__(self, other):
        return self - (self - other)

    def __repr__(self):
        return f"IntervalSet({list(self)!r})"
