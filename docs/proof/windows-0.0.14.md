# 0.0.14 beside 0.0.13 and 0.0.11 on Windows and on a Mac

Three versions, always in one job or in one sitting on one computer: 0.0.11 as it went out (0c81179e), 0.0.13 as it went out (6f451d07c) and the head
from which 0.0.14 was packed (ae0b6d2ee). GitHub's Windows is `windows-2025` with four processors and no graphics card. Such a number compares
versions, it does not say how long a person waits. Each row comes from one job, and the jobs ran on different machines: a row of this table and the same
row of [0.0.13](windows-0.0.13.md) are not comparable.

## GitHub's Windows without a graphics card, run [53196551155](https://github.com/naidx0/nova/actions/runs/53196551155)

The command: `Test: windows:start:--begins 0c81179e,6f451d07` and the same with `--holds`, `--rest`, `--streams`, `--opens`, `--list` and `--list --talk`, on
`naid/measured-0.0.14-three`. A start is the middle of twenty, memory with ten sessions the middle of three rounds, a first word the middle of its rounds.
An hour at rest is counted over one minute and told for sixty.

| | 0.0.11 | 0.0.13 | 0.0.14 | |
|---|---|---|---|---|
| The very first start, until the first picture | 626 ms | 392 ms | 391 ms | |
| the same, until the first whole picture | 690 ms | 492 ms | 418 ms | |
| A later start | 412 ms | 186 ms | 179 ms | |
| A later start with 2,000 sessions | 449 ms | 236 ms | 217 ms | |
| A later start, processor | 0.88 s | 0.32 s | 0.33 s | |
| A key until its picture | 8.2 ms | 8.2 ms | 8.2 ms | |
| Memory of the window 12 s after the start | 100 MB | 75 MB | 57 MB | |
| ten sessions in tabs | 131 MB | 110 MB | 83 MB | |
| those tabs closed again | 127 MB | 106 MB | 78 MB | |
| after twelve answers | 132 MB | 109 MB | 82 MB | |
| while the settings are open | 138 MB | 118 MB | 89 MB | |
| a minute after they were open | 128 MB | 108 MB | 81 MB | |
| First word, first message, a folder without git | 223.2 ms | 93.1 ms | 85.9 ms | |
| First word, first message, a small project | 133.1 ms | 66.1 ms | 69.6 ms | |
| First word, first message, 20,000 files | 206.1 ms | 101.1 ms | 95.9 ms | |
| First word, third message, a small project | 65.7 ms | 50.3 ms | 60.2 ms | |
| A letter in the box of a talk, first message | 2.8 ms | 2.6 ms | 2.8 ms | |
| the same, third message | 1.2 ms | 1.5 ms | 1.5 ms | **still above 0.0.11** |
| The sign that it works, first message, a small project | 13.7 ms | 14.2 ms | 15.4 ms | |
| the same, third message, a small project | 7.2 ms | 9.3 ms | 9.6 ms | **still above 0.0.11** |
| Words that stream, our own work in one picture | 2.17 ms | 2.29 ms | 2.20 ms | |
| the same, processor of the window in one round | 11.80 s | 11.87 s | 4.90 s | |
| List of 2,000 beside a new tab, a step of the wheel | 100.6 ms | 127.2 ms | 32.1 ms | |
| the same, our own work in it | 8.66 ms | 6.00 ms | 5.55 ms | |
| the same, eight seconds later | 143.3 ms | 127.4 ms | 32.1 ms | |
| the same, one session changes | 172.6 ms | 148.4 ms | 58.1 ms | |
| the same, fifty change | 167.5 ms | 143.5 ms | 74.1 ms | |
| A talk of a hundred turns whose agent works, a step of the wheel | 246.3 ms | 382.4 ms | 190.3 ms | |
| the same, our own work in it | 4.25 ms | 6.23 ms | 5.44 ms | **still above 0.0.11** |
| An hour with nothing to do, window in front, its processor | 6.3 s | 6.0 s | 2.0 s | |
| the same, behind another window | 3.8 s | 3.7 s | 1.0 s | |
| the same, put away | 0.3 s | 0.3 s | 0.3 s | |
| the same, beside a terminal | 5.0 s | 4.1 s | 1.5 s | |
| the same, beside a server that runs | 4.6 s | 5.2 s | 1.9 s | |
| the same, processor of the engine, window in front | 0.5 s | 0.6 s | 0.6 s | |
| the same, processor of the engine, window shut | 0.4 s | 0.5 s | 0.5 s | |

What opens, from the press to the first new picture of it, the middle of eight:

| | 0.0.11 | 0.0.13 | 0.0.14 |
|---|---|---|---|
| The menu of a session, the first time | 117 ms | 139 ms | 76 ms |
| the same, again | 82 ms | 108 ms | 81 ms |
| A talk with a diagram, the first time | 147 ms | 139 ms | 94 ms |
| the same, again | 134 ms | 125 ms | 91 ms |
| The search, the first time | 108 ms | 116 ms | 116 ms |
| The settings, the first time | 119 ms | 119 ms | 110 ms |
| the same, again | 109 ms | 113 ms | 125 ms |

## A Mac

Measured by the lead on a Mac with 24 GB on 1 January ([#749](https://github.com/naidx0/nova/issues/749), [#753](https://github.com/naidx0/nova/issues/753)), by turns, three turns
each, the middle. That was step 2 of 0.0.14; what came after it changes Windows and the engine.

| Memory of the window | 0.0.11 | 0.0.13 | 0.0.14 | |
|---|---|---|---|---|
| at rest after the start | 141 MB | 141 MB | 140 MB | |
| ten sessions in tabs | 221 MB | 237 MB | 184 MB | |
| twenty sessions | 195 MB | 234 MB | 182 MB | |
| thirty sessions | 182 MB | 232 MB | 181 MB | |
| four answers of ten seconds | 125 MB | 174 MB | 180 MB | **above 0.0.11**, its three turns go from 107 to 167 |
| twelve answers of ten seconds | 168 MB | 177 MB | 162 MB | |
| while the settings are open | 203 MB | 204 MB | 188 MB | |
| a minute later | 109 MB | 105 MB | 100 MB | |

## What is still heavier than in 0.0.11

A letter in a later message takes 0.3 ms more, and the sign that an agent works comes 2 ms later. Our own work for a step of the wheel over a long talk is
1.2 ms more; without a graphics card the whole step takes 190 ms, and that is still far too long. The engine at rest uses a tenth of a second more in an
hour. On a Mac four short answers are not settled. All of that is at work in [#750](https://github.com/naidx0/nova/issues/750).

Not measured yet: a PC with a graphics card.
