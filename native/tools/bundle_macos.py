#!/usr/bin/env python3
"""Bundle the native app as Nova.app, unsigned: the release binary, Info.plist (app.sequence.next,
high resolution, the minimum macOS) and the app icon as Nova.icns from the Good Company icon (day tile) in
docs/brand/nova/app-icon (16/32/64 full-bleed; 128–1024 on the 824/1024 macOS grid). Pillow writes the .icns; it has not been opened on a Mac.

  python3 native/tools/bundle_macos.py                       # on a Mac: cargo build --release, then bundle
  python3 native/tools/bundle_macos.py --binary <sequence> --seqd <seqd> --out <temp dir>

The app runs `seqd` from beside its own binary (seq_shell::seqd_path), so the bundle carries both in Contents/MacOS.

Needs Pillow. Nothing here signs (docs/SIGNING.md)."""
import argparse
import os
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

NATIVE = Path(__file__).resolve().parents[1]
ROOT = NATIVE.parent
APP = "Nova.app"
NAME = "Nova"
BUNDLE_ID = "app.sequence.next"  # the Tauri app's identifier, so both open the same data folder
EXE = "sequence"
DAEMON = "seqd"
ICON = "Nova"
MIN_MACOS = "12.0"  # GPUI's Metal floor; builds here and in CI set MACOSX_DEPLOYMENT_TARGET to match
MACOS_PNG = ROOT / "docs" / "brand" / "nova" / "app-icon"


def version():
    text = (NATIVE / "Cargo.toml").read_text(encoding="utf-8")
    m = re.search(r'\[workspace\.package\][^\[]*?version\s*=\s*"([^"]+)"', text)
    return m.group(1) if m else "0.0.0"


def info_plist():
    v = version()
    return {
        "CFBundleDevelopmentRegion": "en",
        "CFBundleDisplayName": NAME,
        "CFBundleExecutable": EXE,
        "CFBundleIconFile": ICON,
        "CFBundleIdentifier": BUNDLE_ID,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": NAME,
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": v,
        "CFBundleVersion": v,
        "LSApplicationCategoryType": "public.app-category.developer-tools",
        "LSMinimumSystemVersion": MIN_MACOS,
        "NSHighResolutionCapable": True,
        "NSPrincipalClass": "NSApplication",
        "NSSupportsAutomaticGraphicsSwitching": True,
    }


def write_icns(path):
    from PIL import Image

    frames = []
    for px in (32, 64, 128, 256, 512, 1024):  # every size an .icns holds (16 and 32 at 2x included)
        src = MACOS_PNG / f"nova-icon-day-macos-{px}.png"
        frames.append(Image.open(src).convert("RGBA"))
    frames[-1].save(path, format="ICNS", append_images=frames[:-1])


def outside_temp(out):
    """A Nova.app anywhere but a temp dir is one macOS may open in place of ~/Applications/Nova.app (Nov 27 2026)."""
    if os.environ.get("GITHUB_ACTIONS") == "true":
        return False
    o = Path(out).resolve()
    return not any(o == t or t in o.parents for t in temp_roots())


def temp_roots():
    return {Path(tempfile.gettempdir()).resolve(), Path("/tmp").resolve()}


def bundle(binary, out, seqd):
    if outside_temp(out):
        sys.exit(f"{Path(out).resolve()} is not a temp dir: Nova.app is only bundled into one, so no stray copy is left for macOS to "
                 "open (sh scripts/release-local.sh bundles and zips it; sh scripts/install-local.sh installs it)")
    if not Path(seqd).is_file():
        sys.exit(f"no seqd at {seqd}: the app cannot run turns without it (cargo build --release -p sequence-daemon)")
    app = Path(out) / APP
    if app.exists():
        shutil.rmtree(app)
    (app / "Contents" / "MacOS").mkdir(parents=True)
    (app / "Contents" / "Resources").mkdir()
    exe = app / "Contents" / "MacOS" / EXE
    shutil.copyfile(binary, exe)
    exe.chmod(0o755)
    daemon = app / "Contents" / "MacOS" / DAEMON
    shutil.copyfile(seqd, daemon)
    daemon.chmod(0o755)
    (app / "Contents" / "Info.plist").write_bytes(plistlib.dumps(info_plist()))
    (app / "Contents" / "PkgInfo").write_bytes(b"APPL????")
    write_icns(app / "Contents" / "Resources" / f"{ICON}.icns")
    return app


def main():
    ap = argparse.ArgumentParser(description="Bundle the native app as Nova.app (unsigned).")
    ap.add_argument("--binary", type=Path, help="a built macOS `sequence` (default: cargo build --release here)")
    ap.add_argument("--seqd", type=Path, help="a built macOS `seqd` (default: target/release/seqd at the repo root)")
    ap.add_argument("--out", type=Path, help="a temp dir for Nova.app (default: a new one)")
    a = ap.parse_args()
    binary = a.binary
    if binary is None:
        if sys.platform != "darwin":
            sys.exit("building needs a Mac; pass --binary with a macOS build to bundle elsewhere")
        manifest = NATIVE / "Cargo.toml"
        env = {**os.environ, "MACOSX_DEPLOYMENT_TARGET": os.environ.get("MACOSX_DEPLOYMENT_TARGET") or MIN_MACOS}
        cmd = ["cargo", "build", "--release", "--locked", "--manifest-path", str(manifest), "-p", "sequence"]
        subprocess.run(cmd, check=True, env=env)
        binary = Path(os.environ.get("CARGO_TARGET_DIR") or NATIVE / "target") / "release" / EXE
    if not binary.is_file():
        sys.exit(f"no binary at {binary}")
    out = a.out or Path(tempfile.mkdtemp(prefix="nova-bundle-"))
    out.mkdir(parents=True, exist_ok=True)
    seqd = a.seqd or ROOT / "target" / "release" / DAEMON
    print(bundle(binary, out, seqd))


if __name__ == "__main__":
    main()
