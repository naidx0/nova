"""Pixel comparison of two folders of scene renders (same file names): the gate for a faster renderer.

python -I tools/perf/compare_pngs.py <reference dir> <candidate dir>
Prints one line per file that differs (pixels off by any amount, by more than 16/255, max difference) and a
summary; exit 0 only when every reference file exists in the candidate and every pixel is identical.
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image


def main(ref_dir: str, cand_dir: str) -> int:
    ref, cand = Path(ref_dir), Path(cand_dir)
    names = sorted(p.name for p in ref.glob("*.png"))
    same = differ = missing = 0
    worst = (0.0, "")
    for name in names:
        other = cand / name
        if not other.exists():
            missing += 1
            print(f"missing {name}")
            continue
        a = np.asarray(Image.open(ref / name).convert("RGB"), dtype=np.int16)
        b = np.asarray(Image.open(other).convert("RGB"), dtype=np.int16)
        if a.shape != b.shape:
            differ += 1
            print(f"size {name}: {a.shape} vs {b.shape}")
            continue
        d = np.abs(a - b).max(axis=2)
        n_any, n_16 = int((d > 0).sum()), int((d > 16).sum())
        if n_any == 0:
            same += 1
            continue
        differ += 1
        pct = 100.0 * n_16 / d.size
        worst = max(worst, (pct, name))
        print(f"differ {name}: pixels_any={n_any} pixels_over16={n_16} ({pct:.3f} %) max={int(d.max())}")
    print(f"summary files={len(names)} identical={same} differ={differ} missing={missing} worst_over16={worst[0]:.3f}% {worst[1]}")
    return 0 if differ == 0 and missing == 0 and names else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1], sys.argv[2]))
