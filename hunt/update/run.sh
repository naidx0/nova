#!/bin/sh
# All readings of hunt/REPORT.md, one after another. run.sh <Nova.exe>
cd "$(dirname "$0")"
b() { python3 bench.py --file "$FILE" "$@"; }
FILE=$1
echo '# in its place already: memory and writes, whole file'; b --ways place,placed
echo '# whole file, 100 Mbit 20 ms'; b --ways stream,gz
echo '# 16 MB, 100 Mbit 20 ms'; b --mb 16 --ways today,norest
echo '# 8 MB, 10 Mbit 60 ms'; b --mb 8 --line 10,60,0 --ways today,stream,gz
echo '# 3 MB, 1 Mbit 300 ms, 1 % lost'; b --mb 3 --line 1,300,1 --ways today,stream,gz
echo '# 8 MB, broken off after 5 MB'; b --mb 8 --cut 5000000 --ways today,again,stream
echo '# whole file, today, once: is it as many times as long?'; b --times 1 --ways today
