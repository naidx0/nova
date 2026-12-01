"""Runs the doctests of every module in metrics.MODULES (AGENTS.md, rule 3)."""
import doctest
import importlib
import unittest

import metrics


def load_tests(loader, tests, ignore):
    for name in metrics.MODULES:
        tests.addTests(doctest.DocTestSuite(importlib.import_module(name)))
    return tests


if __name__ == "__main__":
    unittest.main()
