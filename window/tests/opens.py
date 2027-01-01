"""How long the first opening of something takes on Windows, and how long it stands still meanwhile: builds by turns in one job.

    python window/tests/opens.py <nova-window.exe with --features measure> <the one before it> [--rounds 8]
    Test: windows:start:<commit before> --opens      the same on GitHub's Windows, `--opens 24` with more rounds

Without a graphics card Windows translates a drawing program when something is first drawn with it. That falls into the first opening
of a thing and not into the second one. For each thing, in a window that was just started: `first` is from the press to the first
picture that changed, `still` the longest that two pictures lie apart until it stands there. Milliseconds, the middle of all rounds
and the worst. Then the same once more in the same window. `first` is read from the window on the screen, `still` from the moments at
which the program handed its pictures over, and `handed` is the first of those: finer than the looks at the screen, which lie a
refresh apart. Without a screen (session 0, see `starts.py`) both are when the card was ready with one.
Under that stands what the longest picture of each opening went into, as the kit counts it: the longest of each part, the middle of all
rounds. Without a graphics card `present` is where Windows draws, and translates what it has not drawn with yet. `acquire` is the wait
until Windows takes one more picture. Since the window draws into the very buffer that it shows, `plan` has that wait in it too.
"""
import argparse, contextlib, json, os, pathlib, shutil, statistics, sys, tempfile, threading, time, traceback

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from hidden import Control
from starts import SAME, SCREEN, Program, apart, ends

FENCE = "```"
PARTS = ("input", "tick", "update", "style", "layout", "paint", "plan", "fragments", "encode", "acquire", "present")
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
    return said


def pictures(win):
    """When the card was ready with each picture since the last look."""
    out = []
    for file in sorted(win.gave.glob("*-*x*")):
        out.append(float(file.name.split("-")[0]) * 1000)
        with contextlib.suppress(PermissionError): file.unlink()
    return out


def parts(line):
    """How long each part of a picture took at most since `perf reset`."""
    said = says(line, "perf")
    said = said.get("perf") or said
    return {it: said[it]["max"] for it in PARTS if isinstance(said.get(it), dict)}


def opened(win, shown, line, thing, press, there):
    """(first, still, parts, handed) of one press. What comes after its movement is not part of it: a caret, a number in the footer."""
    says(line, "perf reset")
    said, shots, had = [], [], win.shot(by_itself=False) if SCREEN else pictures(win)
    at = time.time() * 1000
    # Beside it, for the answer comes when it is already there.
    hand = threading.Thread(target=lambda: said.append(line(press)))
    hand.start()
    while (now := time.time() * 1000 - at) < 1500:
        if SCREEN: shots.append((win.shot(by_itself=False), time.time() * 1000 - at))
        else: time.sleep((1500 - now) / 1000)
    hand.join(30)
    if not said or not said[0].get("ok"): raise SystemExit(f"{press}: {said}")
    if not any(it["rect"][2] > 0 for it in line(f"tree {there}").get("nodes") or []): raise SystemExit(f"{thing}: {there} is not there. {str(line('tree .pane.on'))[:1500]}")
    handed = [float(it) * 1000 for it in shown.read_text().split()] if SCREEN else pictures(win)
    came = [it - at for it in handed if it > at]
    first = next((seen for it, seen in shots if apart(had, it) >= SAME), None) if SCREEN else next(iter(came), None)
    if not came or first is None: raise SystemExit(f"{thing}: no picture, {len(shots)} looks, {len(came)} handed over")
    moves = [it for it in came if it < 700] or came[:1]
    return first, max(b - a for a, b in zip([0, *moves], moves)), parts(line), came[0]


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
    """{(thing, turn): what `opened` says} of one window."""
    win, out = program.start("opens"), {}
    shown = program.frames.with_suffix(".shown")
    try:
        time.sleep(4)
        line = Control(win.port)
        for turn in ("once", "again"):
            for thing, (press, there, shuts) in THINGS.items():
                out[thing, turn] = opened(win, shown, line, thing, press, there)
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
            print(f"OPENS {turn} {it.name}", {" ".join(key): [round(said[n]) for n in (0, 1, 3)] for key, said in rows[it.name][-1].items()}, flush=True)
    print(f"\n{'':30}" + "".join(f"{name + ', first (worst)':>26}{'still (worst)':>20}{'handed (worst)':>20}" for name in rows))
    for turn in ("once", "again"):
        for thing in THINGS:
            cells = ""
            for them in rows.values():
                first, still, handed = ([it[thing, turn][n] for it in them] for n in (0, 1, 3))
                cells += "".join(f"{statistics.median(it):.0f} ({max(it):.0f})".rjust(wide) for it, wide in ((first, 26), (still, 20), (handed, 20)))
            print(f"{thing + ', ' + turn:30}{cells}", flush=True)
    print("\nwhat the longest picture went into, ms")
    for turn in ("once", "again"):
        for thing in THINGS:
            for name, them in rows.items():
                took = {part: statistics.median(it[thing, turn][2].get(part, 0) for it in them) for part in PARTS}
                print(f"{thing + ', ' + turn:30}{name:8}" + "  ".join(f"{part} {ms:.1f}" for part, ms in took.items() if ms >= 0.5), flush=True)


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
