"""Controls for score.py: perfect on itself, shift-tolerant on structure, finds and places planted defects,
and every exit path has a case that produces only it."""
import json

import numpy as np
import pytest
from PIL import Image

import score


@pytest.fixture(scope="module")
def s102(registry):
    return {s["id"]: s for s in registry["scenes"]}["102"]


@pytest.fixture(scope="module")
def ref102(refs, s102):
    return refs / s102["file"]


@pytest.fixture(scope="module")
def frame102(s102):
    return {"interior": s102["interior"], "mask": s102["mask"]}


IX, IY = 36, 36  # 102's window interior starts here; scores are in interior px


@pytest.fixture(scope="module")
def px102(ref102):
    return np.asarray(Image.open(ref102).convert("RGB")).copy()


def save(tmp_path, name, arr):
    p = tmp_path / f"{name}.png"
    Image.fromarray(arr).save(p, compress_level=1)
    return p


def test_reference_against_itself_is_perfect(ref102, s102, frame102, tmp_path):
    r = score.score_pair(ref102, ref102, s102["regions"], tmp_path / "h.png", frame102)
    assert (r["pct_diff"], r["ssim"], r["edge_f1"], r["mean_abs"]) == (0.0, 1.0, 1.0, 0.0)
    assert r["size"] == [2808, 1728]  # the window interior: 1404 x 864 CSS px
    assert set(r["regions"]) == {"content", "sidebar", "page_header", "titlebar", "composer"}
    for name, reg in r["regions"].items():
        assert (reg["pct_diff"], reg["ssim"], reg["edge_f1"]) == (0.0, 1.0, 1.0), name
    assert r["hotspots"] == [] and r["heatmap"] is None


def test_two_px_shift_loses_pixels_keeps_structure(px102, ref102, s102, frame102, tmp_path):
    b = np.empty_like(px102)
    b[:, 2:] = px102[:, :-2]
    b[:, :2] = px102[:, :1]
    r = score.score_pair(save(tmp_path, "shift", b), ref102, s102["regions"], None, frame102)
    assert r["pct_diff"] > 1.0  # every glyph and hairline edge moved
    assert r["ssim"] < 0.97
    assert r["edge_f1"] >= 0.98  # but each edge is within 1 CSS px of its reference edge


def plant(px, x, y, size=40, colour=(255, 0, 140)):
    b = px.copy()
    b[y:y + size, x:x + size] = colour
    return b


@pytest.mark.parametrize("x,y,region", [(1000, 300, "content"), (200, 1000, "sidebar"), (1800, 1650, "composer")])
def test_planted_block_is_found_in_its_region(px102, ref102, s102, frame102, tmp_path, x, y, region):
    cand = save(tmp_path, "block", plant(px102, x, y))
    r = score.score_pair(cand, ref102, s102["regions"], tmp_path / "heat.png", frame102)
    assert r["pct_diff"] > 0
    top = r["hotspots"][0]
    assert top["region"] == region
    x, y = x - IX, y - IY
    assert top["x"] <= x and top["y"] <= y and top["x"] + top["w"] >= x + 40 and top["y"] + top["h"] >= y + 40
    assert top["w"] <= 64 and top["h"] <= 64  # the box is tight, not the whole page
    assert r["regions"][region]["pct_diff"] > 0
    assert all(v["pct_diff"] == 0 for k, v in r["regions"].items() if k != region)
    assert r["heatmap"] == "heat.png" and (tmp_path / "heat.png").stat().st_size > 0


def test_missing_icon_is_found_in_the_sidebar(px102, ref102, s102, frame102, tmp_path):
    b = px102.copy()
    b[314:344, 76:108] = px102[330, 120]  # paint the Home icon over with the sidebar's own grey
    r = score.score_pair(save(tmp_path, "noicon", b), ref102, s102["regions"], None, frame102)
    assert r["hotspots"][0]["region"] == "sidebar"
    assert r["regions"]["sidebar"]["edge_f1"] < 1.0  # structure lost, not only colour
    assert all(v["pct_diff"] == 0 for k, v in r["regions"].items() if k != "sidebar")


def test_size_mismatch_fails_the_scene_with_a_reason(px102, ref102, s102, frame102, tmp_path):
    want = r"size mismatch: candidate 2880x1700; want 2808x1728 \(window interior\) or 2880x1800"
    with pytest.raises(ValueError, match=want):
        score.score_pair(save(tmp_path, "short", px102[:1700]), ref102, s102["regions"], None, frame102)


# ---- the real app fills the OS window: no backdrop, no traffic lights, no window buttons (owner, Nov 5 2026)


def chrome_free(px, sidebar_grey):
    """What the app draws: the window interior with the traffic lights left out."""
    b = px[IY:IY + 1728, IX:IX + 2808].copy()
    b[68 - IY:108 - IY, 60 - IX:180 - IX] = sidebar_grey
    return b


def test_interior_render_without_drawn_chrome_is_perfect(px102, ref102, s102, frame102, tmp_path):
    cand = save(tmp_path, "interior", chrome_free(px102, px102[200, 300]))
    r = score.score_pair(cand, ref102, s102["regions"], None, frame102)
    assert (r["pct_diff"], r["ssim"], r["edge_f1"]) == (0.0, 1.0, 1.0)


def test_full_frame_with_another_backdrop_and_no_traffic_lights_is_perfect(px102, ref102, s102, frame102, tmp_path):
    b = np.zeros_like(px102)  # a black desktop instead of the grey one
    b[IY:IY + 1728, IX:IX + 2808] = chrome_free(px102, px102[200, 300])
    r = score.score_pair(save(tmp_path, "full", b), ref102, s102["regions"], None, frame102)
    assert (r["pct_diff"], r["ssim"], r["edge_f1"]) == (0.0, 1.0, 1.0)


def test_traffic_lights_left_out_lose_without_the_mask(px102, ref102, s102, tmp_path):
    """Control for the two above: the same chrome-free render does lose when nothing is masked."""
    cand = save(tmp_path, "interior", chrome_free(px102, px102[200, 300]))
    r = score.score_pair(cand, ref102, s102["regions"], None, {"interior": s102["interior"], "mask": []})
    assert r["regions"]["titlebar"]["pct_diff"] > 0


def test_windows_buttons_left_to_the_os_are_not_penalised(refs, registry, tmp_path):
    s = {s["id"]: s for s in registry["scenes"]}["102-win"]
    px = np.asarray(Image.open(refs / s["file"]).convert("RGB")).copy()
    zone = [m for m in s["mask"] if m["name"] == "window_buttons"][0]
    px[zone["y"]:zone["y"] + zone["h"], zone["x"]:zone["x"] + zone["w"]] = px[100, 1500]  # header white, no glyphs
    path = save(tmp_path, "nobuttons", px)
    r = score.score_pair(path, refs / s["file"], s["regions"], None, {"interior": s["interior"], "mask": s["mask"]})
    assert (r["pct_diff"], r["ssim"], r["edge_f1"]) == (0.0, 1.0, 1.0)
    bare = score.score_pair(path, refs / s["file"], s["regions"], None, {"interior": s["interior"], "mask": []})
    assert bare["regions"]["titlebar"]["pct_diff"] > 0  # control: unmasked, the same render loses


def test_a_defect_inside_an_interior_render_is_still_found(px102, ref102, s102, frame102, tmp_path):
    b = chrome_free(px102, px102[200, 300])
    b[264:304, 964:1004] = (255, 0, 140)
    r = score.score_pair(save(tmp_path, "interior-defect", b), ref102, s102["regions"], None, frame102)
    top = r["hotspots"][0]
    assert top["region"] == "content" and top["x"] <= 964 and top["y"] <= 264
    assert top["x"] + top["w"] >= 1004 and top["y"] + top["h"] >= 304


# ---- exit paths of the command line


def run(tmp_path, *args):
    out = tmp_path / "out"
    code = score.main([*map(str, args), "--out", str(out), "--workers", "1"])
    lines = [json.loads(x) for x in (out / "scores.jsonl").read_text().splitlines()] if (out / "scores.jsonl").exists() else []
    return code, lines


def test_exit_0_when_every_candidate_scores(ref102, tmp_path):
    d = tmp_path / "c"
    d.mkdir()
    (d / "102.png").write_bytes(ref102.read_bytes())
    code, lines = run(tmp_path, d)
    assert code == 0 and [ln["status"] for ln in lines] == ["ok"]
    run_json = json.loads((tmp_path / "out" / "run.json").read_text())
    assert "102-dark" in run_json["missing"] and run_json["errors"] == []


def test_exit_1_on_wrong_size(px102, tmp_path):
    d = tmp_path / "c"
    d.mkdir()
    Image.fromarray(px102[:1700]).save(d / "102.png")
    code, lines = run(tmp_path, d)
    assert code == 1 and lines[0]["status"] == "error" and "size mismatch" in lines[0]["reason"]


def test_exit_1_on_a_file_that_names_no_scene(ref102, tmp_path):
    d = tmp_path / "c"
    d.mkdir()
    (d / "102.png").write_bytes(ref102.read_bytes())
    (d / "102-dark-win.png").write_bytes(ref102.read_bytes())  # the right id is 102-win-dark
    code, lines = run(tmp_path, d)
    assert code == 1
    assert {ln["scene"]: ln["status"] for ln in lines} == {"102": "ok", "102-dark-win": "error"}


@pytest.mark.parametrize("extra", [[], ["--scenes", "999"], ["--slice", "3/2"]])
def test_exit_2_on_usage(ref102, tmp_path, extra):
    d = tmp_path / "c"
    d.mkdir()
    if extra:
        (d / "102.png").write_bytes(ref102.read_bytes())
    code, lines = run(tmp_path, d, *extra)
    assert code == 2 and lines == []


def test_slices_partition_the_scenes(registry):
    ids = [s["id"] for s in registry["scenes"]]
    parts = [score.plan(registry, None, None, (k, 3), True, ".")[0] for k in (1, 2, 3)]
    assert sorted(sum(parts, [])) == sorted(ids)
    assert len(set(parts[0]) & set(parts[1])) == 0


def test_parallel_matches_serial(ref102, px102, tmp_path):
    d = tmp_path / "c"
    d.mkdir()
    Image.fromarray(plant(px102, 1000, 300)).save(d / "102.png")
    (d / "102-dark.png").write_bytes(ref102.read_bytes())  # wrong theme: a large, real difference
    outs = []
    for workers in ("1", "2"):
        out = tmp_path / f"o{workers}"
        assert score.main([str(d), "--out", str(out), "--workers", workers]) == 0
        rows = [json.loads(x) for x in (out / "scores.jsonl").read_text().splitlines()]
        outs.append([{k: v for k, v in r.items() if k != "ms"} for r in rows])
    assert outs[0] == outs[1]
    by = {r["scene"]: r for r in outs[0]}
    assert by["102-dark"]["pct_diff"] > 20  # light against dark differs almost everywhere
    assert 0 < by["102"]["pct_diff"] < 0.1
