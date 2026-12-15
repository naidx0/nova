#!/usr/bin/env python3
"""Crop the reference captures (.audit/max-refs/ref-NN.png) into brand/screens/ for the brand book's Screens page.

Every personal detail (account emails, the user's name, school files) is cropped away or covered before a file
leaves .audit/, so brand/screens/ is safe to commit. Run: python docs/design/v2/src/build_screens.py
"""
from pathlib import Path

from PIL import Image, ImageDraw

V2 = Path(__file__).resolve().parent.parent
REFS = V2.parent.parent.parent / ".audit" / "max-refs"
OUT = V2 / "brand" / "screens"
OUT.mkdir(parents=True, exist_ok=True)

# slug, source, crop box (None keeps the whole frame), rectangles to cover with a neutral redaction bar
SHOTS = [
    ("chrome-panel", "ref-01.png", (1370, 0, 1691, 290), []),
    ("chrome-menu", "ref-02.png", (170, 0, 490, 358), []),
    ("usage-menu", "ref-03.png", (40, 30, 440, 352), []),
    ("usage-limits", "ref-04.png", None, [(186, 66, 336, 86), (188, 216, 326, 236)]),
    ("tab-plan", "ref-05.png", None, []),
    ("composer-strip", "ref-06.png", None, []),
    ("checkpoints", "ref-07.png", None, []),
    ("tools-panels", "ref-08.png", (170, 0, 375, 470), []),
    ("overview", "ref-09.png", (90, 20, 985, 840), []),
    ("agent-details", "ref-10.png", (876, 0, 1247, 765), []),
    ("running", "ref-11.png", None, []),
    ("tools-grid", "ref-12.png", None, []),
    ("peer-dashboard", "ref-13.png", (0, 80, 1634, 884), []),
]

for slug, src, box, covers in SHOTS:
    im = Image.open(REFS / src).convert("RGB")
    d = ImageDraw.Draw(im)
    for x0, y0, x1, y1 in covers:
        bg = im.getpixel((max(x0 - 6, 0), y0))
        d.rectangle((x0, y0, x1, y1), fill=bg)
        d.rounded_rectangle((x0 + 2, y0 + 5, x0 + 2 + (x1 - x0) * 0.7, y1 - 5), radius=5, fill=(46, 46, 46))
    if box:
        im = im.crop(box)
    im.save(OUT / f"{slug}.png", optimize=True)
    print(f"{slug}.png {im.size[0]}x{im.size[1]}")
