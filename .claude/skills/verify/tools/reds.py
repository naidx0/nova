#!/usr/bin/env python3
"""The reds of a run at GitHub, by job and by name. "known" are those of known-reds.txt beside this file: red without your change.
   reds.py <run id>     ends with 0 when no red is new"""
import json, os, re, subprocess, sys

def gh(path):
    done = subprocess.run(["gh", "api", path], capture_output=True, text=True)
    if done.returncode: sys.exit(done.stderr.strip() or f"GitHub did not answer for {path}")
    return done.stdout

if len(sys.argv) != 2 or not sys.argv[1].isdigit(): sys.exit(__doc__)
known = [l.strip() for l in open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "known-reds.txt"), encoding="utf8") if l.strip() and l[0] != "#"]
new = 0
for job in json.loads(gh(f"repos/naidx0/nova/actions/runs/{sys.argv[1]}/jobs?per_page=100"))["jobs"]:
    if job["status"] != "completed": print("==", job["name"][:100], "still runs"); continue
    if job["conclusion"] in ("success", "skipped") or job["name"] == "tells": continue
    log = re.sub(r"\x1b\[[0-9;]*m", "", gh(f"repos/naidx0/nova/actions/jobs/{job['id']}/logs"))
    ends = [l.split("Summary", 1)[1].strip() for l in log.splitlines() if "Summary [" in l]
    reds = {f"{a} {b}" for a, b in re.findall(r"\b(?:FAIL|TIMEOUT|SIGABRT|SIGSEGV|ABORT)(?:\s*\+\s*LEAK)?\s+\[[^\]]*\]\s+(?:\([^)]*\)\s+)?(\S+)\s+(\S+)", log)}
    print("==", job["name"][:100], job["conclusion"], "|", ends[-1] if ends else "ended before its tests: read its log")
    new += not reds
    for red in sorted(reds):
        old = any(k in red for k in known); new += not old
        print("   known" if old else "   NEW  ", red)
sys.exit(1 if new else 0)
