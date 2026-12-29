"""Export only the exact named walk pictures. Don't publish raw test artifacts."""
import json
import re
import shutil
import sys
from pathlib import Path

source, out = map(Path, sys.argv[1:])
pictures = ("Pair", "Sessions", "Message", "Reply", "Stream", "Permission",
            "Steer", "Stopped", "Offline", "Reconnected", "New", "Home", "Inbox",
            "Cleared", "Sessions", "Changes", "Logbook", "PairingLink", "Computers", "Camera")
names = {f"{number:02} {title}" for number, title in enumerate(pictures, 1)}
names.update(["22 Usage", "23 NewChat", "24 Report", "25 ReportStart", "26 Mail", "27 InboxActions", "21 ReportFailure", "21 UsageFailure"])
names.update(["28 Archive", "29 Scrolled", "21 ArchiveFailure"])
names.update(f"21 {step}Failure" for step in (*pictures, "Launch", "ColdStart", "Scan"))
for case in json.loads((source / "manifest.json").read_text()):
    for item in case["attachments"]:
        # XCTest appends a timestamp to the human-readable title. Matching a
        # prefix would publish e.g. a failed Sessions check as a successful one.
        match = re.match(r"^([0-9]{2} [A-Za-z]+)(?![A-Za-z0-9])", item["suggestedHumanReadableName"])
        if match and match[1] in names:
            filename = match[1].replace(" ", "-") + ".png"
            shutil.copyfile(source / item["exportedFileName"], out / filename)
