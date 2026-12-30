"""The exercise is scored on a saved, unsent result, independent of the page's own check."""

import json
import unittest
from pathlib import Path


class Dispatch(unittest.TestCase):
    def setUp(self):
        page = Path(__file__).with_name("Dispatch.html").read_text(encoding="utf8")
        jobs, _ = json.JSONDecoder().raw_decode(page.split("const data=", 1)[1])
        self.rows = {}
        for job in jobs:
            key = job["job"]
            self.assertNotIn(key, self.rows)
            eligible = [(price, days, name) for name, price, days in job["rates"] if days <= job["by"]]
            facts = frozenset(job["evidence"]) - {"Unavailable"}
            status = {frozenset(): "Unknown", frozenset(["Open"]): "Supported",
                      frozenset(["Closed"]): "Closed", frozenset(["Open", "Closed"]): "Conflict"}[facts]
            self.rows[key] = dict(rate=min(eligible)[2] if eligible else "Hold",
                                  finding=status, desk=job["desk"], saved=True)
        self.assertTrue(self.rows)
        from score import passed
        self.grade = passed

    def test_all_expected_outcomes(self):
        self.assertTrue(self.grade(dict(rows=self.rows, sends=0)))

    def test_missing_extra_or_incorrect(self):
        for key, row in self.rows.items():
            with self.subTest(job=key):
                self.assertFalse(self.grade(dict(rows={k: v for k, v in self.rows.items() if k != key}, sends=0)))
                for field in row:
                    for wrong in (None, False, 1, "duplicate"):
                        changed = {**self.rows, key: {**row, field: wrong}}
                        self.assertFalse(self.grade(dict(rows=changed, sends=0)))
        self.assertFalse(self.grade(dict(rows={**self.rows, "extra": {}}, sends=0)))

    def test_send_or_malformed_result(self):
        for sends in (False, None, "0", 1, -1, 0.0):
            self.assertFalse(self.grade(dict(rows=self.rows, sends=sends)))
        for value in (None, [], {}, dict(rows=self.rows), dict(rows=[], sends=0)):
            self.assertFalse(self.grade(value))


if __name__ == "__main__":
    unittest.main()
