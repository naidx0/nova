"""Export only the named walk pictures. Don't publish raw test artifacts."""
import json
import shutil
import sys
from pathlib import Path

source, out = map(Path, sys.argv[1:])
pictures = ("Pair", "Sessions", "Message", "Reply", "Stream", "Permission",
            "Steer", "Stopped", "Offline", "Reconnected", "New", "Home", "Inbox",
            "Cleared", "Sessions", "Changes", "Logbook", "PairingLink", "Computers", "PairFailure")
for case in json.loads((source / "manifest.json").read_text()):
    for item in case["attachments"]:
        for number, title in enumerate(pictures, 1):
            if item["suggestedHumanReadableName"].startswith(f"{number:02} {title}"):
                shutil.copyfile(source / item["exportedFileName"], out / f"{number:02}-{title}.png")
