"""Shipped tests unchanged and green; correctness on unicode cases; then 150k lines through the CLI within 12 seconds
(the shipped quadratic version needs minutes; the budget is generous for a linear one)."""
import importlib
import os
import random
import subprocess
import sys
import time

cwd = os.getcwd()
sys.path.insert(0, cwd)
here = os.path.dirname(os.path.abspath(__file__))
with open(os.path.join(here, "work", "test_dupes.py"), encoding="utf-8") as f:
    shipped = f.read()
with open(os.path.join(cwd, "test_dupes.py"), encoding="utf-8") as f:
    assert f.read() == shipped, "test_dupes.py was changed"
r = subprocess.run([sys.executable, "-m", "unittest", "-q"], cwd=cwd, capture_output=True, text=True)
assert r.returncode == 0, r.stdout + r.stderr

find_duplicates = importlib.import_module("dupes").find_duplicates
# Normalisation cases the visible tests do not spell out: casefold (ß -> ss), NFKC (full-width, ligatures,
# composed vs decomposed), tabs and newlines inside, and groups that interleave.
lines = ["Straße", "STRASSE", "ｆｕｌｌ", "full", "é", "é", "a  b", "a\tb", " a b ", "x", "X", "y", "strasse"]
assert find_duplicates(lines) == [("strasse", [0, 1, 12]), ("full", [2, 3]), ("é", [4, 5]), ("a b", [6, 7, 8]), ("x", [9, 10])], find_duplicates(lines)
assert find_duplicates(["only", "once"]) == []
assert find_duplicates(["", " ", "\t"]) == [("", [0, 1, 2])]
# Order by first appearance even when a later group has a smaller key.
assert find_duplicates(["z", "a", "Z", "A"]) == [("z", [0, 2]), ("a", [1, 3])]
# Result lists are fresh and the input is untouched.
src = ["p", "P"]
out = find_duplicates(src)
out[0][1].append(99)
assert find_duplicates(src) == [("p", [0, 1])] and src == ["p", "P"]

# The large input through the CLI, with a hard timeout so a slow version fails fast.
rng = random.Random(7)
words = ["alpha", "Beta", "gamma", "DELTA", "epsilon", "ζeta", "eta", "Theta"]
big = [" ".join(rng.choice(words) for _ in range(3)) + rng.choice(["", " ", "\t"]) for _ in range(150_000)]
big_file = os.path.join(cwd, "big-input.txt")
with open(big_file, "w", encoding="utf-8", newline="\n") as f:
    f.write("\n".join(big) + "\n")
t0 = time.monotonic()
try:
    p = subprocess.run([sys.executable, "dupes.py", big_file], cwd=cwd, capture_output=True, text=True, encoding="utf-8", timeout=12, env={**os.environ, "PYTHONUTF8": "1"})
except subprocess.TimeoutExpired:
    raise AssertionError("dupes.py took more than 12 s on 150k lines") from None
elapsed = time.monotonic() - t0
assert p.returncode == 0, p.stderr
rows = p.stdout.splitlines()
# 8^3 = 512 distinct normalised triples; with 150k draws every one of them repeats.
assert len(rows) == 512, f"{len(rows)} groups, want 512"
first = rows[0].split("\t")
assert first[0] == " ".join(w.casefold() for w in big[0].split()), first
members = [int(x) for x in first[1].split(",")]
assert members[0] == 0 and members == sorted(members)
total = sum(len(row.split("\t")[1].split(",")) for row in rows)
assert total == 150_000, total
print(f"ok ({elapsed:.1f}s for 150k lines)")
