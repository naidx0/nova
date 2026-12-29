"""Verify the staged asset catalog, including the desktop vectors it links to."""
import json
import sys
from pathlib import Path
from xml.etree import ElementTree


def check(catalog):
    for entry in sorted(catalog.glob("*.imageset")):
        contents = json.loads((entry / "Contents.json").read_text())
        for image in contents["images"]:
            if not image.get("filename"):
                continue
            file = entry / image["filename"]
            if not file.is_file():
                raise SystemExit(f"Missing staged artwork {file.name}")
            if file.suffix == ".svg":
                root = ElementTree.parse(file).getroot()
                _, _, width, height = map(float, root.attrib["viewBox"].replace(",", " ").split())
                if width <= 0 or height <= 0:
                    raise SystemExit(f"Empty vector canvas {file.name}")


if __name__ == "__main__":
    check(Path(sys.argv[1]))
