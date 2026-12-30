#!/bin/sh
# The second row of readings: run2.sh <Nova.exe> <a patch> . The patch goes the way of any file.
cd "$(dirname "$0")"
b() { python3 bench.py "$@"; }
echo '# the patch, 100 Mbit 20 ms'; b --file "$2" --ways stream
echo '# the patch, 10 Mbit 60 ms'; b --file "$2" --ways stream --line 10,60,0
echo '# 2 MB, 1 Mbit 300 ms, nothing lost: what others on the line wait for'; b --file "$1" --mb 2 --line 1,300,0 --ways today,polite,stream
echo '# whole file as gz, 10 Mbit 60 ms, once'; b --file "$1" --times 1 --ways gz --line 10,60,0
echo '# 8 MB, 10 Mbit 60 ms, the rest as long as the piece'; b --file "$1" --mb 8 --line 10,60,0 --ways polite
