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


def process(lines):
    balances = {}
    for number, text in enumerate(lines, 1):
        stripped = text.strip()
        if not stripped or stripped.startswith("#"):
            continue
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
        try:
            date = datetime.date.fromisoformat(date_text)
        except ValueError:
            raise LedgerError(f"line {number}: bad date '{date_text}'") from None
        if not ACCOUNT.match(account):
            raise LedgerError(f"line {number}: bad account '{account}'")
        if amount.as_tuple().exponent < -2:
            raise LedgerError(f"line {number}: amount '{amount}' has more than 2 decimals")
        if abs(amount) > LIMIT:
            raise LedgerError(f"line {number}: amount '{amount}' out of range")
        balances[account] = balances.get(account, Decimal(0)) + amount
    return {account: total.quantize(CENT) for account, total in balances.items()}
