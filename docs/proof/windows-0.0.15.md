# 0.0.15 beside 0.0.13 and 0.0.11 on Windows

Three versions, always in one job on one computer: 0.0.11 as it went out (0c81179e), 0.0.13 as it went out (6f451d07c) and the head from which 0.0.15 was
packed (ce420f0d1). Nobody had 0.0.14, so this is what somebody gains who comes from 0.0.13. GitHub's Windows is `windows-2025` with four processors and no
graphics card. Such a number compares versions, it does not say how long a person waits. Each row comes from one job, and the jobs ran on different machines:
a row of this table and the same row of [0.0.14](windows-0.0.14.md) are not comparable.

Run [53298217689](https://github.com/naidx0/nova/actions/runs/53298217689) on `naid/measured-0.0.15-with-13`, with the commands of 0.0.14. A start is the
middle of twenty, memory with ten sessions the middle of three rounds, a first word the middle of its rounds. An hour at rest is counted over one minute and
told for sixty.

| | 0.0.11 | 0.0.13 | 0.0.15 | |
|---|---|---|---|---|
| The very first start, until the first picture | 443 ms | 277 ms | 289 ms | |
| the same, until the first whole picture | 501 ms | 341 ms | 308 ms | |
| A later start | 269 ms | 127 ms | 124 ms | |
| A later start with 2,000 sessions | 279 ms | 153 ms | 140 ms | |
| A later start, processor | 0.57 s | 0.23 s | 0.22 s | |
| A key until its picture | 7.9 ms | 8.0 ms | 8.1 ms | |
| Memory of the window 12 s after the start | 99 MB | 76 MB | 54 MB | |
| ten sessions in tabs | 132 MB | 111 MB | 83 MB | |
| those tabs closed again | 127 MB | 106 MB | 77 MB | |
| after twelve answers | 130 MB | 110 MB | 80 MB | |
| while the settings are open | 138 MB | 118 MB | 86 MB | |
| a minute after they were open | 129 MB | 110 MB | 80 MB | |
| First word, first message, a folder without git | 321.4 ms | 125.4 ms | 118.4 ms | |
| First word, first message, a small project | 174.7 ms | 85.1 ms | 88.7 ms | |
| First word, first message, 20,000 files | 306.4 ms | 139.8 ms | 246.0 ms | see below |
| First word, third message, a small project | 91.3 ms | 71.8 ms | 67.3 ms | |
| A letter in the box of a talk, first message | 4.0 ms | 3.9 ms | 4.1 ms | |
| the same, third message | 1.7 ms | 2.0 ms | 2.0 ms | **still above 0.0.11** |
| The sign that it works, first message, a small project | 18.0 ms | 19.7 ms | 20.6 ms | |
| the same, third message, a small project | 10.1 ms | 12.9 ms | 14.1 ms | **above 0.0.13 and 0.0.11** |
| Words that stream, our own work in one picture | 2.28 ms | 2.41 ms | 2.38 ms | |
| the same, processor of the window in one round | 12.09 s | 12.20 s | 5.02 s | |
| List of 2,000 beside a new tab, a step of the wheel | 131.0 ms | 165.0 ms | 39.1 ms | |
| the same, our own work in it | 11.22 ms | 7.20 ms | 6.56 ms | |
| the same, eight seconds later | 186.9 ms | 165.7 ms | 38.9 ms | |
| the same, one session changes | 219.9 ms | 188.1 ms | 67.5 ms | |
| the same, fifty change | 219.1 ms | 183.6 ms | 89.9 ms | |
| the same, away and back | 127.1 ms | 162.1 ms | 35.9 ms | |
| A talk of a hundred turns whose agent works, a step of the wheel | 155.8 ms | 258.4 ms | 108.9 ms | |
| the same, our own work in it | 3.89 ms | 4.84 ms | 4.05 ms | still above 0.0.11 |
| the same, eight seconds later | 154.0 ms | 232.5 ms | 110.1 ms | |
| the same, while its words stream | 113.9 ms | 194.2 ms | 68.3 ms | |
| An hour with nothing to do, window in front, its processor | 5.9 s | 5.7 s | 1.8 s | |
| the same, behind another window | 3.2 s | 3.3 s | 0.9 s | |
| the same, put away | 0.3 s | 0.3 s | 0.3 s | |
| the same, beside a terminal | 4.9 s | 3.6 s | 1.3 s | |
| the same, beside a server that runs | 4.1 s | 4.7 s | 1.9 s | |
| the same, processor of the engine, window in front | 0.6 s | 0.6 s | 0.7 s | |
| the same, processor of the engine, window shut | 0.4 s | 0.5 s | 0.5 s | |

What opens, from the press to the first new picture of it, the middle of eight:

| | 0.0.11 | 0.0.13 | 0.0.15 |
|---|---|---|---|
| The menu of a session, the first time | 94 ms | 110 ms | 74 ms |
| the same, again | 78 ms | 77 ms | 61 ms |
| A talk with a diagram, the first time | 116 ms | 102 ms | 62 ms |
| the same, again | 107 ms | 108 ms | 76 ms |
| The search, the first time | 107 ms | 92 ms | 77 ms |
| the same, again | 93 ms | 77 ms | 69 ms |
| The settings, the first time | 102 ms | 93 ms | 81 ms |
| the same, again | 108 ms | 94 ms | 107 ms |

A first word is the middle of five rounds. With 20,000 files they lie far apart: from 115.5 to 272.2 ms in 0.0.13 and from 109.5 to 262.9 in 0.0.15, so that
middle says little. In the run beside 0.0.14, named below, the same row was 177.9 ms in 0.0.11, 86.1 in 0.0.14 and 85.5 in 0.0.15.

What is still open ([#750](https://github.com/naidx0/nova/issues/750)): in a later message the sign that the agent works comes 3 to 4 ms later than in 0.0.11,
and about 1 ms later than in 0.0.13.

## Beside 0.0.14

Run [53286208413](https://github.com/naidx0/nova/actions/runs/53286208413) measured the same head beside 0.0.11 and the head from which 0.0.14 was to be
packed (ae0b6d2ee). It is as fast as that one, with one to four MB less.
