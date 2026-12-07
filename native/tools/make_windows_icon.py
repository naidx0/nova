#!/usr/bin/env python3
"""Write native/app/resources/windows/nova.ico, the icon native/app/build.rs embeds in sequence.exe, from the same
Good Company icon (day tile) as the macOS Nova.icns (docs/brand/nova/app-icon, bundle_macos.py).

  python3 native/tools/make_windows_icon.py      # needs Pillow; rerun when the app icon art changes

Windows draws icons full-bleed, so nothing here uses the macOS grid margin: 16 to 32 come from the full-bleed optical
tiles (macos-32 is the 16 at 2x, macos-64 the 32 at 2x), and 40 to 256 from the 1024 plate cropped to its edges
(the 824/1024 grid). Each frame is a PNG; tests/windows_resource.rs checks the sizes."""
from pathlib import Path

NATIVE = Path(__file__).resolve().parents[1]
ART = NATIVE.parent / "docs" / "brand" / "nova" / "app-icon"
OUT = NATIVE / "app" / "resources" / "windows" / "nova.ico"
SIZES = (16, 20, 24, 32, 40, 48, 64, 256)  # build/windows_resource.rs SIZES
PLATE = (100, 100, 924, 924)  # the macOS 1024's plate: 824 px on the 1024 grid


def frames():
    from PIL import Image

    def art(px):
        return Image.open(ART / f"nova-icon-day-macos-{px}.png").convert("RGBA")

    plate = art(1024).crop(PLATE)
    out = []
    for px in SIZES:
        src = art(32) if px <= 16 else art(64) if px <= 32 else plate
        out.append(src.resize((px, px), Image.LANCZOS))
    return out


def write(path=OUT):
    imgs = frames()
    path.parent.mkdir(parents=True, exist_ok=True)
    # Pillow takes each size from append_images when one matches, so every frame keeps its own source art.
    imgs[-1].save(path, format="ICO", sizes=[i.size for i in imgs], append_images=imgs[:-1])
    return path


if __name__ == "__main__":
    print(write())
