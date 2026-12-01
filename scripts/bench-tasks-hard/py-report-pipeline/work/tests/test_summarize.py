import unittest
from decimal import Decimal

from report.summarize import totals


class SummarizeTest(unittest.TestCase):
    def test_totals_in_first_appearance_order_with_total_last(self):
        rows = [
            {"category": "Food", "amount": Decimal("1.50")},
            {"category": "Travel", "amount": Decimal("10")},
            {"category": "Food", "amount": Decimal("2.25")},
        ]
        self.assertEqual(list(totals(rows).items()), [("Food", Decimal("3.75")), ("Travel", Decimal("10")), ("TOTAL", Decimal("13.75"))])

    def test_no_rows(self):
        self.assertEqual(totals([]), {"TOTAL": Decimal(0)})


if __name__ == "__main__":
    unittest.main()
