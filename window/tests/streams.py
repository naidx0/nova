"""What words that stream cost on Windows, two builds by turns in one job, on a desktop that nobody sees.

    python window/tests/streams.py <nova-window.exe with --features measure> <the one before it> [--rounds 6]
    Test: windows:start:<commit before> --streams      the same on GitHub's Windows

A pretended agent writes for fourteen seconds with a list, code and a table, and eight of them count. For each round and program:
pictures drawn, what one costs the thread that draws (middle, 19 of 20 within), and the seconds of all processors that the window
took in that time, and those of the engine behind it. GitHub's Windows draws on its processor, so there the window's seconds are
mostly that. One program against itself came within 2 of 100 after 40 rounds. Under that stands what the middle goes into, part by
part, and how much was styled, laid out, recorded and drawn for it.

The engine has the clocks that people have (the file `at-rest`, as in `rests.py`). Without it one with a pretended agent looks for
mail ten times a second, and until 1 January 2027 nine tenths of its seconds here were that and not the words.
"""
import argparse, os, pathlib, shutil, statistics, sys, tempfile, time, traceback

import psutil

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from hidden import Control
from rests import cycles, pace
from starts import Program, ends


# What one picture goes into, as the kit tells it: first milliseconds, then counts.
PARTS = ("input", "tick", "update", "style", "layout", "paint", "plan", "fragments", "encode", "present")
COUNTS = ("restyled", "laidOut", "emitted", "flushes", "fragmentsRecorded", "fragmentsReused", "canvases", "draws", "passes", "backdrops")
PACE = pace()


def seconds(all_):
    """From the cycles that Windows counts for each: its own clock goes on by 16 ms at a time, and an engine takes little more."""
    return sum(cycles(it.pid) for it in all_) / PACE / 1000


def engines(program, window):
    """The same program runs once more without a window."""
    same = lambda it: it and os.path.normcase(it) == os.path.normcase(str(program.exe))
    return [it for it in psutil.process_iter(["exe"]) if same(it.info["exe"]) and it.pid != window]


def streams(program):
    data = program.at / "streams" / "data"
    data.mkdir(parents=True, exist_ok=True)
    (data / "at-rest").touch()
    win = program.start("streams")
    try:
        time.sleep(4)
        line, run = Control(win.port), psutil.Process(win.pid)
        answer = lambda: len(str(line("tree .pane.on .answer").get("nodes") or ""))
        # In a new tab some words are looked up in the web, and in a session all go to the agent.
        for it in ('click "#new-tab"', 'click ".pane.on .talk .field"', 'commit "say Hello."', "key Enter", None, 'click ".pane.on .talk .field"', 'commit "stream 14"', "key Enter"):
            if it and not (said := line(it)).get("ok"): raise SystemExit(f"{it}: {said}")
            time.sleep(1)
            end = time.time() + 10
            while not it and not answer():
                if time.time() > end: raise SystemExit(f"no answer: {str(line('tree .pane.on'))[:6000]}")
                time.sleep(0.1)
        line("perf reset")
        began, words = time.time(), answer()
        behind = engines(program, win.pid)
        if not behind: raise SystemExit("no engine runs behind the window")
        window, engine = seconds([run]), seconds(behind)
        time.sleep(8)
        window, engine, said = seconds([run]) - window, seconds(behind) - engine, line("perf")
        said = said.get("perf") or said
        shown = [it for it in program.frames.with_suffix(".shown").read_text().split() if float(it) >= began]
        if len(shown) < 40: raise SystemExit(f"only {len(shown)} pictures, and the answer grew from {words} to {answer()}: {said}")
        parts = {it: said[it]["p50"] for it in (*PARTS, *COUNTS) if isinstance(said.get(it), dict)}
        return {"pictures": len(shown), "middle": said["cpu"]["p50"], "within": said["cpu"]["p95"], "window": window, "engine": engine, "parts": parts}
    finally: ends(win.at)


def by_turns(programs, rounds):
    rows = {it.name: [] for it in programs}
    for it in programs: streams(it)
    for turn in range(rounds):
        for it in programs if turn % 2 else programs[::-1]:
            rows[it.name].append(row := streams(it))
            print(turn, it.name, row, flush=True)
    for name, them in rows.items():
        print(f"words that stream {name:8}" + "  ".join(f"{key} {statistics.median(it[key] for it in them):.2f}" for key in them[0] if key != "parts"))
    for name, them in rows.items():
        print(f"each picture      {name:8}" + "  ".join(f"{key} {statistics.median(it['parts'][key] for it in them):.2f}" for key in them[0]["parts"]))


def main():
    ask = argparse.ArgumentParser()
    ask.add_argument("exes", nargs=2, type=pathlib.Path)
    ask.add_argument("--rounds", type=int, default=6)
    ask = ask.parse_args()
    room = pathlib.Path(tempfile.mkdtemp(prefix="streams-"))
    try: by_turns([Program(exe.resolve(), name, room) for exe, name in zip(ask.exes, ("this", "before"))], ask.rounds)
    finally:
        ends(room)
        shutil.rmtree(room, ignore_errors=True)


if __name__ == "__main__":
    code = 0
    try: main()
    except SystemExit as why: code = why.code; print(code)
    except BaseException: traceback.print_exc(file=sys.stdout); code = 1
    sys.stdout.flush(); os._exit(1 if code else 0)
