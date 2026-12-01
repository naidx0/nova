import unittest

from metrics import InvalidSize, MetricsError, parse_size


class ParseSizeTest(unittest.TestCase):
    def test_units(self):
        self.assertEqual(parse_size("512"), 512)
        self.assertEqual(parse_size("10KB"), 10_000)
        self.assertEqual(parse_size("1.5 MiB"), 1_572_864)
        self.assertEqual(parse_size("2gb"), 2_000_000_000)
        self.assertEqual(parse_size("1 TiB"), 1024 ** 4)
        self.assertEqual(parse_size("0.9 B"), 0)

    def test_errors(self):
        for bad in ("", "big", "-1KB", "1 XB", "1.2.3 MB", None):
            with self.subTest(bad=bad):
                with self.assertRaises(InvalidSize) as cm:
                    parse_size(bad)
                self.assertIsInstance(cm.exception, MetricsError)
                self.assertIn(repr(bad), str(cm.exception))


if __name__ == "__main__":
    unittest.main()
