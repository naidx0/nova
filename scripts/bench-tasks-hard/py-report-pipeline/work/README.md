# expense report

`python run_report.py data/expenses.csv` prints a per-category expense report. Three modules in `report/`, each with
its own contract:

- `reader.read_rows(path)`: the CSV rows as dicts. Keys and values are stripped of surrounding whitespace; `amount` is
  a `Decimal`; the `date` is kept as text. Rows whose `amount` is empty are skipped.
- `summarize.totals(rows)`: `{category: Decimal}` keyed by the category exactly as given, in order of first
  appearance, plus the grand total under the key `TOTAL` at the end.
- `render.table(totals)`: the text report, one line per category, right-aligned amounts with two decimals, and a rule
  before the `TOTAL` line.

Run `python -m unittest discover -s tests -t .` for the tests.
