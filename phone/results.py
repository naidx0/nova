"""Report incomplete simulator evidence until both sizes have published."""
import json
import sys
from pathlib import Path


def result(root, current):
    folder = root / current["commit"][:9]
    groups = {}
    for name, directory in [("pictures", folder), ("small", folder / "small"), ("large", folder / "large")]:
        path = directory / "result.json"
        if path.exists():
            entry = json.loads(path.read_text())
            if entry["run"] == current["run"] and entry["commit"] == current["commit"]:
                groups[name] = entry["result"]
    status = "pending"
    if "failure" in groups.values():
        status = "failure"
    elif len(groups) == 3 and set(groups.values()) == {"success"}:
        status = "success"
    return dict(current, result=status, groups=groups)


if __name__ == "__main__":
    root, source = map(Path, sys.argv[1:])
    latest = result(root, json.loads(source.read_text()))
    (root / "latest.json").write_text(json.dumps(latest) + "\n")
