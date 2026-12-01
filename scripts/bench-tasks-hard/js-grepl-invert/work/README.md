# grepl

A small grep: `node grepl.js [options] PATTERN FILE...`

Options (short flags combine: `-ic` is `-i -c`):

- `-i`, `--ignore-case`: match case-insensitively
- `-c`, `--count`: print only the number of selected lines per file
- `-n`, `--line-number`: prefix each printed line with its 1-based line number
- `-h`, `--help`: print the usage text and exit 0

Output: each selected line, prefixed with `FILE:` when more than one file is given (and `LINE:` after that with `-n`).
With `-c`, one `N` per file (`FILE:N` with more than one file).

Exit codes: 0 when at least one line was selected, 1 when none was, 2 on a usage error (unknown option, missing
pattern or file, unreadable file), with a message on stderr.

Run `node --test` for the tests.
