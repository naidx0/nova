import unittest

from dupes import find_duplicates, normalize


class DupesTest(unittest.TestCase):
    def test_normalize(self):
        self.assertEqual(normalize("  Hello,\t World  "), "hello, world")
        self.assertEqual(normalize("ﬁle"), "file")

    def test_groups_in_order_of_first_appearance(self):
        lines = ["Apple", "pear", "apple ", "Kiwi", "PEAR", "  apple", "plum"]
        self.assertEqual(find_duplicates(lines), [("apple", [0, 2, 5]), ("pear", [1, 4])])

    def test_no_duplicates(self):
        self.assertEqual(find_duplicates(["a", "b", "c"]), [])
        self.assertEqual(find_duplicates([]), [])


if __name__ == "__main__":
    unittest.main()
