"""How long the first opening of something takes on Windows, and how long it stands still meanwhile: builds by turns in one job.

    python window/tests/opens.py <nova-window.exe with --features measure> <the one before it> [--rounds 8]
    Test: windows:start:<commit before> --opens      the same on GitHub's Windows

Without a graphics card Windows translates a drawing program when something is first drawn with it. That falls into the first opening
of a thing and not into the second one. For each thing, in a window that was just started: `first` is from the press to the first
picture that changed, `still` the longest that two pictures lie apart until it stands there. Milliseconds, the middle of all rounds
and the worst. Then the same once more in the same window. A picture counts when the card was ready with it.
"""
import argparse, contextlib, json, os, pathlib, shutil, statistics, sys, tempfile, time, traceback

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from hidden import Control
from starts import Program, ends

FENCE = "```"
DIAGRAM = f"say The order.\\n\\n{FENCE}mermaid\\nflowchart LR\\nA[Order] -->|pays| B{{Paid once?}}\\nB -->|yes| C[Sent]\\nB -->|no| D[Back]\\n{FENCE}\\n\\nOver."
# What opens it, what is there then, and what shuts it.
THINGS = {
    "the menu of a session": ('click ".session.on" right', "[role=menu]", "key Escape"),
    "what is sought": ("key Cmd+k", "#find-words", "key Escape"),
    "the settings": ('click "#settings"', ".centre", "key Escape"),
    "a talk with a diagram": ('click ".session:not(.on)"', ".pane.on .answer", 'click ".session:not(.on)"'),
}


def says(line, words):
    if not (said := line(words)).get("ok"): raise SystemExit(f"{words}: {said}")


def pictures(win):
    """When the card was ready with each picture since the last look."""
    out = []
    for file in sorted(win.gave.glob("*-*x*")):
        out.append(float(file.name.split("-")[0]) * 1000)
        with contextlib.suppress(PermissionError): file.unlink()
    return out


def begun(program):
    """A session with a diagram, and one without that stands in front."""
    win = program.start("opens")
    try:
        time.sleep(3)
        line = Control(win.port)
        for words in (DIAGRAM, "say Hello."):
            for it in ('click "#new-tab"', 'click ".pane.on .talk .field"', "commit " + json.dumps(words), 'click ".pane.on .send"'):
                says(line, it)
                time.sleep(0.5)
            time.sleep(3)
        line = None
        win.end()
    finally: ends(win.at)


def opens(program):
    """{(thing, turn): (first, still)} of one window."""
    win, out = program.start("opens"), {}
    try:
        time.sleep(4)
        line = Control(win.port)
        for turn in ("once", "again"):
            for thing, (press, there, shuts) in THINGS.items():
                pictures(win)
                at = time.time() * 1000
                says(line, press)
                time.sleep(1.5)
                came = [it - at for it in pictures(win) if it > at]
                if not any(it["rect"][2] > 0 for it in line(f"tree {there}").get("nodes") or []): raise SystemExit(f"{thing}: {there} is not there. {str(line('tree .pane.on'))[:1500]}")
                if not came: raise SystemExit(f"{thing}: no picture")
                # What comes after its movement is not part of it: a caret, a number in the footer.
                moves = [it for it in came if it < 700] or came[:1]
                out[thing, turn] = (came[0], max(b - a for a, b in zip([0, *moves], moves)))
                says(line, shuts)
                time.sleep(1.2)
        return out
    finally: ends(win.at)


def by_turns(programs, rounds):
    for it in programs: begun(it)
    rows = {it.name: [] for it in programs}
    for turn in range(rounds):
        first = turn % len(programs)
        for it in programs[first:] + programs[:first]:
            rows[it.name].append(opens(it))
            print(f"OPENS {turn} {it.name}", {" ".join(key): [round(n) for n in said] for key, said in rows[it.name][-1].items()}, flush=True)
    print(f"\n{'':30}" + "".join(f"{name + ', first (worst)':>26}{'still (worst)':>20}" for name in rows))
    for turn in ("once", "again"):
        for thing in THINGS:
            cells = ""
            for them in rows.values():
                first, still = ([it[thing, turn][n] for it in them] for n in (0, 1))
                cells += f"{statistics.median(first):>18.0f} ({max(first):.0f})".rjust(26) + f"{statistics.median(still):.0f} ({max(still):.0f})".rjust(20)
            print(f"{thing + ', ' + turn:30}{cells}", flush=True)


if __name__ == "__main__":
    ask = argparse.ArgumentParser()
    ask.add_argument("exes", nargs="+", type=pathlib.Path)
    ask.add_argument("--rounds", type=int, default=8)
    ask, room, code = ask.parse_args(), pathlib.Path(tempfile.mkdtemp(prefix="opens-")), 0
    try: by_turns([Program(exe.resolve(), name, room) for exe, name in zip(ask.exes, ("this", "before", "third"))], ask.rounds)
    except SystemExit as why: code = 1; print(why)
    except BaseException: traceback.print_exc(file=sys.stdout); code = 1
    ends(room)
    shutil.rmtree(room, ignore_errors=True)
    sys.stdout.flush(); os._exit(code)
