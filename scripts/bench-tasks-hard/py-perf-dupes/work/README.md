# dupes

`find_duplicates(lines)` in dupes.py finds the lines of a list that are the same after normalisation and returns
`[(canonical, [indexes]), ...]`:

- normalisation: Unicode NFKC, then `casefold()`, then runs of whitespace collapsed to one space and the ends stripped;
- only groups with two or more lines are reported, each with every index of its members in ascending order;
- groups are ordered by the first index at which they appear;
- `canonical` is the normalised text.

The CLI `python dupes.py FILE` prints one group per line. It is used on exports of a few hundred thousand lines.

Run `python -m unittest` for the tests.
