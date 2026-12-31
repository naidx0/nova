# 0.0.12 beside 0.0.11 on Windows

Both are built in one job on one machine of GitHub (`windows-2025`, four processors, no graphics card) and tried by turns: the left one is
0.0.11 as it went out (0c81179e), the right one the base of 0.0.12. The scripts are `window/tests/starts.py` and those it calls. Such a
number compares two versions, it does not say how long a person waits.

A first look at step 7 (55b075620), so that what became slower or heavier is known while there is time to mend it. The one that counts is
measured on the last whole.
