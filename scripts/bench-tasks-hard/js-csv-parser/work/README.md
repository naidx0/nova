# csv

`parseCsv(text, { delimiter = "," } = {})` in csv.js returns the rows of a CSV text as arrays of strings, following
RFC 4180:

- fields are separated by the delimiter, rows by LF or CRLF; a line ending at the very end of the text does not start
  another row, but an empty line elsewhere is a row with one empty field;
- a field may be wrapped in double quotes; inside quotes the delimiter and line endings are literal characters and a
  doubled quote `""` stands for one `"`;
- a double quote inside an unquoted field is kept as it is;
- a UTF-8 byte order mark at the start of the text is not part of the first field;
- empty fields are kept: `a,,b` is three fields and `a,b,` is three fields;
- field contents are never trimmed and never converted; everything is a string.

Run `node --test` for the tests.
