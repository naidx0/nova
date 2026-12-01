"""Shared paths, registry access and process priority for the fidelity tools."""
import json
import os
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
SCENES_PATH = HERE / "scenes.json"
RATCHET_PATH = HERE / "ratchet.json"
DEFAULT_REF_DIR = "C:/Users/pcuser/Projects/sequence-reference-final"
DEFAULT_WORKERS = 6
SCALE = 2  # reference PNGs are 1440 CSS px wide at 2x


def ref_dir(override=None):
    return Path(override or os.environ.get("FIDELITY_REF_DIR") or DEFAULT_REF_DIR)


def load_registry(path=SCENES_PATH):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def scenes_by_id(registry):
    return {s["id"]: s for s in registry["scenes"]}


def below_normal_priority():
    """Lower this process (children inherit it on Windows) so a scoring run never competes with a game."""
    if sys.platform == "win32":
        import ctypes

        BELOW_NORMAL_PRIORITY_CLASS = 0x00004000
        k32 = ctypes.windll.kernel32
        k32.SetPriorityClass(k32.GetCurrentProcess(), BELOW_NORMAL_PRIORITY_CLASS)
    else:
        try:
            os.nice(10)
        except OSError:
            pass


def read_jsonl(path):
    out = []
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            if line:
                out.append(json.loads(line))
    return out


def run_lines(paths):
    """Score lines from run dirs or .jsonl files; a later line for the same scene wins."""
    lines = {}
    for p in paths:
        p = Path(p)
        files = [p] if p.is_file() else sorted(p.glob("**/scores.jsonl"))
        if not files:
            raise FileNotFoundError(f"no scores.jsonl under {p}")
        for f in files:
            for row in read_jsonl(f):
                lines[row["scene"]] = row
    return lines


def write_json(path, obj):
    data = (json.dumps(obj, indent=1, ensure_ascii=True) + "\n").encode("utf-8")
    Path(path).write_bytes(data)
