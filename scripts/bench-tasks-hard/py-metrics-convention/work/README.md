# metrics

Small parsers for the values that show up in monitoring exports. `python -m unittest discover -s tests -t .` runs the
tests. `AGENTS.md` has the rules for changes.

## Units for sizes

| suffix                   | bytes          |
|--------------------------|----------------|
| none or `B`              | 1              |
| `KB`, `MB`, `GB`, `TB`   | powers of 1000 |
| `KiB`, `MiB`, `GiB`, `TiB` | powers of 1024 |

Suffixes are case-insensitive (`kb`, `Kb` and `KB` are the same), whitespace between the number and the suffix is
allowed, the number may have a fractional part, and the result is a whole number of bytes rounded down. Negative sizes
are invalid.
