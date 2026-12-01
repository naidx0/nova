import unittest
from decimal import Decimal

from report.render import table


class RenderTest(unittest.TestCase):
    def test_table(self):
        out = table({"Food": Decimal("3.75"), "Travel": Decimal("100"), "TOTAL": Decimal("103.75")})
        self.assertEqual(out, "Food      3.75\nTravel  100.00\n--------------\nTOTAL   103.75\n")


if __name__ == "__main__":
    unittest.main()
