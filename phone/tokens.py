"""Keep the iOS palette and corner radii tied to the native desktop sources."""
from pathlib import Path
import re
import sys

root = Path(__file__).resolve().parent
source = (root.parent / "window/src/tokens.css").read_text()
output = root / "App/Views/Ink.swift"
colors = {
    "night": "navigation", "page": "page", "raised": "raised",
    "ultra": "black-frame", "blackRaised": "black-raised", "blackChosen": "black-chosen",
    "words": "words", "words3": "words3", "answer": "answer", "quiet": "nav-meta", "step": "step",
    "navQuiet": "nav-quiet", "navName": "nav-name", "navWorking": "nav-working",
    "working": "good", "ask": "ask", "stopped": "stopped", "onWhite": "on-white",
    "linear": "linear", "sentry": "sentry", "claude": "claude", "codex": "codex", "grok": "grok",
}
radii = {"pane": "r-pane", "box": "r-box", "row": "r-row"}


def value(token, pattern):
    match = re.search(r"--" + token + r":\s*" + pattern + r";", source)
    if not match:
        raise SystemExit(f"Missing or unsupported --{token} in tokens.css")
    return match[1]


lines = [
    "// Generated from window/src/tokens.css by python3 phone/tokens.py --write.",
    "// Use the system's Dynamic Type and Liquid Glass for native controls.",
    "import SwiftUI", "", "enum Ink {"
]
for name, token in colors.items():
    red, green, blue = bytes.fromhex(value(token, r"#([a-fA-F0-9]{6})"))
    lines.append(f"    static let {name} = Color(red: {red}/255, green: {green}/255, blue: {blue}/255)")
for name, token in radii.items():
    points = value(token, r"(\d+)px")
    lines.append(f"    static let {name}Radius: CGFloat = {points}")
swift = "\n".join(lines + ["}", ""])
if sys.argv[1:] == ["--write"]:
    output.write_text(swift)
elif not output.exists() or output.read_text() != swift:
    raise SystemExit("Phone tokens differ from desktop. Run python3 phone/tokens.py --write.")
