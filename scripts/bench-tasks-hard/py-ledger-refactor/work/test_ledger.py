import unittest
from decimal import Decimal

from ledger import LedgerError, process


class ProcessTest(unittest.TestCase):
    def test_balances_per_account(self):
        lines = [
            "# opening",
            "2026-01-02,cash,100.00,salary",
            "2026-01-03,cash,-12.5,lunch, with a friend",
            "",
            "2026-01-03,savings:eur,+250,",
        ]
        self.assertEqual(process(lines), {"cash": Decimal("87.50"), "savings:eur": Decimal("250.00")})

    def test_first_bad_line_wins(self):
        with self.assertRaises(LedgerError) as cm:
            process(["2026-01-02,cash,1", "2026-02-30,cash,1", "2026-01-02,Cash,1"])
        self.assertEqual(str(cm.exception), "line 2: bad date '2026-02-30'")

    def test_messages(self):
        cases = {
            "2026-01-02,cash": "line 1: expected 4 fields, got 2",
            "2026-01-02,cash,ten": "line 1: bad amount 'ten'",
            "2026-01-02,Cash,1": "line 1: bad account 'Cash'",
            "2026-01-02,cash,1.005": "line 1: amount '1.005' has more than 2 decimals",
            "2026-01-02,cash,1000000.01": "line 1: amount '1000000.01' out of range",
        }
        for line, message in cases.items():
            with self.subTest(line=line):
                with self.assertRaises(LedgerError) as cm:
                    process([line])
                self.assertEqual(str(cm.exception), message)


if __name__ == "__main__":
    unittest.main()
