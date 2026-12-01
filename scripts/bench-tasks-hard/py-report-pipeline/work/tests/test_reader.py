import os
import tempfile
import unittest
from decimal import Decimal

from report.reader import read_rows


class ReaderTest(unittest.TestCase):
    def write(self, text):
        fd, path = tempfile.mkstemp(suffix=".csv")
        with os.fdopen(fd, "w", encoding="utf-8", newline="") as f:
            f.write(text)
        self.addCleanup(os.remove, path)
        return path

    def test_rows_with_decimal_amounts(self):
        rows = read_rows(self.write("date,category,amount,note\n2026-01-01,Food,1.50,x\n"))
        self.assertEqual(rows, [{"date": "2026-01-01", "category": "Food", "amount": Decimal("1.50"), "note": "x"}])

    def test_empty_amount_is_skipped(self):
        rows = read_rows(self.write("date,category,amount,note\n2026-01-01,Food,,x\n2026-01-02,Food,2,y\n"))
        self.assertEqual([r["amount"] for r in rows], [Decimal("2")])


if __name__ == "__main__":
    unittest.main()
