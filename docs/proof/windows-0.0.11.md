# 0.0.11 beside 0.0.10 on Windows

Both are built in one job on one machine of GitHub (`windows-2025`, no graphics card) and started by turns, 20 rounds. The left one is
0.0.10 with the measuring in it (27a7c101). The script is `window/tests/starts.py`. A time from there compares two versions, it does not say how
long a person waits.

## A first look, 31 December, d421d13c, run 52907177918

| | 0.0.10 | 0.0.11 |
|---|---|---|
| First picture, first start of the day | 614 ms | 616 ms |
| First picture, a start after that | 403 ms | 404 ms |
| First picture, with 2,000 sessions | 453 ms | 436 ms |
| Starts whose first picture lacks nothing | 5 % | 100 % |
| Memory of the window after the start | 105 MB | 87 MB |
| The same with 2,000 sessions | 135 MB | 102 MB |
| Memory of the window 12 s after the start (`--holds`) | 129 MB | 96 MB |
| With ten sessions open | 167 MB | 140 MB |
| A minute after 30 were opened and closed | 171 MB | 136 MB |

On a Mac the window needs about the same as before.
