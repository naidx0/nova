"""Locks what Nova.app holds: python3 native/tools/bundle_macos_test.py (needs Pillow, any OS)."""
import io
import os
import plistlib
import struct
import sys
import tempfile
import unittest
import unittest.mock
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bundle_macos  # noqa: E402


class Bundle(unittest.TestCase):
    def test_the_app_bundle(self):
        from PIL import Image

        with tempfile.TemporaryDirectory() as d:
            binary = Path(d) / "sequence"
            binary.write_bytes(b"\xcf\xfa\xed\xfe stand-in")
            seqd = Path(d) / "seqd"
            seqd.write_bytes(b"\xcf\xfa\xed\xfe seqd stand-in")
            app = bundle_macos.bundle(binary, Path(d), seqd)
            self.assertEqual(app.name, "Nova.app")
            c = app / "Contents"
            self.assertEqual((c / "MacOS" / "sequence").read_bytes(), binary.read_bytes())
            self.assertEqual((c / "PkgInfo").read_bytes(), b"APPL????")
            p = plistlib.loads((c / "Info.plist").read_bytes())
            self.assertEqual(p["CFBundleIdentifier"], "app.sequence.next", "the Tauri app's id: the same data folder")
            self.assertEqual((p["CFBundleExecutable"], p["CFBundlePackageType"]), ("sequence", "APPL"))
            # Max, Nov 21 2026: the app is called Nova in the menu bar, the Dock and Finder; the id keeps its data folder.
            self.assertEqual((p["CFBundleName"], p["CFBundleDisplayName"], p["CFBundleIdentifier"]), ("Nova", "Nova", "app.sequence.next"))
            self.assertIs(p["NSHighResolutionCapable"], True)
            self.assertEqual(p["LSMinimumSystemVersion"], "12.0")
            self.assertEqual(p["CFBundleShortVersionString"], bundle_macos.version())
            icns = (c / "Resources" / f"{p['CFBundleIconFile']}.icns").read_bytes()
            self.assertEqual((icns[:4], struct.unpack(">I", icns[4:8])[0]), (b"icns", len(icns)))
            sizes, frames, i = {}, {}, 8
            while i < len(icns):
                kind, n = icns[i : i + 4].decode(), struct.unpack(">I", icns[i + 4 : i + 8])[0]
                if kind != "TOC ":
                    frames[kind] = icns[i + 8 : i + n]
                    im = Image.open(io.BytesIO(frames[kind]))
                    sizes[kind] = im.size[0]
                    top = im.convert("RGBA").getpixel((im.size[0] // 2, 1))[3]
                    if im.size[0] >= 128:
                        self.assertEqual(top, 0, f"{kind}: 128+ sit on the macOS grid with a clear margin above the plate")
                    else:
                        self.assertGreater(top, 0, f"{kind}: 16/32/64 are full-bleed optical tiles")
                i += n
            want = {"ic11": 32, "ic12": 64, "ic07": 128, "ic08": 256, "ic13": 256, "ic09": 512, "ic14": 512, "ic10": 1024}
            self.assertEqual(sizes, want, "16 to 512 at 1x and 2x")
            # Edition 3 (Sky): the tile is the sky swirl, never purple. Near the top of the plate, above the owl, green
            # outweighs red (sky #5aafff); the old violet tile (#5636e6) had red well above green.
            big = Image.open(io.BytesIO(frames["ic10"])).convert("RGB")
            r, g, b = [sum(c) / len(c) for c in zip(*[big.getpixel((x, 160)) for x in range(400, 624)])]
            self.assertGreater(g, r, f"the icon tile is sky, not purple: mean rgb {r:.0f},{g:.0f},{b:.0f}")
            self.assertGreater(b, r, "blue leads the sky tile")
            # The Good Company n (Max, Nov 21 2026), not the owl: the n's left stem is ink (#141414) and its left eye is
            # white; the owl tile is white at the stem point.
            self.assertLess(max(big.getpixel((374, 583))), 60, "the n's left stem is ink")
            self.assertGreater(min(big.getpixel((380, 443))), 230, "the n's left eye is white")


    def test_the_bundle_carries_seqd_beside_the_app(self):
        # The app runs `seqd` from beside its own binary (seq_shell::seqd_path): the bundle carries it, runnable.
        with tempfile.TemporaryDirectory() as d:
            binary = Path(d) / "sequence"
            binary.write_bytes(b"\xcf\xfa\xed\xfe stand-in")
            seqd = Path(d) / "seqd"
            seqd.write_bytes(b"\xcf\xfa\xed\xfe seqd stand-in")
            macos = bundle_macos.bundle(binary, Path(d), seqd) / "Contents" / "MacOS"
            self.assertEqual((macos / "seqd").read_bytes(), seqd.read_bytes())
            self.assertTrue((macos / "seqd").stat().st_mode & 0o111, "seqd is executable")

    def test_a_bundle_without_seqd_is_refused(self):
        with tempfile.TemporaryDirectory() as d:
            binary = Path(d) / "sequence"
            binary.write_bytes(b"\xcf\xfa\xed\xfe stand-in")
            with self.assertRaises(SystemExit):
                bundle_macos.bundle(binary, Path(d), Path(d) / "no-such-seqd")
            self.assertFalse((Path(d) / "Nova.app").exists(), "nothing half-made is left")

    def test_a_bundle_outside_a_temp_dir_is_refused(self):
        # Nov 27 2026: a Nova.app left in ~/dev opened in place of the installed one. Only a temp dir (or CI) gets one.
        # The temp roots are narrowed to one folder here, so even a red run of this test makes nothing outside a temp dir.
        with tempfile.TemporaryDirectory() as d:
            binary = Path(d) / "sequence"
            binary.write_bytes(b"\xcf\xfa\xed\xfe stand-in")
            seqd = Path(d) / "seqd"
            seqd.write_bytes(b"\xcf\xfa\xed\xfe seqd stand-in")
            allowed, outside = Path(d).resolve() / "temp", Path(d).resolve() / "dev" / "firstrun-app"
            allowed.mkdir()
            env = {k: v for k, v in os.environ.items() if k != "GITHUB_ACTIONS"}
            with unittest.mock.patch.dict(os.environ, env, clear=True), unittest.mock.patch.object(bundle_macos, "temp_roots", lambda: {allowed}):
                with self.assertRaises(SystemExit) as no:
                    bundle_macos.bundle(binary, outside, seqd)
                self.assertIn("install-local.sh", str(no.exception))
                self.assertFalse(outside.exists(), "nothing is made outside")
                self.assertTrue(bundle_macos.bundle(binary, allowed / "out", seqd).is_dir(), "control: a temp dir is fine")

if __name__ == "__main__":
    unittest.main()
