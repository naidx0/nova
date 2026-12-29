"""Validate the real archive drag separately from the streaming measurements."""
import json
import math
from pathlib import Path
import sys


def check(path):
    try:
        report = json.loads(path.read_text())
    except (OSError, ValueError):
        sys.exit("Missing or invalid scroll.json")
    fields = ("messages", "gestures", "points", "frames", "mainThreadCPUP95MS",
              "displayIntervalP95MS", "maxIntervalMS")
    for key in fields:
        value = report.get(key) if isinstance(report, dict) else None
        if type(value) not in (int, float) or not math.isfinite(value) or value <= 0:
            print("Missing or invalid scroll measurement", key)
            return False

    print("Archive scroll")
    for key in fields:
        print(key, report[key])
    return (report["messages"] == 2000 and report["gestures"] >= 1 and report["frames"] >= 20
            and report["mainThreadCPUP95MS"] < 8
            and report["displayIntervalP95MS"] <= report["maxIntervalMS"] <= 33)


if __name__ == "__main__":
    sys.exit(0 if check(Path(sys.argv[1])) else 1)
