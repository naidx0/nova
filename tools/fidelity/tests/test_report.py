"""report.py: worst scene first, per-region numbers, a 1080 px contact sheet, errors and missing listed."""
import json

import numpy as np
from PIL import Image

import report
import score


def test_report_orders_worst_first_and_draws_a_phone_sheet(tmp_path, refs, registry):
    by_id = {s["id"]: s for s in registry["scenes"]}
    d = tmp_path / "c"
    d.mkdir()
    px = np.asarray(Image.open(refs / by_id["102"]["file"]).convert("RGB")).copy()
    px[300:340, 1000:1040] = (255, 0, 140)
    Image.fromarray(px).save(d / "102.png")
    (d / "102-dark.png").write_bytes((refs / by_id["102"]["file"]).read_bytes())  # light where dark is wanted
    Image.fromarray(px[:1700]).save(d / "102-win.png")  # wrong size
    out = d / "_score"
    assert score.main([str(d), "--out", str(out), "--workers", "1"]) == 1
    assert report.main([str(out), "--worst", "2", "--ratchet", str(tmp_path / "none.json")]) == 0
    md = (out / "report.md").read_text(encoding="utf-8")
    rows = [ln for ln in md.splitlines() if ln.startswith("| 102")]
    assert rows[0].startswith("| 102-dark |") and rows[1].startswith("| 102 |")
    assert "### 102-dark" in md and "| content |" in md
    assert "- 102-win: size mismatch" in md
    assert "## Not rendered (203)" in md
    # the block at (1000, 300) full frame is (964, 264) inside the window, on the 16 px grid
    assert "| 102 | 0.0330 | - | 0.99955 | 0.99897 | content 0.05% | content 960 256 48 48 |" in md
    with Image.open(out / "contact-sheet.png") as im:
        assert im.width == 1080 and im.height > 400
    lines = [json.loads(x) for x in (out / "scores.jsonl").read_text().splitlines()]
    assert {ln["scene"]: ln["status"] for ln in lines} == {"102-dark": "ok", "102": "ok", "102-win": "error"}


def test_report_without_runs_is_a_usage_error(tmp_path):
    assert report.main([str(tmp_path)]) == 2
