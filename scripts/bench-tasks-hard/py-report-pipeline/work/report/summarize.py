"""Per-category totals (see README.md): categories exactly as given, first-appearance order, TOTAL last."""
from decimal import Decimal


def totals(rows):
    out = {}
    for row in rows:
        category = row["category"]
        out[category] = out.get(category, Decimal(0)) + row["amount"]
    out["TOTAL"] = sum(out.values(), Decimal(0))
    return out
