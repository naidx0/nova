# ledger

`ledger.process(lines)` turns the lines of a ledger file into account balances. Each line is
`date,account,amount,memo` (`memo` may be empty, the amount is a decimal with up to 2 places, a leading `+` or `-`
allowed). Blank lines and lines starting with `#` are skipped. The result is `{account: Decimal}` with every balance
quantized to 2 places. The first bad line stops processing with `LedgerError("line N: <reason>")`.

`process` is the public API: its results and error messages are relied on by other tools and must stay exactly as
they are.

We want it split into three steps that can be tested on their own:

- `parse_line(number, text) -> Entry | None`: one physical line to an `Entry(date, account, amount, memo)` namedtuple,
  `None` for a skipped line; raises `LedgerError` for a malformed one.
- `validate(entry, number) -> Entry`: the semantic rules (dates, accounts, amount range); raises `LedgerError`.
- `apply(balances, entry) -> dict`: adds the entry to the balances and returns them.

with `process` composing them.

Run `python -m unittest` for the tests.
