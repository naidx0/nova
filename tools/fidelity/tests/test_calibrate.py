"""calibrate.py: identical renders give zero jitter and a band from the smallest planted block; renders that
differ widen the band to three times their spread."""
import json

import numpy as np
from PIL import Image

import calibrate
from common import write_json


def renders(tmp_path, refs, registry, *tweaks):
    s = {s["id"]: s for s in registry["scenes"]}["102"]
    px = np.asarray(Image.open(refs / s["file"]).convert("RGB"))
    dirs = []
    for i, tweak in enumerate(tweaks):
        d = tmp_path / f"r{i}"
        d.mkdir()
        a = px.copy()
        if tweak:
            a[600:600 + tweak, 1200:1200 + tweak] = (0, 0, 0)  # a render that came out different
        Image.fromarray(a).save(d / "102.png", compress_level=1)
        dirs.append(str(d))
    return dirs


def band(tmp_path, dirs):
    p = tmp_path / "ratchet.json"
    write_json(p, {"version": 1, "params": {}, "noise_band": None, "scenes": {}})
    assert calibrate.main([*dirs, "--write", "--ratchet", str(p), "--workers", "2"]) == 0
    return json.loads(p.read_text())["noise_band"]


def test_identical_renders_band_is_half_the_smallest_block(tmp_path, refs, registry):
    nb = band(tmp_path, renders(tmp_path, refs, registry, 0, 0))
    cal = nb["calibration"]
    assert cal["byte_identical_scenes"] == 1
    assert cal["max_jitter"]["scene"] == {"pct_diff": 0.0, "ssim": 0.0, "edge_f1": 0.0}
    eff = cal["smallest_block_effect"]["scene"]["pct_diff"]
    assert 0 < nb["scene"]["pct_diff"] <= eff / 2


def test_jittery_renders_widen_the_band(tmp_path, refs, registry):
    nb = band(tmp_path, renders(tmp_path, refs, registry, 0, 30))
    jit = nb["calibration"]["max_jitter"]["scene"]["pct_diff"]
    assert jit > 0
    assert nb["scene"]["pct_diff"] >= round(3 * jit, 4) - 0.0001


def test_one_render_dir_is_a_usage_error(tmp_path):
    assert calibrate.main([str(tmp_path)]) == 2
