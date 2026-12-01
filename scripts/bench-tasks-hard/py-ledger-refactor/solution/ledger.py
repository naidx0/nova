"""Ledger balances (see README.md)."""
import datetime
import re
from collections import namedtuple
from decimal import Decimal, InvalidOperation

Entry = namedtuple("Entry", "date account amount memo")

ACCOUNT = re.compile(r"[a-z][a-z0-9_:]*\Z")
CENT = Decimal("0.01")
LIMIT = Decimal("1000000")


class LedgerError(ValueError):
    pass


def parse_line(number, text):
    """One physical line to an Entry (date and account still raw strings), or None for a skipped line."""
    stripped = text.strip()
    if not stripped or stripped.startswith("#"):
        return None
    parts = text.rstrip("\r\n").split(",", 3)
    if len(parts) < 3:
        raise LedgerError(f"line {number}: expected 4 fields, got {len(parts)}")
    date_text, account, amount_text = parts[0].strip(), parts[1].strip(), parts[2].strip()
    memo = parts[3] if len(parts) == 4 else ""
    try:
        amount = Decimal(amount_text)
    except InvalidOperation:
        raise LedgerError(f"line {number}: bad amount '{amount_text}'") from None
    if not amount.is_finite():
        raise LedgerError(f"line {number}: bad amount '{amount_text}'")
    return Entry(date_text, account, amount, memo)


def validate(entry, number):
    """The semantic rules; returns the entry with its date parsed."""
    try:
        date = datetime.date.fromisoformat(entry.date) if isinstance(entry.date, str) else entry.date
    except ValueError:
        raise LedgerError(f"line {number}: bad date '{entry.date}'") from None
    if not ACCOUNT.match(entry.account):
        raise LedgerError(f"line {number}: bad account '{entry.account}'")
    amount_text = str(entry.amount)
    if entry.amount.as_tuple().exponent < -2:
        raise LedgerError(f"line {number}: amount '{amount_text}' has more than 2 decimals")
    if abs(entry.amount) > LIMIT:
        raise LedgerError(f"line {number}: amount '{amount_text}' out of range")
    return entry._replace(date=date)


def apply(balances, entry):
    balances[entry.account] = balances.get(entry.account, Decimal(0)) + entry.amount
    return balances


def process(lines):
    balances = {}
    for number, text in enumerate(lines, 1):
        entry = parse_line(number, text)
        if entry is None:
            continue
        apply(balances, validate(entry, number))
    return {account: total.quantize(CENT) for account, total in balances.items()}
