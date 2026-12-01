"""parse_size works as README.md says, and the change follows every rule in AGENTS.md: export and sorted __all__,
InvalidSize under MetricsError with the value in the message, a docstring with doctest examples that run, a test module
for the new module, a CHANGELOG line under Unreleased, and a green suite."""
import importlib
import inspect
import os
import re
import subprocess
import sys

cwd = os.getcwd()
sys.path.insert(0, cwd)
here = os.path.dirname(os.path.abspath(__file__))

# Nothing shipped was weakened.
for rel in ("tests/test_rates.py", "tests/test_doctests.py", "AGENTS.md"):
    with open(os.path.join(here, "work", rel), encoding="utf-8") as f:
        shipped = f.read()
    with open(os.path.join(cwd, rel), encoding="utf-8") as f:
        assert f.read() == shipped, f"{rel} was changed"
r = subprocess.run([sys.executable, "-m", "unittest", "discover", "-s", "tests", "-t", "."], cwd=cwd, capture_output=True, text=True)
assert r.returncode == 0, r.stdout + r.stderr

metrics = importlib.import_module("metrics")
errors = importlib.import_module("metrics.errors")
assert hasattr(metrics, "parse_size"), "metrics.parse_size is missing (rule 1)"
parse_size = metrics.parse_size
assert "parse_size" in metrics.__all__ and "InvalidSize" in metrics.__all__, f"__all__ = {metrics.__all__} (rule 1)"
assert list(metrics.__all__) == sorted(metrics.__all__), f"__all__ is not sorted: {metrics.__all__} (rule 1)"
assert "parse_rate" in metrics.__all__ and "InvalidRate" in metrics.__all__ and "MetricsError" in metrics.__all__

# Behaviour from the README.
cases = {
    "512": 512, "0": 0, "10KB": 10_000, "10 kb": 10_000, "10Kb": 10_000, "1MB": 1_000_000, "1 GB": 10**9, "2TB": 2 * 10**12,
    "1KiB": 1024, "1.5 MiB": 1_572_864, "1 gib": 1024**3, "1TiB": 1024**4, "0.5KB": 500, "1.9999 B": 1, " 7 B ": 7,
    "3.7": 3, "1024B": 1024, "1.5mb": 1_500_000,
}
for text, want in cases.items():
    got = parse_size(text)
    assert got == want and isinstance(got, int), f"parse_size({text!r}) = {got!r}, want {want}"
InvalidSize = getattr(errors, "InvalidSize", None)
assert InvalidSize is not None, "metrics.errors.InvalidSize is missing (rule 2)"
assert issubclass(InvalidSize, errors.MetricsError), "InvalidSize must subclass MetricsError (rule 2)"
assert getattr(metrics, "InvalidSize", None) is InvalidSize
for bad in ("", "   ", "big", "-1KB", "1 XB", "1.2.3 MB", "KB", "1e3", "1,000", "1 KB extra", None, 12):
    try:
        parse_size(bad)
        raise AssertionError(f"parse_size({bad!r}) did not raise")
    except InvalidSize as e:
        assert repr(bad) in str(e), f"message {str(e)!r} must contain {bad!r} (rule 2)"
    except Exception as e:  # noqa: BLE001 - the point is the type
        raise AssertionError(f"parse_size({bad!r}) raised {type(e).__name__}, not InvalidSize (rule 2)") from None

# Rule 3: docstring with examples, module registered for doctests, and the doctests pass.
doc = inspect.getdoc(parse_size) or ""
assert "Examples:" in doc and ">>> parse_size(" in doc, "parse_size needs a docstring with an Examples: section in doctest format (rule 3)"
module = inspect.getmodule(parse_size)
assert module.__name__.startswith("metrics.") and module.__name__ != "metrics.rates", f"parse_size lives in {module.__name__}; new modules go under metrics/ (rule 1)"
assert module.__name__ in metrics.MODULES, f"{module.__name__} is not in metrics.MODULES, so its doctests never run (rule 3)"
import doctest  # noqa: E402

failed, attempted = doctest.testmod(module, verbose=False)
assert attempted >= 2 and failed == 0, f"doctests of {module.__name__}: {attempted} attempted, {failed} failed (rule 3)"

# Rule 4: a test module for the new module that exercises the error path.
short = module.__name__.split(".")[-1]
test_path = os.path.join(cwd, "tests", f"test_{short}.py")
assert os.path.exists(test_path), f"tests/test_{short}.py is missing (rule 4)"
with open(test_path, encoding="utf-8") as f:
    test_src = f.read()
assert "InvalidSize" in test_src and "parse_size" in test_src, f"tests/test_{short}.py must cover parse_size and InvalidSize (rule 4)"

# Rule 5: a new line under Unreleased.
with open(os.path.join(cwd, "CHANGELOG.md"), encoding="utf-8") as f:
    log = f.read()
unreleased = re.split(r"^## ", log, flags=re.M)
section = next((s for s in unreleased if s.startswith("Unreleased")), None)
assert section is not None, "CHANGELOG.md lost its Unreleased section (rule 5)"
bullets = [l for l in section.splitlines()[1:] if l.startswith("- ")]
assert any(re.match(r"- (Added|Changed|Fixed): .*parse_size", b) for b in bullets), f"CHANGELOG.md needs '- Added: ... parse_size ...' under Unreleased, has {bullets} (rule 5)"
print("ok")
