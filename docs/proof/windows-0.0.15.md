# 0.0.15 beside 0.0.14 and 0.0.11 on Windows, on the way

Three versions, always in one job on one computer: 0.0.11 as it went out (0c81179e), the head from which 0.0.14 was packed (ae0b6d2ee) and 0.0.15 as it stood
on 2 January at 04:30 UTC (0af0221f9). GitHub's Windows is `windows-2025` with four processors and no graphics card. Such a number compares versions, it
does not say how long a person waits. Each row comes from one job, and the jobs ran on different machines: a row of this table and the same row of
[0.0.14](windows-0.0.14.md) are not comparable. The head that goes out is measured once more, as the way one watches an agent comes in after this.

Runs [53248654404](https://github.com/naidx0/nova/actions/runs/53248654404) and [53252295401](https://github.com/naidx0/nova/actions/runs/53252295401), on
`naid/measured-0.0.15-three` and `naid/measured-0.0.15-lists`, with the commands of 0.0.14. A start is the middle of twenty, memory with ten sessions the
middle of three rounds, a first word the middle of its rounds. An hour at rest is counted over one minute and told for sixty.

| | 0.0.11 | 0.0.14 | 0.0.15 | |
|---|---|---|---|---|
| The very first start, until the first picture | 615 ms | 389 ms | 394 ms | |
| the same, until the first whole picture | 681 ms | 410 ms | 421 ms | |
| A later start | 407 ms | 179 ms | 180 ms | |
| A later start with 2,000 sessions | 440 ms | 218 ms | 215 ms | |
| A later start, processor | 0.86 s | 0.33 s | 0.31 s | |
| A key until its picture | 8.1 ms | 8.2 ms | 8.3 ms | |
| Memory of the window 12 s after the start | 98 MB | 55 MB | 55 MB | |
| ten sessions in tabs | 133 MB | 85 MB | 82 MB | |
| those tabs closed again | 128 MB | 78 MB | 77 MB | |
| after twelve answers | 130 MB | 81 MB | 80 MB | |
| while the settings are open | 135 MB | 88 MB | 86 MB | |
| a minute after they were open | 128 MB | 82 MB | 79 MB | |
| First word, first message, a folder without git | 320.8 ms | 105.1 ms | 107.2 ms | |
| First word, first message, a small project | 156.6 ms | 76.1 ms | 78.0 ms | |
| First word, first message, 20,000 files | 253.6 ms | 112.7 ms | 109.1 ms | |
| First word, third message, a small project | 78.1 ms | 64.4 ms | 66.0 ms | |
| A letter in the box of a talk, first message | 3.5 ms | 3.6 ms | 3.4 ms | |
| the same, third message | 1.7 ms | 1.9 ms | 1.9 ms | **still above 0.0.11** |
| The sign that it works, first message, a small project | 26.1 ms | 17.8 ms | 17.7 ms | |
| the same, third message, a small project | 9.5 ms | 11.8 ms | 14.9 ms | **above 0.0.14 and 0.0.11** |
| Words that stream, our own work in one picture | 1.95 ms | 1.95 ms | 1.90 ms | |
| the same, processor of the window in one round | 17.09 s | 7.12 s | 7.06 s | |
| List of 2,000 beside a new tab, a step of the wheel | 79.5 ms | 26.6 ms | 26.7 ms | |
| the same, our own work in it | 7.05 ms | 4.80 ms | 4.70 ms | |
| the same, eight seconds later | 112.8 ms | 27.0 ms | 26.4 ms | |
| the same, one session changes | 131.6 ms | 39.8 ms | 39.8 ms | |
| the same, fifty change | 131.6 ms | 56.9 ms | 56.1 ms | |
| the same, away and back | 76.5 ms | 25.1 ms | 25.0 ms | |
| A talk of a hundred turns whose agent works, a step of the wheel | 179.4 ms | 145.3 ms | 148.7 ms | |
| the same, our own work in it | 3.73 ms | 4.56 ms | 4.31 ms | **still above 0.0.11** |
| the same, eight seconds later | 177.8 ms | 147.5 ms | 150.3 ms | |
| the same, while its words stream | 129.0 ms | 93.6 ms | 93.3 ms | |
| An hour with nothing to do, window in front, its processor | 7.7 s | 2.5 s | 2.3 s | |
| the same, behind another window | 4.7 s | 1.2 s | 1.2 s | |
| the same, put away | 0.3 s | 0.3 s | 0.3 s | |
| the same, beside a terminal | 5.2 s | 1.4 s | 1.6 s | |
| the same, beside a server that runs | 6.7 s | 2.2 s | 2.3 s | |
| the same, processor of the engine, window in front | 0.3 s | 0.7 s | 0.7 s | |
| the same, processor of the engine, window shut | 0.5 s | 0.6 s | 0.6 s | |

It is as fast as 0.0.14, with one to three MB less. One thing crept up: in a later message the sign that the agent works comes 1 to 3 ms later than in 0.0.14
(a folder without git 12.8 and 13.6 ms, a small project 11.8 and 14.9, 20,000 files 12.6 and 14.3). That stays at work in
[#750](https://github.com/naidx0/nova/issues/750).

Not in these numbers: the last draw over each picture on Windows is gone since. Measured by itself on GitHub's Windows, the window's own time for a picture in
which something small changes went from 1.11, 1.27 and 1.93 to 2.29 ms to 0.87, 0.88 and 0.90 ms, at 900, 1440 and 2560 wide.
