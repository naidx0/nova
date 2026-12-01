# Brief for the Builder

- The Nov 3 import aborted at row 41, customer C-48213 (`logs/import-2026-11-03.log`): "expected 3 fields, got 4".
- Cause: the row's name is a quoted field holding a comma and doubled quotes, `"Nguyen, Bao ""Ben"""`; `splitLine`
  splits on every comma.
- Do: add the row exactly as exported to `fixtures/regression.csv`; make `splitLine` follow RFC 4180 (README.md).
