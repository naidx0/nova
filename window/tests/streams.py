"""What words that stream cost on Windows, two builds by turns in one job, on a desktop that nobody sees.

    python window/tests/streams.py <nova-window.exe with --features measure> <the one before it> [--rounds 6]

A pretended agent writes for ten seconds with a list, code and a table. For each round and program: pictures drawn, what one costs the
thread that draws (middle, 19 of 20 within), and the seconds of all processors that the window took in that time.
"""
import argparse, os, pathlib, shutil, statistics, sys, tempfile, time, traceback

import psutil

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from hidden import Control
from starts import Program, ends


def streams(program):
    win = program.start("streams")
    try:
        time.sleep(3)
        line, run = Control(win.port), psutil.Process(win.pid)
        for it in ('click "#new-tab"', 'click ".pane.on .talk .field"', 'commit "stream 10"', "key Enter"):
            if not (said := line(it)).get("ok"): raise SystemExit(f"{it}: {said}")
            time.sleep(0.5)
        line("perf reset")
        before = run.cpu_times()
        time.sleep(8)
        after, said = run.cpu_times(), line("perf")
        said = said.get("perf") or said
        return {"pictures": said["frames"], "middle": said["cpu"]["p50"], "within": said["cpu"]["p95"], "cpu": after.user + after.system - before.user - before.system}
    finally: ends(win.at)


def main():
    ask = argparse.ArgumentParser()
    ask.add_argument("exes", nargs=2, type=pathlib.Path)
    ask.add_argument("--rounds", type=int, default=6)
    ask = ask.parse_args()
    room = pathlib.Path(tempfile.mkdtemp(prefix="streams-"))
    programs = [Program(exe.resolve(), name, room) for exe, name in zip(ask.exes, ("this", "before"))]
    rows = {it.name: [] for it in programs}
    try:
        for it in programs: streams(it)
        for turn in range(ask.rounds):
            for it in programs if turn % 2 else programs[::-1]:
                rows[it.name].append(row := streams(it))
                print(turn, it.name, row, flush=True)
        for name, them in rows.items():
            print(f"words that stream {name:8}" + "  ".join(f"{key} {statistics.median(it[key] for it in them):.2f}" for key in them[0]))
    finally:
        ends(room)
        shutil.rmtree(room, ignore_errors=True)


if __name__ == "__main__":
    code = 0
    try: main()
    except SystemExit as why: code = why.code; print(code)
    except BaseException: traceback.print_exc(file=sys.stdout); code = 1
    sys.stdout.flush(); os._exit(1 if code else 0)
