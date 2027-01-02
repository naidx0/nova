# 0.0.13 beside 0.0.12 and 0.0.11 on Windows and on a Mac

Three versions, always in one job or in one sitting on one computer: 0.0.11 as it went out (0c81179e), 0.0.12 as it went out (a997ab370) and the
head from which 0.0.13 was packed (6f451d07c). GitHub's Windows is `windows-2025` with four processors and no graphics card. The scripts are
`window/tests/starts.py` and those it calls. Such a number compares versions, it does not say how long a person waits. What a person waits for is in
the second part: two computers of the kind that people have, one with a graphics card under Windows 11 and a Mac with an M5.

## GitHub's Windows without a graphics card, run [53143425696](https://github.com/naidx0/nova/actions/runs/53143425696)

The command: `Test: windows:start:--begins 0c81179e,a997ab370` and the same with `--holds`, `--rest`, `--streams` and `--list`, on `naid/measured-0.0.13-three`.
A start is the middle of twenty, memory with ten sessions the middle of three rounds, a first word the middle of its rounds.
An hour at rest is counted over one minute and told for sixty.

| | 0.0.11 | 0.0.12 | 0.0.13 | |
|---|---|---|---|---|
| The very first start, until the first picture | 506 ms | 515 ms | 314 ms | |
| the same, until the first whole picture | 563 ms | 579 ms | 386 ms | |
| A later start | 345 ms | 348 ms | 153 ms | |
| A later start with 2,000 sessions | 368 ms | 383 ms | 200 ms | |
| A later start, processor | 0.72 s | 0.73 s | 0.28 s | |
| A key until its picture | 8.0 ms | 8.3 ms | 8.1 ms | |
| Memory of the window 12 s after the start | 97 MB | 106 MB | 77 MB | |
| ten sessions in tabs | 131 MB | 143 MB | 112 MB | |
| those tabs closed again | 127 MB | 137 MB | 106 MB | |
| after twelve answers | 131 MB | 136 MB | 109 MB | |
| while the settings are open | 138 MB | 153 MB | 118 MB | |
| a minute after they were open | 127 MB | 142 MB | 107 MB | |
| First word, first message, a folder without git | 314 ms | 270 ms | 113 ms | |
| First word, first message, a small project | 160 ms | 124 ms | 84 ms | |
| First word, first message, 20,000 files | 299 ms | 262 ms | 135 ms | |
| First word, third message, a small project | 85 ms | 89 ms | 66 ms | |
| A letter in the box of a talk, first message | 4.0 ms | 4.7 ms | 3.7 ms | |
| the same, third message | 1.7 ms | 2.0 ms | 2.0 ms | **still above 0.0.11** |
| The sign that it works, third message | 9.7 ms | 11.8 ms | 13.5 ms | **above both** |
| Words that stream, our own work in one picture | 1.73 ms | 1.83 ms | 1.84 ms | **still above 0.0.11** |
| the same, processor of the window in one round | 13.6 s | 14.4 s | 14.0 s | **still above 0.0.11** |
| List of 2,000 beside a new tab, a step of the wheel | 103.0 ms | 133.8 ms | 128.7 ms | **still above 0.0.11** |
| the same, our own work in it | 9.0 ms | 14.6 ms | 6.2 ms | |
| the same, one session changes | 176.8 ms | 152.4 ms | 148.5 ms | |
| the same, fifty change | 173.7 ms | 151.4 ms | 145.2 ms | |
| An hour with nothing to do, window in front, its processor | 8.5 s | 8.4 s | 8.2 s | |
| the same, behind another window | 5.0 s | 5.1 s | 5.1 s | |
| the same, put away | 0.3 s | 0.4 s | 0.3 s | |
| the same, beside a terminal | 5.7 s | 6.9 s | 5.4 s | |
| the same, beside a server that runs | 7.3 s | 6.0 s | 5.9 s | |
| the same, processor of the engine, window in front | 0.7 s | 0.7 s | 0.8 s | |
| the same, processor of the engine, window shut | 0.5 s | 0.7 s | 0.6 s | |
| The published `Nova.exe` | 148.5 MB | 161.4 MB | 165.0 MB | **above both**, 0.0.10 had 169.3 |

## A PC with a graphics card (RTX 2060 Super, Windows 11)

Measured by the lead on that computer on 1 January, 13:27Z and 13:40Z ([#750](https://github.com/naidx0/nova/issues/750), [#749](https://github.com/naidx0/nova/issues/749)).

| | 0.0.11 | 0.0.12 | 0.0.13 |
|---|---|---|---|
| The very first start, until the first picture | 595 ms | 597 ms | 564 ms |
| A later start | 333 ms | 339 ms | 311 ms |
| A later start with 2,000 sessions | 343 ms | 340 ms | 319 ms |
| A key until its picture | 4.6 ms | 4.5 ms | 4.6 ms |
| Memory of the window 12 s after the start | 135 MB | 141 MB | 127 MB |
| the first new tab | 144 MB | 189 MB | 138 MB |
| a session with a table, code and a diagram, 10 s later | 147 MB | 189 MB | 142 MB |
| ten sessions in tabs, 10 s later | 155 MB | 200 MB | 147 MB |
| those tabs closed again | 157 MB | 200 MB | 150 MB |
| while the settings are open | 186 MB | 218 MB | 174 MB |
| and shut | 154 MB | 194 MB | 146 MB |

About 160 of the 311 ms of a start are the driver of the card. So the start that takes less than half stands for a computer without a card, and only there.

## A Mac (M5)

Two turns on the same Mac, 14:05Z. Where two numbers stand they are the two turns.

| | 0.0.11 | 0.0.12 | 0.0.13 | |
|---|---|---|---|---|
| Memory of the window 12 s after the start | 138, 139 MB | 145, 145 MB | 139, 138 MB | |
| ten sessions in tabs | 224, 180 MB | 256, 208 MB | 206, 242 MB | does not stand still |
| twenty sessions | 183, 184 MB | 216, 255 MB | 196, 238 MB | **above 0.0.11** |
| thirty sessions | 198, 219 MB | 253, 254 MB | 238, 198 MB | does not stand still |
| those tabs closed again, six times | 105 to 122 MB | 120 to 125 MB | 108 to 110 MB | |
| the settings shut again | 130, 125 MB | 118, 138 MB | 110, 114 MB | |
| a minute later | 105, 103 MB | 83, 107 MB | 81, 80 MB | |

## What is still heavier than in 0.0.11

The wheel over a long list where no graphics card draws, and many tabs that were opened one after the other on a Mac. Both are at work for the version
after ([#750](https://github.com/naidx0/nova/issues/750)). The sign that an agent works comes up to 4 ms later than in 0.0.11, a letter in a later
message 0.3 ms, and while words stream the window works 3 % more. The program for Windows is 16.5 MB larger. What those hold is not looked into yet.
