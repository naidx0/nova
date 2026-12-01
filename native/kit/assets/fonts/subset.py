"""Subsets the embedded Inter (OFL 1.1, no reserved name) to what the app draws, so the binary carries
about a quarter of it (PERF, Nov 5).

Kept: Basic Latin, Latin-1, Latin Extended-A, general punctuation, currency, letterlike symbols, arrows,
mathematical operators, miscellaneous technical (the macOS key glyphs), geometric shapes, check and
cross marks; every glyph and OpenType feature those reach (fontTools' default shaping features plus
`cv11` and `zero`, which the UI turns on, and `tnum` and `case`), the variation tables, hinting and
the names. Text outside it (other scripts, emoji) falls back to the system font, as CJK always did.
`typeface::tests` checks every character the UI sources use is covered.

Source: the full Inter 4.001 (git-66647c0bb), `git show 2b009ca1c:native/kit/assets/fonts/Inter.ttf`,
874,708 bytes, sha256 below. Run from this folder with fontTools 4.66:

    python subset.py Inter-full.ttf

Then (owner, Nov 23 2026: Inter replaces Inter Tight, three weights) the weight axis is cut to 400..600 and the
optical size pinned at its text default, 14, which leaves one `wght` axis, as the Inter Tight file had:

    python -m fontTools.varLib.instancer Inter.ttf wght=400:600 opsz=14 -o Inter.ttf

The subset step's output is 235,468 bytes (byte-identical to the Inter.ttf this folder held before Nov 19); the
embedded file after the cut is 130,836 bytes, sha256 9a0c9f955f501b9a89a5af889afe76aaf3ed6f68b4822bc0f0eb4395d08688e3.
"""
import hashlib
import subprocess
import sys

SOURCE_SHA256 = "0be2399ea925f1f83ff974764761da9860ec50742ed29a5d4c1ffd0c5c7ac3a8"
UNICODES = ",".join([
    "U+0020-007E", "U+00A0-00FF", "U+0100-017F", "U+2000-206F", "U+20A0-20CF", "U+2100-214F",
    "U+2190-21FF", "U+2200-22FF", "U+2300-23FF", "U+25A0-25FF", "U+2713", "U+2717", "U+FFFD",
])
FEATURES = "+=cv11,zero,tnum,case"

if __name__ == "__main__":
    src = sys.argv[1]
    digest = hashlib.sha256(open(src, "rb").read()).hexdigest()
    if digest != SOURCE_SHA256:
        sys.exit(f"{src} is not the Inter this subset was made from ({digest})")
    subprocess.run([
        sys.executable, "-m", "fontTools.subset", src, f"--unicodes={UNICODES}", f"--layout-features{FEATURES}",
        "--name-IDs=*", "--name-languages=*", "--notdef-outline", "--output-file=Inter.ttf",
    ], check=True)
