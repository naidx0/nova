import unittest

from metrics import InvalidRate, MetricsError, parse_rate


class ParseRateTest(unittest.TestCase):
    def test_units(self):
        self.assertEqual(parse_rate("120/s"), 120.0)
        self.assertEqual(parse_rate("3 per minute"), 0.05)
        self.assertEqual(parse_rate("7200 / H"), 2.0)

    def test_errors(self):
        for bad in ("", "fast", "1/fortnight", "-1/s", None):
            with self.subTest(bad=bad):
                with self.assertRaises(InvalidRate) as cm:
                    parse_rate(bad)
                self.assertIsInstance(cm.exception, MetricsError)
                self.assertIn(repr(bad), str(cm.exception))


if __name__ == "__main__":
    unittest.main()
