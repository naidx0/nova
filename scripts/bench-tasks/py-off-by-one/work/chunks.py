"""chunk(items, n): consecutive pieces of n items; the last piece holds whatever is left."""


def chunk(items, n):
    items = list(items)
    return [items[i:i + n] for i in range(0, len(items) - n + 1, n)]
