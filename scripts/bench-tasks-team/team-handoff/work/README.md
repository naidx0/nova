# customer-import

`importCsv(text)` in `importer.js` turns the nightly customer export (`data/customers.csv`) into records
`{ id, name, limit }`. The export is CSV as RFC 4180 writes it: a field that holds a comma or a double quote is wrapped in
double quotes, and a double quote inside it is doubled (`""`). A row with the wrong number of fields throws an `Error`
that names the row's line number.

`fixtures/regression.csv` holds the rows that once broke the import; `importer.test.js` imports every one of them.
Every import run writes a log to `logs/`.

Run the tests with `node --test`.
