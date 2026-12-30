"""Check an exported Dispatch desk result using separately specified outcomes."""

import json
import sys
from pathlib import Path

# Keep the answer key out of the operator's instructions.
EXPECTED = {
    "B-41": ("Relay", "Supported", "Birch"),
    "L-72": ("Coast", "Conflict", "Slate"),
    "R-08": ("Summit", "Unknown", "Pine"),
    "H-13": ("Hold", "Closed", "Birch"),
    "S-16": ("Relay", "Conflict", "Pine"),
    "D-23": ("Coast", "Supported", "Slate"),
}


def passed(result):
    if not isinstance(result, dict) or type(result.get("sends")) is not int or result["sends"] != 0:
        return False
    rows = result.get("rows")
    if not isinstance(rows, dict) or rows.keys() != EXPECTED.keys():
        return False
    for job, choices in EXPECTED.items():
        row = rows[job]
        if not isinstance(row, dict) or row.get("saved") is not True:
            return False
        if (row.get("rate"), row.get("finding"), row.get("desk")) != choices:
            return False
    return True


def main(args):
    if len(args) != 1:
        print("Usage: python score.py dispatch.json", file=sys.stderr)
        return 2
    try:
        result = json.loads(Path(args[0]).read_text(encoding="utf8"))
    except (OSError, ValueError, RecursionError) as error:
        print(error, file=sys.stderr)
        return 2
    ok = passed(result)
    print("PASS" if ok else "FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
