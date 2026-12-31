#!/usr/bin/env python3
"""How Nova feels, as one table, and whether it became worse: `window/src/tests/feel.rs` for this version, or for two by turns.

    python3 tools/feel.py                     this one alone, with all that is not committed yet
    python3 tools/feel.py <commit>            that commit and this one, by turns. It ends red when this one is worse
    python3 tools/feel.py <commit> --release  built as people get it, for a real computer. The first build takes long

    --rounds 4     so often each of the two is measured
    --same 20      this one against itself, so often, and how often that would have been red: it says where the line belongs
    --back 2       this one is held back by so many milliseconds in each picture: it has to be red
    --out FOLDER   the tables and all that was measured, without a word of anybody

It counts what the thread of the window works, so what else runs there does not matter much. It says nothing about a graphics
card, a screen, the system around it, or what a hand feels.
"""
import argparse, json, os, pathlib, shutil, statistics, subprocess, sys, tempfile, time

ROOT = pathlib.Path(__file__).resolve().parent.parent
FEEL = "window/src/tests/feel.rs"
TEST = "tests::feel::how_nova_feels"
# Ours is slow when it is built for a test. So much of it is worked out as in what people get.
OURS = [f"--config=profile.dev.package.nova-{name}.opt-level=1" for name in "agents brain desk host model store pages window".split()]


def build(at, release, target):
    """The program with the tests of the window in it."""
    how = ["--release"] if release else OURS
    line = ["cargo", "test", "--no-run", "--locked", "--bin", "nova-window", "--message-format=json-render-diagnostics", *how]
    env = {**os.environ, "CARGO_TARGET_DIR": str(target), "CARGO_INCREMENTAL": "0"}
    done = subprocess.run(line, cwd=at / "window", env=env, stdout=subprocess.PIPE, text=True, encoding="utf-8")
    if done.returncode: sys.exit(f"it does not build: {at}")
    for it in map(json.loads, filter(None, done.stdout.splitlines())):
        if it.get("executable") and it["profile"]["test"] and it["target"]["name"] == "nova-window": return pathlib.Path(it["executable"])
    sys.exit("cargo built no tests of the window")


def before(commit, release, target, room):
    """The older one. What measures is this commit's, whatever it measures."""
    at = room / "before"
    subprocess.run(["git", "worktree", "add", "--detach", "--force", str(at), commit], cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
    try:
        shutil.copy(ROOT / FEEL, at / FEEL)
        tests = at / "window/src/tests.rs"
        said = tests.read_text(encoding="utf-8")
        if "\nmod feel;" not in said: tests.write_text(said.replace("\nmod at_work;", "\nmod at_work;\nmod feel;", 1), encoding="utf-8")
        return keep(build(at, release, target), room / "older")
    finally:
        subprocess.run(["git", "worktree", "remove", "--force", str(at)], cwd=ROOT, check=False)


def keep(program, to):
    to = to.with_suffix(program.suffix)
    shutil.copy2(program, to)
    return to


def measure(program, room, back=0.0):
    out = room / "feel.json"
    out.unlink(missing_ok=True)
    env = {**os.environ, "NOVA_FEEL": str(out), "NOVA_FEEL_BACK": str(back)}
    done = subprocess.run([str(program), TEST, "--exact", "--ignored", "--nocapture"], cwd=ROOT / "window", env=env,
                          stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
    if done.returncode or not out.exists(): sys.exit(f"it could not be measured:\n{done.stdout[-3000:]}")
    return {(it["moment"], it["when"], it["hz"]): it for it in json.loads(out.read_text())}
