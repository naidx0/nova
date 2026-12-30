#!/bin/sh
# Name, memory and age of Nova and of all that it started and that is still there, on a Mac and on Linux:
#   sh tools/started.sh
# Memory is what the activity monitor of a Mac shows; on Linux with what is shared. Only names, never the words behind them.
# Pages are not in it on a Mac: there the system starts them, and not Nova.
{
    top -l 1 -stats pid,mem 2>/dev/null | awk '$1 ~ /^[0-9]+\*?$/ { print "memory", $1 + 0, $2 }'
    ps -axo pid=,ppid=,etime=,rss=,args= | awk '{ print "program", $0 }'
} | awk '
function last(path) { sub(/^.*\//, "", path); return path }
function mb(it, n) { n = it + 0; return it ~ /G/ ? n * 1024 : it ~ /K/ ? n / 1024 : it ~ /B/ ? n / 1048576 : n }
# How far below Nova it stands, 0 when it does not.
function below(id, n) { for (n = 1; id > 1 && n < 40; n++) { if (id in nova) return n; id = parent[id] } return 0 }
$1 == "memory" { held[$2] = mb($3); next }
{
    id = $2; parent[id] = $3; age[id] = $4; there[id] = $5 / 1024; name[id] = last($6); order[++count] = id
    if (name[id] ~ /^[Nn]ova(-host|-window)?$/) {
        nova[id] = 1
        name[id] = $7 == "host" || (name[id] ~ /-host$/ && $7 != "mcp") ? "Nova, its engine" : $7 == "mcp" ? "Nova, tools of an agent" : "Nova, its window"
    } else if (name[id] ~ /^(node|bun|deno|python[0-9.]*|sh|bash|zsh)$/ && $7 != "" && $7 !~ /^-/) name[id] = name[id] " " last($7)
}
END {
    printf "%-40s %10s %14s\n", "name", "MB", "age"
    for (n = 1; n <= count; n++) {
        id = order[n]
        if (!below(id)) continue
        size = id in held ? held[id] : there[id]; sum += size; all++
        printf "%-40s %10.1f %14s\n", substr(name[id], 1, 40), size, age[id]
    }
    printf "%-40s %10.1f\n", all + 0 " programs", sum
}'
