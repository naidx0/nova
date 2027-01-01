# 0.0.12 beside 0.0.11 on Windows

Both are built in one job on one machine of GitHub (`windows-2025`, four processors, no graphics card) and tried by turns: the left one is
0.0.11 as it went out (0c81179e), the right one the base of 0.0.12. The scripts are `window/tests/starts.py` and those it calls. Such a
number compares two versions, it does not say how long a person waits.

A first look at step 7 (55b075620), so that what became slower or heavier is known while there is time to mend it. The one that counts is
measured on the last whole.

## Step 7, run [53055334014](https://github.com/naidx0/nova/actions/runs/53055334014)

What got worse, and what was done about it. All is the middle of twenty starts or of three rounds.

| | 0.0.11 | step 7 | |
|---|---|---|---|
| The very first start, until the first whole picture | 900 ms | 21,992 ms | the finished shaders of the ribbon were missing, mended in step 8 |
| A later start | 539 ms | 728 ms | the same |
| A later start with 2,000 sessions | 445 ms | 457 ms | |
| A key until its letter is seen | 8.4 ms | 9.4 ms | |
| Memory of the window 12 s after the start | 100 MB | 193 MB | the same |
| after thirty sessions in tabs, all closed | 130 MB | 139 MB | |
| a minute after the settings were open | 127 MB | 154 MB | to be measured again with the finished shaders |
| Words that stream, pictures in one round | 183.0 | 184.5 | |
| At rest for an hour, in front, processor of the window | 7.9 s | 8.2 s | |
| At rest for an hour, in front, processor of the engine | 0.36 s | 0.80 s | lane 1 looks for it |
| the same, what the engine writes | 247 KB | 5,188 KB | the same |
| At rest beside a terminal, pictures a minute | 7 | 44 | the same |
| At rest beside a program with a server, pictures a minute | 8 | 86 | the same |
| Five pages, one in sight, after half an hour, reserved by all of them | 11 programs | 9 programs | two fewer |

## Step 9, run [53066152162](https://github.com/naidx0/nova/actions/runs/53066152162)

With the finished shaders in it the start is as quick as that of 0.0.11 again. What is left: about ten megabytes of memory in long use, and
pictures that nobody needs while a terminal or a program with a server is open.

| | 0.0.11 | step 9 | |
|---|---|---|---|
| The very first start, until the first picture | 491 ms | 494 ms | as before |
| the same, until the first whole picture | 545 ms | 557 ms | |
| A later start | 327 ms | 331 ms | |
| A later start with 2,000 sessions | 346 ms | 355 ms | one of twenty had a first picture that was not whole, before none |
| A key until its letter is seen | 7.9 ms | 8.1 ms | |
| Memory of the window after a start | 88 MB | 91 MB | |
| the same with 2,000 sessions | 105 MB | 112 MB | |
| after thirty sessions in tabs, all closed | 127 MB | 138 MB | |
| after twelve answers, its tab closed | 129 MB | 133 MB | |
| while the settings are open | 138 MB | 159 MB | |
| a minute after they were open | 127 MB | 146 MB | step 7: 154 |
| At rest for an hour, in front, processor of the engine | 0.59 s | 0.39 s | step 7: 0.80 |
| the same, what the engine writes | 5,435 KB | 247 KB | once in an hour, in the one or the other |
| At rest for an hour, in front, processor of the window | 6.2 s | 6.0 s | |
| At rest beside a terminal, pictures a minute | 7 | 35 | lane 1 looks for it |
| the same, processor of the window in an hour | 4.9 s | 6.0 s | the same |
| At rest beside a program with a server, pictures a minute | 9 | 90 | the same |
| the same, processor of the window in an hour | 5.4 s | 9.4 s | the same |

## At rest, with the mend that came home with step 11 (be60723ee, run [53070862991](https://github.com/naidx0/nova/actions/runs/53070862991))

Each pair is 0.0.11 and then ours, out of one job. The two columns are two jobs on two machines, so only a pair can be compared.

| In one watched minute | Before the mend (step 7, run 53055334014) | With it |
|---|---|---|
| pictures, the window in front | 8, 10 | 9, 8 |
| pictures, beside a terminal | 7, 44 | 6, 6 |
| pictures, beside a server | 8, 86 | 8, 7 |
| processor of the window, beside a terminal | 6.3 s, 8.7 s | 4.1 s, 4.1 s |
| processor of the window, beside a server | 7.0 s, 13.0 s | 5.5 s, 4.5 s |

What the engine writes at rest is `brain.db`, in which Nova searches its talks: about a minute after a new talk it takes that talk in, 21 pages in one moment, once. In a watched minute reckoned up to an hour that looks like much, in both versions.

## Step 11, run [53079662631](https://github.com/naidx0/nova/actions/runs/53079662631)

Each row is 0.0.11 and then step 11 out of one job, twenty starts each, by turns. Six of the eight parts stand here. The one with pages that are scrolled ran into the ninety minutes of a job in its last round of pictures, so its table is missing and the numbers are added up from its log, 45 films of each kind. The two others, the first key and 2,000 sessions in the list, ended by a fault of the tool and not of Nova: both versions were built into one folder, and the one got the build script of the other. That is mended, and they are asked for again with the last head.

| | 0.0.11 | step 11 | |
|---|---|---|---|
| The very first start, until the first picture | 754 ms | 764 ms | another machine than that of step 9, so only the pair counts |
| the same, until the first whole picture | 817 ms | 855 ms | |
| A later start | 535 ms | 542 ms | |
| The very first start with 2,000 sessions | 789 ms | 790 ms | |
| A later start with 2,000 sessions | 564 ms | 586 ms | |
| A key until its letter is seen | 8.8 ms | 9.2 ms | |
| Memory of the window after a start | 87 MB | 85 MB | |
| the same with 2,000 sessions | 88 MB | 91 MB | |
| twelve seconds after it, all of it counted | 98 MB | 104 MB | |
| after thirty sessions in tabs, all closed | 128 MB | 137 MB | |
| after twelve answers, its tab closed | 130 MB | 132 MB | |
| while the settings are open | 139 MB | 153 MB | |
| a minute after they were open | 129 MB | 141 MB | |
| Words that stream, pictures in one round | 188 | 188.5 | |
| the same, the middle picture | 1.89 ms | 2.02 ms | |
| the same, 19 of 20 within | 3.27 ms | 3.34 ms | |
| the same, seconds of its four processors that the window took in eight seconds of words | 13.7 s | 14.1 s | without a graphics card, so most of it is drawing |
| A page that is scrolled while four agents work, pictures that came late | 3 of 14,283 | 15 of 14,291 | each by one picture |
| the same while nobody works | 0 of 14,283 | 0 of 14,271 | Edge: 0 of 14,280 |
| Five pages, one in sight, after half an hour, all memory of Nova and its pages | 290 MB | 282 MB | two of the five pages were let go of |
| the same, reserved by the pages | 377 MB | 271 MB | |
| The five pages open | 430 MB | 420 MB | |
| A minute after all were closed | 121 MB | 117 MB | |

At rest, one hour reckoned out of a watched minute, 158 programs running:

| | Processor of the window, 0.0.11 | step 11 | Processor of the engine, 0.0.11 | step 11 |
|---|---|---|---|---|
| The window in front | 7.7 s | 7.2 s | 0.70 s | 0.61 s |
| The window behind others | 4.6 s | 5.0 s | 0.26 s | 0.26 s |
| Put away | 0.3 s | 0.4 s | 0.33 s | 0.35 s |
| Shut, the engine alone | | | 0.43 s | 0.57 s |
| Beside a terminal | 5.8 s | 6.1 s | 0.69 s | 0.69 s |
| Beside a program with a server | 6.6 s | 5.6 s | 0.78 s | 0.86 s |

What it says: the start, a key and words that stream are as quick as in 0.0.11, within a few of a hundred. At rest nothing is left of what step 9 had too much. Pages take less. One picture in a thousand comes late while a page is scrolled beside four agents at work, before it was one in five thousand: nobody sees that, but it is written down. **What is open: the window holds 6 to 14 MB more in long use**, most of it in many small pieces. That is the first thing to look at in the version after.

## The head of 0.0.12, a997ab370

Run [53095087331](https://github.com/naidx0/nova/actions/runs/53095087331), eight jobs, each row 0.0.11 and then the head out of one job. The two parts that failed with step 11 through the tool, the first key and the list with 2,000 sessions, are among them, with the tool mended. The page that is scrolled has fourteen rounds in place of twenty, so that its job ends in time. Another machine than that of step 11, so only the pairs count.

| | 0.0.11 | 0.0.12 | |
|---|---|---|---|
| The very first start, until the first picture | 382 ms | 387 ms | twenty each, by turns |
| the same, until the first whole picture | 431 ms | 441 ms | |
| A later start | 238 ms | 242 ms | |
| A later start with 2,000 sessions | 258 ms | 269 ms | |
| A key until its letter is seen | 7.4 ms | 7.4 ms | |
| From Enter until the first word, the first message of a session | 223, 108 and 271 ms | 206, 103 and 241 ms | no git, a small project, one with 20,000 files |
| the same, the third message | 65, 73 and 92 ms | 75, 82 and 94 ms | the first two are one picture later |
| A letter in the box of a new session, the window's own work | 3.6 to 4.4 ms | 4.7 to 5.4 ms | |
| the same in a talk | 1.6 ms | 1.9 ms | |
| Memory of the window twelve seconds after a start | 97 MB | 104 MB | |
| after thirty sessions in tabs, all closed | 127 MB | 138 MB | |
| after twelve answers, its tab closed | 129 MB | 132 MB | |
| while the settings are open | 137 MB | 154 MB | |
| a minute after they were open | 128 MB | 144 MB | |
| A list of 2,000 sessions beside a new tab, one picture while it is scrolled | 129 ms | 170 ms | without a graphics card. Of that 10.5 and 17.7 ms are the window's own work |
| the same, one session changes | 218 ms | 191 ms | own work 50 and 43 ms |
| the same, fifty change at once | 215 ms | 187 ms | own work 61 and 54 ms |

Words that stream, twenty rounds of eight seconds with the same answer, by turns:

| | 0.0.11 | 0.0.12 |
|---|---|---|
| Pictures in eight seconds | 182 | 184 |
| The window's own work for one of them, the middle | 2.50 ms | 2.69 ms |
| the same, 19 of 20 are within | 4.44 ms | 4.73 ms |
| Processor of the window in these eight seconds | 17.33 s | 18.02 s |
| Processor of the engine in them | 0.37 s | 0.48 s |

The processor of the window is that of a machine without a graphics card: nearly all of it is Windows drawing with its own program.

A page that is scrolled, fifteen rounds with the wheel, the wheel turned fast and a touchpad, pictures that came late:

| | 0.0.11 | 0.0.12 | Edge on the same machine |
|---|---|---|---|
| Nothing else goes on | 0 of 14,284 | 0 of 14,279 | 0 of 14,278 |
| Four agents work beside it | 3 of 14,292 | 6 of 14,279 | |

Five pages in the browser, three runs each, all programs of Nova together and what WebView2 reserves of it:

| Moment | All of Nova, 0.0.11 | 0.0.12 | Reserved by the pages, 0.0.11 | 0.0.12 |
|---|---|---|---|---|
| After the start | 121 MB | 129 MB | 0 MB | 0 MB |
| Five pages open | 424 MB | 419 MB | 423 MB | 416 MB |
| One in sight, a minute later | 346 MB | 351 MB | 371 MB | 366 MB |
| One in sight, after half an hour | 292 MB | 282 MB | 377 MB | 269 MB |
| The five asleep | 75 MB | 79 MB | 380 MB | 269 MB |
| All closed, a minute later | 121 MB | 78 MB | 116 MB | 110 MB |

At rest, one hour reckoned out of a watched minute, 155 programs running:

| | Processor of the window, 0.0.11 | 0.0.12 | Processor of the engine, 0.0.11 | 0.0.12 |
|---|---|---|---|---|
| The window in front | 5.2 s | 5.2 s | 0.33 s | 0.54 s |
| The window behind others | 3.1 s | 3.2 s | 0.24 s | 0.24 s |
| Put away | 0.2 s | 0.3 s | 0.27 s | 0.28 s |
| Shut, the engine alone | | | 0.37 s | 0.42 s |
| Beside a terminal | 3.7 s | 3.5 s | 0.63 s | 0.68 s |
| Beside a program with a server | 3.7 s | 3.9 s | 0.75 s | 0.81 s |

**Where the list beside a new tab lost time:** the new tab went through all sessions for each picture of the window. Mended for the version after (50a47781f): 12.4 to 8.4 ms of own work in the test build, 3.9 to 3.0 in one as people have it.

**Where the memory goes:** not into what Nova keeps. Of the 7 MB after a start 5 are pieces of 64 KB, 478 in place of 401, and of the 16 MB after the settings 12 are such pieces, 763 in place of 584. They come in one moment, when something is drawn for the first time, and stay. This machine has no graphics card, so Windows draws with its own program and translates each of our drawing programs into one for the processor. The head of the settings has a ribbon since this version, and that is such a program. With a graphics card its driver does this, and how much that takes was not measured here.
