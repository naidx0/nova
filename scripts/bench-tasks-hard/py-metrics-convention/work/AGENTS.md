# Working in this repo

Rules every change follows. Reviewers check them before anything else.

1. Public functions live in modules under `metrics/` and are re-exported from `metrics/__init__.py`: add the name to
   `__all__` there and keep `__all__` sorted.
2. Invalid input never raises a bare `ValueError` or `TypeError`. Raise a subclass of `metrics.errors.MetricsError`
   named `Invalid<Thing>` (for `parse_rate` it is `InvalidRate`), defined in `metrics/errors.py`, with a message that
   contains the offending value in `repr` form.
3. Every public function has a docstring with an `Examples:` section in doctest format. `tests/test_doctests.py` runs
   the doctests of every module listed in `metrics/__init__.py`'s `MODULES`, so add new modules there.
4. Every module has a test module `tests/test_<module>.py` (unittest) that covers the error cases too.
5. Every change gets a line under `## Unreleased` in `CHANGELOG.md`: `- Added: ...`, `- Changed: ...` or `- Fixed: ...`.
6. Run `python -m unittest discover -s tests -t .` before you finish; it must pass.
