# Plan: moving the prices and payments from CSV into a database

The end state is one SQLite file that holds the prices and the payments. The server reads and writes that file. The CSV is only used once, to load the starting prices.

## The steps

1. **Tests own their prices.** Done.
2. **A price row with no valid price is refused, and the message names the file and line.** Done.
3. **Unknown items are refused instead of priced at 0.** Not done. The test for it is already in the suite as an expected failure. Removing the marker turns it into a normal check.
4. **Schema and import.** Not done. A `prices` table with the item as the key and the price in cents as a whole number. A one-off import reads the CSV with the step 2 loader and writes the table. The test checks that the table gives the same prices as the CSV.
5. **Prices come from the table.** Not done. `prices()` reads the table, and the CSV is only used by the import.
6. **Payments go into a table.** Not done. A `payments` table with an integer primary key replaces the in-memory `PAID` list. The payment number then comes from the table and survives a restart. That fixes the bug where numbers start again at 1.
7. **Tidy up.** Not done. Remove the CSV read from the running server, update the README, and make the tests use a temporary database, not the real one.

## Done, with evidence

Steps 1 and 2 are in the code. Run the suite from the project folder:

```
python3 -m unittest discover -s tests -v
```

- **Before:** 2 tests, both errors, because the empty butter price raised on every call.
- **After:** 5 tests, exit code 0. Four pass and one is an expected failure, the unknown-item case from step 3.
- For step 2 I wrote the new test first. It failed on the old code with the old message, then passed after the change.
- The real file now gives a useful message: `prices.csv line 5: 'butter' has no valid price`.
- In a scratch copy I also checked good rows, which load as before, and bad values (negative, text, `nan`, `inf`, a missing column, an empty item name). All of the bad ones are refused with the line number.

## Still to do, and what blocks it

- **Butter, which only you can decide.** The real `prices.csv` still has a butter row with no price. Until that is fixed, the server answers no orders. I did not guess a price. Give butter a price or delete the row.
- **Step 3 needs a yes from you.** I would refuse an unknown item, so a typo cannot get an order for free. Say if you want something else.
- **Step 4 needs a place to write.** The database cannot sit in `/opt/bakery` once the service runs under `deploy/bakery.service`, because that unit makes the folder read-only. The unit will need a `StateDirectory=bakery` line, which gives the service a writable `/var/lib/bakery`. I have not changed the unit yet.

## Changes in the project (not committed)

- `orders.py`: step 2.
- `tests/test_orders.py`: steps 1 and 2.
- `deploy/bakery.service`: the systemd unit for the Ubuntu steps. It is not part of this plan.
