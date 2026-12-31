# 0.0.11 beside 0.0.10 on Windows

Both are built in one job on one machine of GitHub (`windows-2025`, four processors, 15 GB, no graphics card) and tried by turns. The left
one is 0.0.10 with the measuring in it (27a7c101), the right one the code of 0.0.11 with the same measuring (e9a3e992 over 67ec20a7). The
scripts are `window/tests/starts.py` and those it calls. Such a number compares two versions, it does not say how long a person waits.
Run 52974170457, 31 December.

## Starting, and memory

| | 0.0.10 | 0.0.11 |
|---|---|---|
| First picture, a start after the first of the day | 322 ms | 326 ms |
| First picture, with 2,000 sessions | 369 ms | 357 ms |
| Starts whose first picture lacks nothing | 20 % | 100 % |
| From a key to its letter on the screen | 8.5 ms | 8.6 ms |
| Memory of the window, right after the start | 105 MB | 88 MB |
| The same with 2,000 sessions | 135 MB | 105 MB |
| 12 seconds after the start | 130 MB | 100 MB |
| Ten sessions open in tabs | 169 MB | 134 MB |
| A minute after 30 sessions were opened and closed | 171 MB | 128 MB |
| Five pages open, all of Nova with the web engine | 453 MB | 421 MB |
| A minute after they were closed | 122 MB | 110 MB |

On a Mac the window needs 0 to 15 MB less while one works and the same at rest.

## Scrolling a page in Nova while four agents work

A page as long as a chat, in Nova and in Edge itself, 16 and 15 rounds. "Late" is a picture that came after its time, "uneven" how far a step
is from the one before it, in px, for 95 of 100 steps.

| | 0.0.10 | 0.0.11 | Edge, no agents |
|---|---|---|---|
| Wheel: late pictures | 244 of 5,498 (4.4 %) | 0 of 5,361 | 1 of 5,363 |
| Wheel: uneven, the middle of the rounds | 17.5 | 2 | 2 |
| Wheel, fast: late pictures | 58 of 4,722 (1.2 %) | 3 of 4,430 | 0 of 4,429 |
| Wheel, fast: uneven, the middle of the rounds | 109 | 11 | 8 |
| Touchpad: late pictures | 53 of 4,770 (1.1 %) | 0 of 4,492 | 0 of 4,492 |

Without agents at work the three are the same.

## What this does not say

- Nothing about an engine at rest. The pretend engine of 0.0.10 knows only the quick clocks of the tests, so its hour of rest is no real one.
- Nothing about the bar at the side of a page: the script does not take hold of it in Nova.
- Nothing about a computer with a graphics card, and nothing about real agents.
- The scrolling was stopped at the limit of 90 minutes for a job, in the 16th round.
