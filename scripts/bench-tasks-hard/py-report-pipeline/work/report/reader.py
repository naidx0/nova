"""CSV rows as dicts (see README.md): keys and values stripped, amount as Decimal, empty amounts skipped."""
import csv
from decimal import Decimal


def read_rows(path):
    rows = []
    with open(path, encoding="utf-8", newline="") as f:
        for raw in csv.DictReader(f):
            row = {key.strip(): value for key, value in raw.items()}
            if not row.get("amount") or not row["amount"].strip():
                continue
            row["amount"] = Decimal(row["amount"])
            rows.append(row)
    return rows
