"""Verify a staged asset catalog. Run python3 phone/check-assets.py --sync to refresh Nova's templates."""
import argparse
import json
from pathlib import Path
from xml.etree import ElementTree


PHONE = Path(__file__).resolve().parent
DESKTOP = ("chat", "chat-new", "usage", "settings", "inbox", "computer", "monitor",
           "terminal", "folder", "stop", "cell-asks", "cell-done", "cell-error")


def desktop_svg(name):
    # These are the drawings selected in window/build.rs. For Xcode, make the size and paint
    # explicit on each shape. The iOS template supplies the color at the point of use.
    source = "carbon/email.svg" if name == "inbox" else f"own/{name}.svg"
    root = ElementTree.parse(PHONE.parent / "window/icons" / source).getroot()
    box = root.attrib.pop("viewBox")
    _, _, width, height = box.split()
    icon = ElementTree.Element("svg", xmlns="http://www.w3.org/2000/svg", width=width, height=height, viewBox=box)
    if name == "inbox":
        icon.append(ElementTree.Comment(" IBM Carbon email, Apache-2.0. Sizing and paint made explicit for iOS. "))
    allowed = {"d", "x", "y", "width", "height", "rx", "fill", "fill-rule", "stroke",
               "stroke-width", "stroke-linecap", "stroke-linejoin"}
    for shape in root:
        tag = shape.tag.rsplit("}", 1)[-1]
        paint = {**root.attrib, **shape.attrib}
        if tag not in ("path", "rect") or len(shape) or paint.keys() - allowed:
            raise SystemExit(f"Check Xcode support for new SVG features in {source}")
        paint.setdefault("stroke", "none")
        for key in ("fill", "stroke"):
            if paint.get(key) not in ("none", "currentColor"):
                raise SystemExit(f"Unexpected or missing {key} in {source}")
            if paint[key] == "currentColor":
                paint[key] = "#000000"
        ElementTree.SubElement(icon, tag, paint)
    return ElementTree.tostring(icon, encoding="unicode") + "\n"


def sync(catalog):
    for name in DESKTOP:
        entry = catalog / f"nova-{name}.imageset"
        entry.mkdir(exist_ok=True)
        contents = {
            "images": [{"filename": f"{name}.svg", "idiom": "universal"}],
            "info": {"author": "xcode", "version": 1},
            "properties": {"preserves-vector-representation": True, "template-rendering-intent": "template"},
        }
        (entry / "Contents.json").write_text(json.dumps(contents, indent=2) + "\n")
        (entry / f"{name}.svg").write_text(desktop_svg(name))


def check(catalog):
    for name in DESKTOP:
        entry = catalog / f"nova-{name}.imageset"
        if not entry.is_dir():
            raise SystemExit(f"Missing desktop icon {entry.name}")
        contents = json.loads((entry / "Contents.json").read_text())
        if contents["images"] != [{"filename": f"{name}.svg", "idiom": "universal"}]:
            raise SystemExit(f"Expected a single universal vector for {entry.name}")
        properties = contents.get("properties", {})
        if not properties.get("preserves-vector-representation") or properties.get("template-rendering-intent") != "template":
            raise SystemExit(f"Expected a scalable template for {entry.name}")
        if (entry / f"{name}.svg").read_text() != desktop_svg(name):
            raise SystemExit(f"Stale desktop icon {entry.name}. Run python3 phone/check-assets.py --sync")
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
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("catalog", type=Path, nargs="?", default=PHONE / "App/Assets.xcassets")
    parser.add_argument("--sync", action="store_true")
    args = parser.parse_args()
    if args.sync:
        sync(args.catalog)
    check(args.catalog)
