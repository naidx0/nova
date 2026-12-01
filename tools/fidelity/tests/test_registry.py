"""scenes.json is derived from the reference folder, covers every PNG once, and its regions are measured."""
import hashlib
from collections import Counter

import numpy as np
from PIL import Image

import build_scenes


def test_covers_every_png_once(registry, refs):
    assert len(build_scenes.list_pngs(refs)) == 206
    assert build_scenes.coverage(registry, refs) == {"unlisted": [], "gone": [], "dupe_ids": []}
    assert registry["count"] == 206


def test_coverage_catches_a_planted_png_and_a_repeated_id(registry, refs, tmp_path):
    """Negative controls: the coverage scan finds a PNG the registry lacks and an id listed twice."""
    for s in registry["scenes"][:2]:
        dst = tmp_path / s["file"]
        dst.parent.mkdir(parents=True, exist_ok=True)
        dst.write_bytes((refs / s["file"]).read_bytes())
    small = {"scenes": registry["scenes"][:1]}
    assert build_scenes.coverage(small, tmp_path)["unlisted"] == [registry["scenes"][1]["file"]]
    twice = {"scenes": registry["scenes"][:2] + registry["scenes"][:1]}
    assert build_scenes.coverage(twice, tmp_path)["dupe_ids"] == [registry["scenes"][0]["id"]]


def test_ids_unique(registry):
    ids = [s["id"] for s in registry["scenes"]]
    assert len(set(ids)) == len(ids), [i for i, n in Counter(ids).items() if n > 1]


def test_ids_follow_file_names(registry):
    by_id = {s["id"]: s for s in registry["scenes"]}
    assert by_id["102"]["file"] == "01-chat/102-channel-thread.png"
    assert by_id["102-win-dark"]["file"] == "01-chat/102-channel-thread-win-dark.png"
    assert by_id["102-win-dark"]["theme"] == "dark" and by_id["102-win-dark"]["chrome"] == "win"
    # two pages share 112, so both take their name
    assert by_id["112-chat-search"]["file"] == "01-chat/112-chat-search.png"
    assert by_id["112-chat-search-results-dark"]["page"] == "112-chat-search-results"
    for s in registry["scenes"]:
        stem = s["file"].split("/")[1][:-4]
        assert stem.endswith("-dark") == (s["theme"] == "dark")
        assert ("-win" in stem) == (s["chrome"] == "win")


def test_sizes_and_hashes_are_current(registry, refs):
    for s in registry["scenes"]:
        p = refs / s["file"]
        with Image.open(p) as im:
            assert [im.width, im.height] == [s["width"], s["height"]], s["id"]
        assert hashlib.sha256(p.read_bytes()).hexdigest()[:16] == s["sha256"], s["id"]


def test_regions_inside_image(registry):
    for s in registry["scenes"]:
        for r in s["regions"]:
            assert r["w"] > 0 and r["h"] > 0
            assert 0 <= r["x"] and r["x"] + r["w"] <= s["width"], (s["id"], r)
            assert 0 <= r["y"] and r["y"] + r["h"] <= s["height"], (s["id"], r)


def test_regions_are_measured_not_typed(registry, refs):
    """Re-measuring a sample of PNGs gives exactly what scenes.json holds."""
    by_id = {s["id"]: s for s in registry["scenes"]}
    for sid in ["102", "102-win-dark", "201", "601", "010", "001"]:
        s = by_id[sid]
        a = np.asarray(Image.open(refs / s["file"]).convert("RGB"))
        window, regions = build_scenes.measure_regions(a, s["chrome"])
        assert window == s["window"], sid
        interior, mask = build_scenes.measure_frame(a, window)
        assert interior == s["interior"], sid
        assert mask == [m for m in s["mask"] if m["name"] != "window_buttons"], sid
        assert regions == [{k: v for k, v in r.items() if k != "from"} for r in s["regions"] if "from" not in r], sid


def test_window_interior_and_os_masks(registry):
    by_id = {s["id"]: s for s in registry["scenes"]}
    assert all(s["interior"] for s in registry["scenes"])
    assert by_id["102"]["interior"] == [36, 36, 2808, 1728]  # 1404 x 864 CSS px inside the 1 px border
    names = lambda sid: sorted({m["name"] for m in by_id[sid]["mask"]})  # noqa: E731
    assert names("102") == ["corner", "traffic_lights"]
    assert names("102-win") == ["corner", "window_buttons"]
    assert names("201-win") == ["corner", "window_buttons"]  # the zone borrowed from 102-win
    assert names("010") == ["corner"]  # onboarding draws no traffic lights


def test_shell_regions_on_known_pages(registry):
    by_id = {s["id"]: s for s in registry["scenes"]}
    names = lambda sid: [r["name"] for r in by_id[sid]["regions"]]  # noqa: E731
    assert names("102") == ["content", "sidebar", "page_header", "titlebar", "composer"]
    assert names("102-win").count("titlebar") == 2  # traffic-light strip and window buttons
    assert "composer" not in names("601")  # settings has no composer
    assert names("010") == ["content"]  # onboarding: a window with no shell
    comp = [r for r in by_id["102"]["regions"] if r["name"] == "composer"][0]
    # pill and tray: 494..1214 x 772..860 CSS px in 102, at 2x
    assert abs(comp["x"] - 988) <= 6 and abs(comp["x"] + comp["w"] - 2428) <= 6
    assert abs(comp["y"] - 1544) <= 6 and abs(comp["y"] + comp["h"] - 1722) <= 6


def test_check_exits_0_when_current_and_1_when_stale(registry, refs, tmp_path, monkeypatch):
    for s in registry["scenes"][:2]:
        dst = tmp_path / "refs" / s["file"]
        dst.parent.mkdir(parents=True, exist_ok=True)
        dst.write_bytes((refs / s["file"]).read_bytes())
    out = tmp_path / "scenes.json"
    base = ["build_scenes.py", "--ref-dir", str(tmp_path / "refs"), "--out", str(out), "--workers", "1"]
    monkeypatch.setattr("sys.argv", base)
    assert build_scenes.main() == 0
    monkeypatch.setattr("sys.argv", base + ["--check"])
    assert build_scenes.main() == 0
    out.write_text(out.read_text().replace('"theme": "dark"', '"theme": "light"'))
    assert build_scenes.main() == 1
