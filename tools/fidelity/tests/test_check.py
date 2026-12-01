"""Controls for check.py: worse fails under --strict (and is only printed by default), better passes and is
reported, and every exit path has a case that produces only it. The end-to-end cases score real PNGs; the rest use hand-made score lines."""
import json

import numpy as np
import pytest
from PIL import Image

import check
import score
from common import RATCHET_PATH, write_json


@pytest.fixture
def ratchet_path(tmp_path):
    band = json.loads(RATCHET_PATH.read_text(encoding="utf-8"))["noise_band"]
    p = tmp_path / "ratchet.json"
    write_json(p, {"version": 1, "params": score.PARAMS, "noise_band": band, "scenes": {}})
    return p


def line(scene="102", pct=2.0, ssim=0.95, f1=0.97, regions=None, sha=None, status="ok", registry=None):
    if status != "ok":
        return {"scene": scene, "status": status, "reason": "size mismatch: candidate 2880x1700, reference 2880x1800"}
    regions = regions or {"content": {"pct_diff": pct, "ssim": ssim, "edge_f1": f1}}
    return {"scene": scene, "status": "ok", "pct_diff": pct, "ssim": ssim, "edge_f1": f1, "regions": regions, "ref_sha": sha or REF_SHA[scene]}


REF_SHA = {}


@pytest.fixture(autouse=True)
def _shas(registry):
    REF_SHA.update({s["id"]: s["sha256"] for s in registry["scenes"]})


def write_run(tmp_path, name, *lines, params=None):
    d = tmp_path / name
    d.mkdir()
    (d / "scores.jsonl").write_text("".join(json.dumps(x) + "\n" for x in lines), encoding="utf-8")
    write_json(d / "run.json", {"params": params or score.PARAMS})
    return d


def check_run(capsys, *args):
    code = check.main([str(a) for a in args])
    return code, capsys.readouterr().out


def seed(tmp_path, ratchet_path, capsys, *lines):
    code, _ = check_run(capsys, write_run(tmp_path, "seed", *lines), "--ratchet", ratchet_path, "--update")
    assert code == 0


# ---- end to end: real scores, real check


def score_dir(tmp_path, name, arr):
    d = tmp_path / name
    d.mkdir()
    Image.fromarray(arr).save(d / "102.png", compress_level=1)
    assert score.main([str(d), "--out", str(d / "_score"), "--workers", "1", "--no-heatmaps"]) == 0
    return d / "_score"


@pytest.fixture(scope="module")
def px102(refs, registry):
    s = {s["id"]: s for s in registry["scenes"]}["102"]
    return np.asarray(Image.open(refs / s["file"]).convert("RGB")).copy()


def with_block(px, size):
    b = px.copy()
    b[300:300 + size, 1000:1000 + size] = (255, 0, 140)
    return b


def test_a_scene_that_got_worse_fails(tmp_path, ratchet_path, px102, capsys):
    good = score_dir(tmp_path, "good", with_block(px102, 20))
    bad = score_dir(tmp_path, "bad", with_block(px102, 40))
    assert check_run(capsys, good, "--ratchet", ratchet_path, "--update")[0] == 0
    code, out = check_run(capsys, bad, "--ratchet", ratchet_path, "--strict")
    assert code == 1
    assert "REGRESSED 102: page pct_diff" in out and "content pct_diff" in out
    assert "IMPROVED" not in out


def test_advisory_by_default_a_regression_prints_and_exits_0(tmp_path, ratchet_path, px102, capsys):
    good = score_dir(tmp_path, "good", with_block(px102, 20))
    bad = score_dir(tmp_path, "bad", with_block(px102, 40))
    check_run(capsys, good, "--ratchet", ratchet_path, "--update")
    code, out = check_run(capsys, bad, "--ratchet", ratchet_path)
    assert code == 0 and "REGRESSED 102" in out and "advisory:" in out


def test_a_scene_that_got_better_passes_and_is_reported(tmp_path, ratchet_path, px102, capsys):
    bad = score_dir(tmp_path, "bad", with_block(px102, 40))
    good = score_dir(tmp_path, "good", with_block(px102, 20))
    assert check_run(capsys, bad, "--ratchet", ratchet_path, "--update")[0] == 0
    code, out = check_run(capsys, good, "--ratchet", ratchet_path)
    assert code == 0
    assert "IMPROVED 102: page pct_diff" in out and "REGRESSED" not in out


def test_the_same_render_again_is_neither(tmp_path, ratchet_path, px102, capsys):
    a = score_dir(tmp_path, "a", with_block(px102, 20))
    b = score_dir(tmp_path, "b", with_block(px102, 20))
    check_run(capsys, a, "--ratchet", ratchet_path, "--update")
    code, out = check_run(capsys, b, "--ratchet", ratchet_path)
    assert code == 0 and "IMPROVED" not in out and "REGRESSED" not in out
    assert "1 scored, 0 improved, 0 regressed" in out


# ---- each remaining path, alone


def test_change_inside_the_band_is_not_a_regression(tmp_path, ratchet_path, capsys):
    seed(tmp_path, ratchet_path, capsys, line(pct=2.0))
    band = json.loads(ratchet_path.read_text())["noise_band"]["scene"]["pct_diff"]
    code, out = check_run(capsys, write_run(tmp_path, "r", line(pct=round(2.0 + band * 0.9, 4))), "--ratchet", ratchet_path)
    assert code == 0 and "REGRESSED" not in out


def test_a_region_regression_fails_even_when_the_page_improves(tmp_path, ratchet_path, capsys):
    seed(tmp_path, ratchet_path, capsys, line(pct=2.0, regions={"sidebar": {"pct_diff": 1.0, "ssim": 0.95, "edge_f1": 0.97}}))
    run = write_run(tmp_path, "r", line(pct=1.5, regions={"sidebar": {"pct_diff": 1.5, "ssim": 0.95, "edge_f1": 0.97}}))
    code, out = check_run(capsys, run, "--ratchet", ratchet_path, "--strict")
    assert code == 1 and "REGRESSED 102: sidebar pct_diff 1.0 -> 1.5" in out and "also better: page pct_diff" in out


def test_missing_is_reported_not_failed(tmp_path, ratchet_path, capsys):
    code, out = check_run(capsys, write_run(tmp_path, "r", line()), "--ratchet", ratchet_path)
    assert code == 0 and "MISSING 205 not rendered" in out and "NEW 102" in out


def test_required_missing_fails(tmp_path, ratchet_path, capsys):
    code, out = check_run(capsys, write_run(tmp_path, "r", line()), "--ratchet", ratchet_path, "--require", "102,102-dark", "--strict")
    assert code == 1 and "REQUIRED-MISSING 102-dark" in out and "REGRESSED" not in out


def test_an_unscorable_candidate_fails(tmp_path, ratchet_path, capsys):
    code, out = check_run(capsys, write_run(tmp_path, "r", line(status="error")), "--ratchet", ratchet_path, "--strict")
    assert code == 1 and "ERROR 102: size mismatch" in out


def test_a_changed_reference_is_stale_not_compared(tmp_path, ratchet_path, capsys):
    seed(tmp_path, ratchet_path, capsys, line(pct=1.0))
    rat = json.loads(ratchet_path.read_text())
    rat["scenes"]["102"]["ref_sha"] = "0000000000000000"
    write_json(ratchet_path, rat)
    code, out = check_run(capsys, write_run(tmp_path, "r", line(pct=9.0)), "--ratchet", ratchet_path)
    assert code == 0 and "STALE 102" in out and "REGRESSED" not in out


@pytest.mark.parametrize("case", ["no-run", "unknown-require", "other-params", "no-band"])
def test_usage_exits_2(tmp_path, ratchet_path, capsys, case):
    run = write_run(tmp_path, "r", line(), params={**score.PARAMS, "pix_t": 0.1} if case == "other-params" else None)
    args = [run, "--ratchet", ratchet_path]
    if case == "no-run":
        args = [tmp_path / "nothing-here", "--ratchet", ratchet_path]
    if case == "unknown-require":
        args += ["--require", "999"]
    if case == "no-band":
        write_json(ratchet_path, {"version": 1, "params": score.PARAMS, "noise_band": None, "scenes": {}})
    code, out = check_run(capsys, *args)
    assert code == 2 and out.startswith("usage:")


def test_slices_merge(tmp_path, ratchet_path, capsys):
    a = write_run(tmp_path, "a", line("102"))
    b = write_run(tmp_path, "b", line("102-dark", sha=REF_SHA["102-dark"]))
    code, out = check_run(capsys, a, b, "--ratchet", ratchet_path, "--require", "102,102-dark")
    assert code == 0 and "2 scored" in out


# ---- update


def test_update_only_raises(tmp_path, ratchet_path, capsys):
    seed(tmp_path, ratchet_path, capsys, line(pct=2.0, ssim=0.95, f1=0.97))
    run = write_run(tmp_path, "r", line(pct=1.0, ssim=0.90, f1=0.99))  # pixels and edges better, ssim worse
    code, out = check_run(capsys, run, "--ratchet", ratchet_path, "--update", "--strict")
    assert code == 1  # the ssim drop still fails a strict run
    best = json.loads(ratchet_path.read_text())["scenes"]["102"]
    assert (best["pct_diff"], best["ssim"], best["edge_f1"]) == (1.0, 0.95, 0.99)


def test_accept_resets_a_scene(tmp_path, ratchet_path, capsys):
    seed(tmp_path, ratchet_path, capsys, line(pct=1.0))
    code, out = check_run(capsys, write_run(tmp_path, "r", line(pct=3.0)), "--ratchet", ratchet_path, "--update", "--accept", "102")
    assert code == 0 and "ACCEPTED 102" in out
    assert json.loads(ratchet_path.read_text())["scenes"]["102"]["pct_diff"] == 3.0
