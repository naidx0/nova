"""Small statistics."""


def median(values):
    s = sorted(values)
    if not s:
        raise ValueError("median of nothing")
    return s[len(s) // 2]


def mean(values):
    values = list(values)
    if not values:
        raise ValueError("mean of nothing")
    return sum(values) / len(values)
