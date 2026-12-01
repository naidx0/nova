"""The three steps exist and compose; process is unchanged against a frozen copy of the original on random ledgers."""
import datetime
import importlib
import os
import random
import re
import subprocess
import sys
from decimal import Decimal, InvalidOperation

cwd = os.getcwd()
sys.path.insert(0, cwd)
here = os.path.dirname(os.path.abspath(__file__))

with open(os.path.join(here, "work", "test_ledger.py"), encoding="utf-8") as f:
    shipped = f.read()
with open(os.path.join(cwd, "test_ledger.py"), encoding="utf-8") as f:
    assert f.read() == shipped, "test_ledger.py was changed"
r = subprocess.run([sys.executable, "-m", "unittest", "-q"], cwd=cwd, capture_output=True, text=True)
assert r.returncode == 0, r.stdout + r.stderr

ledger = importlib.import_module("ledger")
for name in ("parse_line", "validate", "apply", "process", "Entry", "LedgerError"):
    assert hasattr(ledger, name), f"ledger.{name} is missing"

# ---------------------------------------------------------------- the frozen original
ACCOUNT = re.compile(r"[a-z][a-z0-9_:]*\Z")
CENT = Decimal("0.01")
LIMIT = Decimal("1000000")


def reference(lines):
    balances = {}
    for number, text in enumerate(lines, 1):
        stripped = text.strip()
        if not stripped or stripped.startswith("#"):
            continue
        parts = text.rstrip("\r\n").split(",", 3)
        if len(parts) < 3:
            raise ValueError(f"line {number}: expected 4 fields, got {len(parts)}")
        date_text, account, amount_text = parts[0].strip(), parts[1].strip(), parts[2].strip()
        try:
            amount = Decimal(amount_text)
        except InvalidOperation:
            raise ValueError(f"line {number}: bad amount '{amount_text}'") from None
        if not amount.is_finite():
            raise ValueError(f"line {number}: bad amount '{amount_text}'")
        try:
            datetime.date.fromisoformat(date_text)
        except ValueError:
            raise ValueError(f"line {number}: bad date '{date_text}'") from None
        if not ACCOUNT.match(account):
            raise ValueError(f"line {number}: bad account '{account}'")
        if amount.as_tuple().exponent < -2:
            raise ValueError(f"line {number}: amount '{amount}' has more than 2 decimals")
        if abs(amount) > LIMIT:
            raise ValueError(f"line {number}: amount '{amount}' out of range")
        balances[account] = balances.get(account, Decimal(0)) + amount
    return {account: total.quantize(CENT) for account, total in balances.items()}


def outcome(fn, lines):
    try:
        return ("ok", fn(lines))
    except ValueError as e:
        assert fn is reference or isinstance(e, ledger.LedgerError), f"{type(e).__name__} is not a LedgerError"
        return ("err", str(e))


# ---------------------------------------------------------------- the steps on their own
E = ledger.Entry
assert ledger.parse_line(1, "# comment") is None and ledger.parse_line(2, "   \n") is None and ledger.parse_line(3, "") is None
e = ledger.parse_line(4, " 2026-01-02 , cash , -12.5 ,lunch, with a friend\n")
assert e is not None and e.account == "cash" and e.amount == Decimal("-12.5") and e.memo == "lunch, with a friend", e
e2 = ledger.parse_line(5, "2026-01-02,cash,7")
assert e2.memo == "" and e2.amount == Decimal(7), e2
for text, msg in {"2026-01-02,cash": "line 9: expected 4 fields, got 2", "2026-01-02,cash,ten,x": "line 9: bad amount 'ten'", "x,y,NaN": "line 9: bad amount 'NaN'"}.items():
    try:
        ledger.parse_line(9, text)
        raise AssertionError(f"parse_line accepted {text!r}")
    except ledger.LedgerError as err:
        assert str(err) == msg, (str(err), msg)
good = ledger.parse_line(1, "2026-01-02,cash,1.50,m")
v = ledger.validate(good, 1)
assert v.account == "cash" and v.amount == Decimal("1.50") and v.memo == "m", v
for text, msg in {"2026-02-30,cash,1": "line 7: bad date '2026-02-30'", "2026-01-02,Cash,1": "line 7: bad account 'Cash'", "2026-01-02,cash,1.005": "line 7: amount '1.005' has more than 2 decimals", "2026-01-02,cash,-1000000.01": "line 7: amount '-1000000.01' out of range"}.items():
    try:
        ledger.validate(ledger.parse_line(7, text), 7)
        raise AssertionError(f"validate accepted {text!r}")
    except ledger.LedgerError as err:
        assert str(err) == msg, (str(err), msg)
b = {}
assert ledger.apply(b, v) is b and b == {"cash": Decimal("1.50")}
ledger.apply(b, ledger.validate(ledger.parse_line(2, "2026-01-03,cash,0.25"), 2))
ledger.apply(b, ledger.validate(ledger.parse_line(3, "2026-01-03,rent,-9"), 3))
assert b == {"cash": Decimal("1.75"), "rent": Decimal("-9")}, b

# ---------------------------------------------------------------- process against the original, on random ledgers
rng = random.Random(20261029)
DATES = ["2026-01-02", "2024-02-29", "2023-02-29", "2026-13-01", "26-1-2", "", " 2026-05-05 ", "2026-02-30"]
ACCOUNTS = ["cash", "savings:eur", "Cash", "1st", "a_b", "", " cash ", "x-y"]
AMOUNTS = ["1", "-12.5", "+250", "1.005", "1000000", "1000000.01", "-1000000.01", "ten", "1e7", "NaN", "Infinity", "0.1", "", "00.10", "+0.009"]
MEMOS = ["", "lunch", "a,b,c", " spaced ", "#not a comment"]


def random_line():
    kind = rng.random()
    if kind < 0.05:
        return rng.choice(["", "   ", "# note", "  # indented note", "\t"])
    if kind < 0.10:
        return rng.choice(["onlyone", "two,fields", "2026-01-02,cash,1,x,y,z", ",,,", " , , "])
    fields = [rng.choice(DATES), rng.choice(ACCOUNTS), rng.choice(AMOUNTS)]
    if rng.random() < 0.7:
        fields.append(rng.choice(MEMOS))
    return ",".join(fields) + rng.choice(["", "\n", "\r\n"])


checked = 0
for _ in range(400):
    lines = [random_line() for _ in range(rng.randint(0, 12))]
    want, got = outcome(reference, lines), outcome(ledger.process, lines)
    assert want == got, f"process differs from the original on {lines!r}:\n want {want}\n got  {got}"
    checked += 1
assert checked == 400
# A long, clean ledger adds up and quantizes the same way.
lines = [f"2026-01-{1 + i % 28:02d},acct{i % 7},{rng.randint(-99999, 99999) / 100:.2f},memo {i}" for i in range(2000)]
assert ledger.process(lines) == reference(lines)
print("ok")
