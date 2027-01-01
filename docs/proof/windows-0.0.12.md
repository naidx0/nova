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

## Step 9

Asked for again on step 9, with the finished shaders in it: the start, what is held and what runs at rest.
