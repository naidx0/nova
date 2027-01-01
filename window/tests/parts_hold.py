"""Where the memory of Nova on Windows lies: the window, its engine, and what WebView2 runs for the pages, each by itself.

    python window/tests/starts.py <nova-window.exe with --features measure> [the one before it] --parts [--rounds 3]

Each program goes the same way, by turns, each time with a folder and a profile of its own: a start, five pages of this test, a minute
with the last one in sight, the five asleep, the five closed. In MB, 1 MB is 1,000,000 bytes:

    own        what no other program shares and lies in RAM now (`uss`). Only this goes into a sum
    reserved   what the program asked for, also what does not lie in RAM (`private`)

Whose a process is goes by who started it and never by its name alone: other programs have WebView2 as well. What was once seen as
ours is looked at until the end, so also one whose parent is gone. WebView2 can be started by the system in our place, and then no
parent tells it. Those are ours that work in the folder that was made for this one start, and how many were found so is said.

Nova is asked nothing about its pages. Each page of this test tells its server twice a second that it runs. One that says so is live. One
that says nothing any more while its tab is there sleeps, or was let go, and which of the two its own program tells: that is there or not.
So each page is one of the three and never two. One whose tab was closed is none of them.
No address and no title is printed.

After the minute it waits for `AWAY` seconds more, which stand for half an hour out of sight. With `--heavy` each page holds 60 MB and 200
pictures. With `--tabs 30` so many are opened as somebody has at the end of a day, and it ends after that half hour.

With `--ways` one program goes a shorter way once for each word to the engine of the pages in `WAYS`, so that each stands by itself.
"""
import collections, functools, http.server, os, pathlib, random, statistics, struct, sys, threading, time, zlib

import psutil
from PIL import ImageStat

from hidden import Control

MANY = 5
# Longer than it takes to open them all and to wait a minute.
AWAY = 150
# What the engine of the pages can be told, each alone. Only a build with `door` hands it on (`of_tests` in crates/nova-pages/src/win/mod.rs).
WAYS = {
    "as it is": "",
    "as it is, once more": "",
    "no page made ahead by the engine": "--disable-features=SpareRendererForSitePerProcess",
    "scripts for size": "--js-flags=--optimize-for-size",
    "for a small computer": "--enable-low-end-device-mode",
    "the network within the browser": "--enable-features=NetworkServiceInProcess2",
    "the graphics within the browser": "--in-process-gpu",
    "one site, five pages": "",
    "one site, five pages, one program": "--process-per-site",
}
# Twice a second, and once a second out of sight. So long nothing is a page that stands still.
SILENT = 5
# Each has a site of its own, so also a program of its own, and something to hold: 20 MB, and words to lay out.
PAGE = """<!doctype html><meta charset=utf-8><title>Made up</title><body><script>
const holds = Array.from({length: 20}, (_, n) => new Uint8Array(1e6).fill(n + 1));
document.body.innerHTML = Array.from({length: 1500}, (_, n) => `<p>Line ${n} of a page that somebody made up for this.</p>`).join('');
setInterval(() => fetch('/beat/%s').catch(() => {}), 500)</script>"""

# As people have them: 60 MB of the script, and 200 pictures, no two alike.
HEAVY = PAGE.replace("length: 20}", "length: 60}").replace("setInterval", """document.body.insertAdjacentHTML('afterbegin', Array.from({length: 200}, (_, n) => `<img src="/picture/${n}" width=320 height=180>`).join(''));
setInterval""")


@functools.cache
def picture(n, wide=640, high=360, dot=8):
    """A PNG of coloured squares, each time the same."""
    some = random.Random(n)
    rows = (b"\0" + b"".join(some.randbytes(3) * dot for _ in range(wide // dot)) for _ in range(high // dot))
    part = lambda kind, data: struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    head = struct.pack(">IIBBBBB", wide, high, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + part(b"IHDR", head) + part(b"IDAT", zlib.compress(b"".join(row * dot for row in rows))) + part(b"IEND", b"")


class Site(http.server.BaseHTTPRequestHandler):
    beats = {}

    def do_GET(self):
        what, _, name = self.path.strip("/").partition("/")
        if what == "beat": Site.beats[name] = time.time()
        said = picture(int(name)) if what == "picture" and name.isdigit() else ({"page": PAGE, "heavy": HEAVY}[what] % name if what in ("page", "heavy") else "").encode()
        self.send_response(200 if what in ("page", "heavy", "picture", "beat") else 404)
        self.send_header("Content-Type", "image/png" if what == "picture" else "text/html"); self.send_header("Content-Length", str(len(said))); self.end_headers()
        # The engine now and then lets go of a line that it opened ahead.
        try: self.wfile.write(said)
        except ConnectionError: pass

    def log_message(self, *_): pass


class Part:
    """All that this Nova runs. `seen`: every process that was ever its own, by number and birth, for Windows gives a number again."""
    def __init__(self, win, data):
        self.window, self.data, self.seen, self.lacks = psutil.Process(win.pid), str(data), {}, set()

    def looks(self):
        for it in psutil.process_iter():
            try:
                if it.pid == self.window.pid: continue
                # The engine lives on when a window closes, so it need not be a child of this one.
                if it.name().lower() in ("nova.exe", "msedgewebview2.exe") and any(self.data in word for word in it.cmdline()): self.keeps(it, "folder")
            except psutil.Error: pass
        # Also the children of one whose parent has ended.
        for root in [self.window, *(it for it, *_ in list(self.seen.values()))]:
            try: them = root.children(recursive=True)
            except psutil.NoSuchProcess: continue
            except psutil.Error as why: self.lacks.add(f"the children of one: {type(why).__name__}"); continue
            for it in them: self.keeps(it, "parent")

    def keeps(self, it, by):
        try:
            key = (it.pid, it.create_time())
            if key in self.seen:
                self.seen[key][2].add(by)
                return
            name = it.name().lower()
            try: words = it.cmdline()
            except psutil.AccessDenied: words = []; self.lacks.add("the words of one that was started")
            if name == "msedgewebview2.exe":
                what = next((word[7:] for word in words if word.startswith("--type=")), "browser" if words else "unknown")
                if what == "renderer" and "--extension-process" in words: what = "extension"
                # network, storage and so on: `network.mojom.NetworkService`
                if what == "utility": what = next((word.split("=")[1].split(".")[0] for word in words if word.startswith("--utility-sub-type=")), what)
            else: what = "engine" if "host" in words[1:2] else "other"
            self.seen[key] = (it, what, {by})
        except psutil.NoSuchProcess: pass
        except psutil.Error as why: self.lacks.add(f"one that was started: {type(why).__name__}")

    def holds(self):
        """By part: how many processes, own and reserved. And what could not be read."""
        self.looks()
        rows, lacks = {it: [0, 0.0, 0.0] for it in ("window", "engine", "webview", "other")}, list(self.lacks)
        kinds, self.pages, self.alone, self.others, self.each = collections.Counter(), [], 0, collections.Counter(), []
        for it, what, by in [(self.window, "window", ()), *self.seen.values()]:
            try:
                if not it.is_running(): continue
                is_ = it.memory_full_info()
            except psutil.NoSuchProcess: continue
            except psutil.Error as why: lacks.append(f"{what}: {type(why).__name__}"); continue
            part = what if what in rows else "webview"
            if part == "webview": kinds[what] += 1; self.alone += by == {"folder"}
            if part == "other": self.others[it.name()] += 1
            if what == "renderer": self.pages.append(is_.private / 1e6)
            if part == "webview": self.each.append(("empty page" if what == "renderer" and is_.private < 20e6 else what, is_.uss / 1e6, is_.private / 1e6))
            row = rows[part]
            row[0] += 1; row[1] += is_.uss / 1e6; row[2] += is_.private / 1e6
        return rows, kinds, lacks


def states(tabs, live, programs):
    """Of so many pages, how many are live, asleep and let go. `programs`: what each program for pages has reserved, in MB. The engine keeps
    one ready in which nothing is yet, so only one that holds the 20 MB of a page of this test is the program of one."""
    held = sum(it > 20 for it in programs)
    if held < live: raise SystemExit(f"NOT MEASURED: {live} pages run, and programs were found for {held}")
    asleep = min(tabs, held) - live
    return live, asleep, tabs - live - asleep


def test():
    """Three pages: one runs, one sleeps, and the program of one has ended."""
    assert states(3, 1, [31.0, 28.5, 6.2]) == (1, 1, 1)
    assert states(3, 3, [31.0, 28.5, 40.0, 6.2]) == (3, 0, 0)
    assert states(3, 0, [28.0, 28.5, 40.0]) == (0, 3, 0)
    assert states(3, 0, [6.2]) == (0, 0, 3)
    try: states(5, 5, [])
    except SystemExit: pass
    else: raise AssertionError("five pages run, no program was found, and nobody says so")


def beats(names):
    now = time.time()
    return sum(now - Site.beats.get(it, 0) < SILENT for it in names)


def films(win, to, does):
    """What one sees for three seconds after `does`: a picture as often as the window gives one, by thousandths of a second since then."""
    to.mkdir(parents=True, exist_ok=True)
    shots = [(0, win.shot())]
    began = time.time()
    does()
    while (at := time.time() - began) < 3: shots.append((round(at * 1000), win.shot()))
    for at, shot in shots: shot.save(to / f"{at:04}.jpg", quality=85)
    # The room of the page, without what stands around it. One colour alone is an empty one.
    room = lambda it: it.convert("L").crop([int(it.size[n % 2] * part) for n, part in enumerate((0.3, 0.2, 0.95, 0.95))])
    empty = [at for at, shot in shots if ImageStat.Stat(room(shot)).stddev[0] < 4]
    there = next((at for at, _ in shots if empty and at > empty[-1]), 0)
    print(f"FILM {to.name}: {len(shots)} pictures, empty in {len(empty)}" + (f" from {empty[0]} to {there} ms" if empty else ""), flush=True)


def once(program, turn, port, way=None, page="page", film=None, many=MANY):
    kind = f"parts-{turn}" + (f"-{list(WAYS).index(way)}" if way else "")
    # Half an hour out of sight, in seconds. One from before does not know the word.
    win = program.start(kind, {"NOVA_PAGES_SWITCHES": WAYS[way]} if way else {"NOVA_PAGES_AWAY": str(AWAY)})
    from starts import ends
    try:
        # Whoever has the folder has the engine, too.
        line, all_, names = Control(win.port), Part(win, win.at / "data"), [f"{program.name}-{kind}-{n}" for n in range(many)]
        rows = {}
        tabs = lambda: [it for it in line("tree .tab").get("nodes") or [] if "made-up-" in str(it) or "Made up" in str(it)]
        def does(*words, rest=0.3):
            for it in words:
                if not (said := line(it)).get("ok"): raise SystemExit(f"{it.split()[0]}: it was not done, {str(said.get('error'))[:200]}")
                time.sleep(rest)
        def says(moment, tabs):
            held, kinds, lacks = all_.holds()
            if tabs and not kinds: raise SystemExit("NOT MEASURED: pages run, and no program of WebView2 was found. There are: " + str([(it.pid, it.ppid(), it.name()) for it in psutil.process_iter() if "webview" in it.name().lower()]) + f", the window is {win.pid}. {lacks}")
            live = beats(names)
            # Several pages can share a program there, and none is let go in so short a time.
            live, asleep, gone = (live, tabs - live, 0) if way else states(tabs, live, all_.pages) if tabs else (0, 0, 0)
            rows[moment] = {"each": all_.each, "held": held, "kinds": dict(kinds), "live": live, "asleep": asleep, "let go": gone, "tabs": tabs, "lacks": lacks}
            print(f"PARTS {program.name:6} run {turn + 1}, {moment:24} " + ", ".join(f"{part} {n}: {own:.1f} own {asked:.1f} reserved" for part, (n, own, asked) in held.items())
                  + f"; of WebView2 {dict(kinds)}, {all_.alone} found by the folder alone; others {dict(all_.others)}; {tabs} tabs with pages: {live} live, {rows[moment]['asleep']} asleep, {rows[moment]['let go']} let go; programs of pages, reserved {[round(it) for it in sorted(all_.pages)]}" + "".join(f"; NOT READ {it}" for it in lacks), flush=True)
        time.sleep(3)
        if not way:
            says("after the start", 0)
            time.sleep(60)
            says("a minute later", 0)
        for n, name in enumerate(names):
            does('click "#new-tab"', 'click "#new-page"', f'type "http://made-up-{0 if way and "one site" in way else n}.localhost:{port}/{page}/{name}"', "key Enter", rest=0.15)
            end = time.time() + 40
            while name not in Site.beats:
                if time.time() > end: raise SystemExit(f"page {n + 1} never came")
                time.sleep(0.05)
        time.sleep(2)
        says("five pages open" if many == MANY else "all pages open", many)
        time.sleep(60)
        says("one in sight, a minute later", many)
        if not way:
            # It sleeps first, and is looked at every half minute. One goes after the other.
            time.sleep(AWAY + 10 * (many - MANY))
            says("one in sight, after half an hour", many)
            if many != MANY: return rows
            # The one that nobody looked at for the longest time.
            if film: films(win, film, lambda: does(f'click "#{tabs()[0]["id"]}"', rest=0))
        # A new tab in front, so none of the five is in sight. They sleep after 15 seconds.
        does('click "#new-tab"')
        end = time.time() + 90
        while beats(names) and time.time() < end: time.sleep(0.5)
        time.sleep(15)
        says("the five asleep", MANY)
        if rows["the five asleep"]["live"]: print(f"NOT MEASURED {program.name} run {turn + 1}: {rows['the five asleep']['live']} never slept within 90 s")
        if way: return rows
        had = len(tabs())
        if had != MANY: raise SystemExit(f"{had} tabs with pages where there are {MANY}")
        while left := tabs():
            # The middle button closes a tab without going there, so its page goes while it sleeps. In a window of 1024 six tabs are too narrow
            # for a cross on one that is not in front.
            does(f'click "#{left[-1]["id"]}" middle')
            end = time.time() + 10
            while len(tabs()) >= len(left):
                if time.time() > end: raise SystemExit(f"tab {len(left)} of {MANY} was still there 10 s after it was closed with the middle button")
                time.sleep(0.1)
        says("closed", 0)
        time.sleep(60)
        says("closed, a minute later", 0)
        return rows
    finally: ends(win.at)


def serves():
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server.server_port


def inside(name, runs):
    """What each program of WebView2 holds: the middle of all runs, of those with the same work together."""
    print(f"\n== {name}: the programs of WebView2, how many of each work in one run, own and reserved of all of them")
    print("| Moment | " + " | ".join(kinds := sorted({what for run in runs for at in run.values() for what, *_ in at["each"]})) + " |\n|---|" + "---|" * len(kinds))
    for moment in runs[0]:
        cells = []
        for kind in kinds:
            them = [[it[1:] for it in run[moment]["each"] if it[0] == kind] for run in runs]
            sums = [statistics.median(sum(it[n] for it in one) for one in them) for n in (0, 1)]
            cells.append(f"{statistics.median(map(len, them)):g}: {sums[0]:.1f} / {sums[1]:.1f}")
        print(f"| {moment} | " + " | ".join(cells) + " |")


def largest(name, runs):
    """At each moment the three kinds of programs that hold most, and which part of the sum each of them is."""
    print(f"\n== {name}: who holds most, own, the middle of all runs")
    for moment in runs[0]:
        by = collections.defaultdict(list)
        for run in runs:
            one = collections.Counter({it: run[moment]["held"][it][1] for it in ("window", "engine", "other")})
            for kind, own, _ in run[moment]["each"]: one[kind] += own
            for kind, own in one.items(): by[kind].append(own)
        # A kind that was not there in a run held nothing in it.
        held = {kind: statistics.median([*them, *[0] * (len(runs) - len(them))]) for kind, them in by.items()}
        all_ = sum(held.values()) or 1
        print(f"HOLDS MOST {name:6} {moment:28} {all_:6.1f} MB: " + ", ".join(f"{kind} {own:.1f} ({own / all_:.0%})" for kind, own in sorted(held.items(), key=lambda it: -it[1])[:3]))


def ways(program, rounds, which):
    """Each word to the engine by itself. A round goes through all of them, the next one the other way round. `which`: their numbers in
    `WAYS`, with commas, or all."""
    test()
    some = [it for n, it in enumerate(WAYS) if which == "all" or str(n) in which.split(",")]
    if not some: raise SystemExit(f"no such way: {which}")
    port, got = serves(), {it: [] for it in some}
    for turn in range(rounds):
        for way in some[::-1 if turn % 2 else 1]:
            print(f"-- {way}", flush=True)
            # One that the engine does not bear is a result too.
            try: got[way].append(once(program, turn, port, way))
            except (SystemExit, OSError) as why: print(f"NOT MEASURED {way}: {why}", file=sys.stderr, flush=True)
    for way, runs in got.items():
        if runs: inside(way, runs)
    sums = lambda runs, moment: [sum(row[1] for row in run[moment]["held"].values()) for run in runs]
    moments = list(next(runs for runs in got.values() if runs)[0])
    print("\n== all of Nova, own, MB: the middle, and each run\n| Way | " + " | ".join(moments) + " |\n|---|" + "---|" * len(moments))
    for way, runs in got.items():
        print(f"| {way} | " + " | ".join(f"{statistics.median(them):.1f} ({', '.join(f'{it:.1f}' for it in them)})" if (them := sums(runs, moment)) else "-" for moment in moments) + " |")


def main(programs, rounds, page="page", many=MANY):
    test()
    port = serves()
    got = {it.name: [] for it in programs}
    for turn in range(rounds):
        for it in programs if turn % 2 else programs[::-1]:
            # Once of each program, where the pictures are kept.
            film = pathlib.Path(out) / f"back-{page}-{it.name}" if turn == 0 and (out := os.environ.get("STARTS_OUT")) else None
            got[it.name].append(once(it, turn, port, page=page, film=film, many=many))
    middle = lambda them: f"{statistics.median(them):.1f} ({', '.join(f'{it:.1f}' for it in them)})"
    for name, runs in got.items():
        print(f"\n== {name}: the middle, and each run")
        print("| Moment | Window, own | reserved | Engine, own | reserved | WebView2, processes | own | reserved | All, own | Pages live, asleep, let go |\n|---|" + "---|" * 9)
        for moment in runs[0]:
            at = [run[moment] for run in runs]
            of = lambda part, n: middle([it["held"][part][n] for it in at])
            print(f"| {moment} | {of('window', 1)} | {of('window', 2)} | {of('engine', 1)} | {of('engine', 2)} | " + "/".join(str(it["held"]["webview"][0]) for it in at)
                  + f" | {of('webview', 1)} | {of('webview', 2)} | {middle([sum(row[1] for row in it['held'].values()) for it in at])} | " + " / ".join(f"{it['live']}, {it['asleep']}, {it['let go']}" for it in at) + " |")
        other = {moment: [run[moment]["held"]["other"][0] for run in runs] for moment in runs[0]}
        if any(map(any, other.values())): print("Other programs that Nova started, in the sum:", other)
    for name, runs in got.items(): inside(name, runs)
    for name, runs in got.items(): largest(name, runs)
    print("\nWhat stays after the last page: Nova keeps one empty page ready for the next (`Pages::warm`), and with it the engine of the pages.\nNOT MEASURED: a page of an agent, one of an extension and one within an answer, for none was opened. What WebView2 holds on a real graphics card.")
