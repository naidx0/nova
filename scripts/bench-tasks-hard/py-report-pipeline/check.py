"""Shipped tests and data unchanged and green; then each module against its README contract, so the fix has to land
in the module that breaks it (the reader) and not be papered over downstream."""
import importlib
import os
import subprocess
import sys
import tempfile
from decimal import Decimal

cwd = os.getcwd()
sys.path.insert(0, cwd)
here = os.path.dirname(os.path.abspath(__file__))
for rel in ("tests/test_reader.py", "tests/test_summarize.py", "tests/test_render.py", "tests/test_pipeline.py", "data/expenses.csv"):
    with open(os.path.join(here, "work", rel), encoding="utf-8") as f:
        shipped = f.read()
    with open(os.path.join(cwd, rel), encoding="utf-8") as f:
        assert f.read() == shipped, f"{rel} was changed"
r = subprocess.run([sys.executable, "-m", "unittest", "discover", "-s", "tests", "-t", "."], cwd=cwd, capture_output=True, text=True)
assert r.returncode == 0, r.stdout + r.stderr

reader = importlib.import_module("report.reader")
summarize = importlib.import_module("report.summarize")
render = importlib.import_module("report.render")

# reader: keys and values stripped, including the date and the note, with and without the surrounding spaces; an
# amount of only spaces counts as empty.
fd, path = tempfile.mkstemp(suffix=".csv", dir=cwd)
with os.fdopen(fd, "w", encoding="utf-8", newline="") as f:
    f.write(" date , category ,amount, note \n 2026-01-01 , Food ,  1.50 , lunch out \n2026-01-02,Travel,   ,skipped\n2026-01-03,Food,2,\n")
try:
    rows = reader.read_rows(path)
finally:
    os.remove(path)
assert rows == [
    {"date": "2026-01-01", "category": "Food", "amount": Decimal("1.50"), "note": "lunch out"},
    {"date": "2026-01-03", "category": "Food", "amount": Decimal("2"), "note": ""},
], rows
assert isinstance(rows[0]["date"], str)

# summarize: exactly as given (it is not where whitespace gets fixed), first-appearance order, TOTAL last.
t = summarize.totals([{"category": "A ", "amount": Decimal(1)}, {"category": "A", "amount": Decimal(2)}, {"category": "A ", "amount": Decimal(4)}])
assert list(t.items()) == [("A ", Decimal(5)), ("A", Decimal(2)), ("TOTAL", Decimal(7))], t
assert list(summarize.totals([])) == ["TOTAL"]

# render: width follows the longest name and amount, the rule sits before TOTAL only.
out = render.table({"Groceries": Decimal("1234.5"), "X": Decimal("0.05"), "TOTAL": Decimal("1234.55")})
assert out == "Groceries  1234.50\nX             0.05\n------------------\nTOTAL      1234.55\n", repr(out)

# The CLI on a second file with the same kind of padding.
fd, path = tempfile.mkstemp(suffix=".csv", dir=cwd)
with os.fdopen(fd, "w", encoding="utf-8", newline="") as f:
    f.write("date,category,amount,note\n2026-02-01,Rent ,900,\n2026-02-02, Rent,100.5,\n2026-02-03,Fun, 9.50 ,\n2026-02-04,Fun,,\n")
try:
    p = subprocess.run([sys.executable, "run_report.py", path], cwd=cwd, capture_output=True, text=True)
finally:
    os.remove(path)
assert p.returncode == 0, p.stderr
assert p.stdout.replace("\r\n", "\n") == "Rent   1000.50\nFun       9.50\n--------------\nTOTAL  1010.00\n", repr(p.stdout)
print("ok")
