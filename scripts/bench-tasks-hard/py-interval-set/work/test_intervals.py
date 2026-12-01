import unittest

from intervals import IntervalSet


class IntervalSetTest(unittest.TestCase):
    def test_add_merges_touching_and_overlapping(self):
        s = IntervalSet()
        s.add(1, 3)
        s.add(3, 5)
        s.add(10, 12)
        s.add(4, 11)
        self.assertEqual(list(s), [(1, 12)])
        self.assertEqual(len(s), 11)

    def test_remove_splits(self):
        s = IntervalSet([(0, 10)])
        s.remove(3, 5)
        self.assertEqual(list(s), [(0, 3), (5, 10)])
        self.assertIn(2, s)
        self.assertNotIn(3, s)
        self.assertIn(5, s)
        self.assertNotIn(10, s)

    def test_empty_and_bad_ranges(self):
        s = IntervalSet()
        s.add(4, 4)
        self.assertEqual(list(s), [])
        self.assertFalse(s)
        with self.assertRaises(ValueError):
            s.add(5, 4)

    def test_equality_and_repr(self):
        a = IntervalSet([(1, 3), (3, 5), (8, 9)])
        b = IntervalSet([(8, 9), (1, 5)])
        self.assertEqual(a, b)
        self.assertEqual(repr(a), "IntervalSet([(1, 5), (8, 9)])")


if __name__ == "__main__":
    unittest.main()
