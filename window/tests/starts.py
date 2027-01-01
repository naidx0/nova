"""How long Nova takes to its first true picture on Windows, and from a key to the picture, on a desktop that nobody sees.

    python window/tests/starts.py <nova-window.exe with --features measure> [the one before it] [a third] [--rounds 20] [--why] [--budget] [--proof] [--tools]

Everything is made up: a folder of its own for each program, a pretended agent, 0 and 2,000 sessions. With two programs each round
starts each, and who begins changes. Two computers are never compared, and neither are two runs. Milliseconds, each from the
start of the process:

    main hooks frame ...  the marks of the kit (`stencil_window::perf`): `frame` is when the first picture was handed over
    seen                  the window stands there; in session 0, its first picture is on the disk
    true                  the first picture that is the same as the one at rest
    cpu                   seconds of all processors, of this program alone, until it was seen
    called ... read       the engine: called, greeted, met by the thread that draws, asked for the session, answered, read
    whole                 whether the first picture lacks nothing, but for the caret and the computer's own numbers in the footer
    MB                    what it alone holds when the picture is at rest
    first picture         which part of its points differs from the picture at rest, and the box that holds them all

From another computer (session 0) Windows makes no swapchain. The program brings one of its own there (`pages/nowhere.rs`): the same
card, the same picture, and `true` is the moment at which the card was ready with it. What it does not say then: how long Windows takes
to show it, and from a key to the picture, for which a window waits for a screen. With a screen the program opens a device of its own
beforehand to be drawn unseen (`pages/unseen.rs`): on a real card that can make a cold start look 0.1 s better than people have it.

`cold`: no shader was ever put into its folder. `warm`: it ran before, and its engine runs, as after closing the window.
`--why`: one more start of the first program with the kit's profile: which threads, which calls, what waits.
`--holds`: instead of all that, a day in short: sessions come and go, many words stream, and what the window has in memory at each moment, by whom.
`--floor`: what Nova holds above the empty page that the makers of the kit measure, both built and measured in the same job, red when
 that is more than 30 MB, a minute after the start and in use.
`--day`: a whole day (`whole_day.py`), what the window holds in each part of it by owner, and red when more than 30 MB of it stay.
 Windows writes down who asked for what is still there. What its stand-in for a graphics card holds (`d3d10warp.dll`) is said by
 itself and is not in the 30: who has a card has none of it.
`--budget`: red when the first one is a tenth slower than the one before it, or its first picture often lacks something.
`--rest`: no start, but what one hour costs in which nobody does anything (`rests.py`).
`--afar`: no start, but how Nova is seen over Remote Desktop (`afar.py`).
`--proof`: that the budget sees it. One program against itself has to be green, and red when it is held back by a tenth.
`--parts`: where the memory lies, the window, the engine and the pages each by itself, see `parts_hold.py`.
`--draws`: what the drawing holds, and what of it goes out of sight, on the screen itself, see `draws_hold.py`.
`--grows`: what of the window itself grows with pages, step by step, see `parts_grow.py`.
`--streams`: instead of all that, what words that stream cost, see `streams.py`.
`--scrolls`: instead of all that, how a long page scrolls in Nova and in a plain window of the same engine, see `scrolls_windows.py`.
`--opens`: instead of all that, how long the first opening of a menu, the settings and a diagram takes, see `opens.py`.
`--tools`: only what the program with Nova's tools holds that each agent gets, see `tools_weigh.py`.
"""
import argparse, collections, ctypes, json, math, os, pathlib, random, re, shutil, socket, statistics, subprocess, sys, tempfile, time, traceback

import psutil
from PIL import Image, ImageChops

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from hidden import Control, Window, user

MARKS = ["main", "card", "driver", "gpu", "gpu_warm", "boot", "window", "gpu_joined", "renderer", "attached", "hooks", "frame", "interactive", "called", "greeted", "answered", "met", "asked", "read"]
# From the call for the engine to its words in the picture: they came to the program, and the thread that draws read them.
WORDS = ["called", "greeted", "met", "asked", "answered", "read"]
# What the thread that draws waits for before `main` is waited for by nobody who has the window that people get.
NO_WAIT = 150
SHOWN = ["main", "boot", "window", "hooks", "frame", "seen", "true", "cpu", "MB"]
# A tenth slower has to be red each time and not every second time, so the line is where the same program never comes.
TOO_SLOW = 1.05
_session = ctypes.c_ulong()
ctypes.windll.kernel32.ProcessIdToSessionId(os.getpid(), ctypes.byref(_session))
SCREEN = _session.value != 0
# The caret blinks and the clock goes on.
SAME = 0.004
# And nothing else in a first picture that is whole: a word is ten times as much.
CARET = 0.0002
# In so many starts the session in front has its words in the first picture.
WHOLE = 0.95
# The frame of the window, which a picture of it can have around what Nova draws.
EDGE = 10


def free():
    with socket.socket() as s: s.bind(("127.0.0.1", 0)); return s.getsockname()[1]


def marks(line):
    said = line("perf")
    launch = said.get("launch") or (said.get("perf") or {}).get("launch")
    if not launch: raise SystemExit(f"no marks: {str(said)[:600]}")
    return launch


def ends(at):
    """All that still has this folder in its line: it is new each time, so it is ours alone."""
    def ours(it):
        try: return any(str(at) in word for word in it.cmdline())
        except psutil.Error: return False
    them = [it for it in psutil.process_iter() if it.pid != os.getpid() and ours(it)]
    for it in them:
        try: it.kill()
        except psutil.Error: pass
    psutil.wait_procs(them, 5)


def given(win):
    """The pictures that the program gave to our own swapchain since the last look: when the card was ready, and the picture."""
    for file in sorted(win.gave.glob("*-*x*")):
        at, size = file.name.split("-")
        size = tuple(int(it) for it in size.split("x"))
        try:
            points = file.read_bytes()
            file.unlink()
        # Whoever looks for viruses may have it for a moment. The next look finds it, and those after it, in their order.
        except PermissionError: return
        yield float(at) * 1000 - win.born, Image.frombuffer("RGB", size, points, "raw", "BGRX", 0, 1).copy()


def apart(one, other):
    """Which part of the points differs."""
    if one.size != other.size: return 1.0
    grey = ImageChops.difference(one, other).convert("L").point(lambda it: 255 if it > 12 else 0)
    return grey.histogram()[255] / (one.size[0] * one.size[1])


def without(picture, box):
    if box: (picture := picture.copy()).paste((0, 0, 0), [round(it) for it in (box[0] - EDGE, box[1] - EDGE, box[0] + box[2] + EDGE, box[1] + box[3] + EDGE)])
    return picture


class Program:
    """One of those that are compared. It has the name that people start it by, for the driver keeps its shaders by that."""
    def __init__(self, exe, name, room):
        self.name, self.at, self.slowed = name, room / name, 0
        self.at.mkdir()
        self.exe = self.at / "Nova.exe"
        shutil.copy(exe, self.exe)
        self.count = 0
        # What the thread that draws waited for before `main`, in each cold start.
        self.waited = []

    def start(self, kind, env=None):
        """`kind`: which folder of work. The window, and when it was seen."""
        self.count += 1
        at = self.at / kind
        at.mkdir(exist_ok=True)
        (at / "unseen").mkdir(exist_ok=True)
        self.frames = at / f"frames-{self.count}"
        port = free()
        gave = at / f"gave-{self.count}"
        gave.mkdir()
        env = {**({} if SCREEN else {"NOVA_PRESENTED": str(gave)}), "LOCALAPPDATA": str(at / "local"), "NOVA_UNSEEN": str(at / "unseen"), "NOVA_FRAMES": str(self.frames), "STENCIL_LOG_DIR": str(at / "logs"), **(env or {})}
        (at / "local").mkdir(exist_ok=True)
        win = Window([str(self.exe), "--control", str(port), "--data", str(at / "data"), "--pretend"], at / "log.txt", env)
        run = psutil.Process(win.pid)
        if self.slowed: run.suspend(); time.sleep(self.slowed / 1000); run.resume()
        win.gave = gave
        win.born, win.cpu, end = run.create_time() * 1000, None, time.time() + 90
        while time.time() < end and win.cpu is None:
            # In session 0 Windows calls no window visible. There it is seen when it has given its first picture.
            for size, hwnd, pid, _ in win.all(not SCREEN) if SCREEN or any(gave.glob("*-*x*")) else ():
                if pid == win.pid and size > 100_000:
                    win.hwnd, win.seen = hwnd, time.time() * 1000 - win.born
                    spent = run.cpu_times(); win.cpu = spent.user + spent.system
            time.sleep(0.004)
        if win.cpu is None: raise SystemExit(f"{self.name}: no window\n{(at / 'log.txt').read_text(errors='replace')[-4000:]}")
        win.at, win.port = at, port
        return win

    def measures(self, kind, engine, looks=None):
        """One start, all of its numbers, and the proof that the picture is true."""
        win = self.start(kind)
        whose, shots = win.hwnd, []
        try:
            end = time.time() + 6
            while time.time() < end:
                at = time.time() * 1000 - win.born
                if SCREEN: shots.append((at, win.shot(by_itself=False)))
                else:
                    shots += given(win)
                    # It gives only those that differ, and the last one is late by what the card and the disk take.
                    if shots and at - max([win.seen, *(t for n, (t, it) in enumerate(shots) if n and apart(it, shots[n - 1][1]) >= SAME)]) > 1500: break
                    time.sleep(0.05)
                    continue
                # At rest it is the same for a second.
                late = [it for t, it in shots if at - t < 1000]
                if at - shots[0][0] > 1200 and all(apart(it, shots[-1][1]) < SAME for it in late): break
                time.sleep(0.01 if len(shots) < 25 else 0.1)
            if not shots: raise SystemExit(f"no picture\n{(win.at / 'log.txt').read_text(errors='replace')[-4000:]}")
            last = shots[-1][1]
            line = Control(win.port)
            launch = marks(line)
            base = launch["main_epoch_ms"] - win.born
            # The kit counts from the first mark, whichever that is.
            row = {"main": base + launch.get("main", 0), **{it: base + launch[it] for it in MARKS[1:] if it in launch}, "seen": win.seen, "cpu": win.cpu}
            row["true"] = next(t for n, (t, _) in enumerate(shots) if all(apart(it, last) < SAME for _, it in shots[n:]))
            row["first"] = apart(shots[0][1], last)
            if kind.startswith("cold"):
                self.waited.append(row["main"])
                # One late start is the computer's. What the program itself waits for, no start goes without.
                if len(self.waited) >= 3 and min(self.waited) > NO_WAIT: raise SystemExit(f"NOT AS PEOPLE HAVE IT: this program waits {min(self.waited):.0f} ms or more before it begins with its window")
            # The computer's own numbers are not known sooner than they were counted, and they push nothing aside.
            meter = next((it["rect"] for it in line("tree #foot-says").get("nodes") or []), None)
            # The first shot can be of the second picture already, so when the thread that draws read them counts too.
            row["whole"] = float(row.get("read", 0) <= row["frame"] and apart(without(shots[0][1], meter), without(last, meter)) < CARET)
            row["MB"] = psutil.Process(win.pid).memory_info().private / 1e6
            # Painted: many colours. Content: what a person writes into is there. The same window: no other came instead.
            colours = len(last.resize((160, 100)).getcolors(20000) or [0] * 20000)
            there = {it: any(box["rect"][2] > 0 for box in line(f"tree {it}").get("nodes") or []) for it in ("#new-tab", "#settings")}
            row["true picture"] = whose == win.hwnd and user.IsWindow(whose) and colours > 20 and all(there.values())
            row["later"] = ImageChops.difference(shots[0][1], last).getbbox()
            if looks:
                last.save(looks)
                shots[0][1].save(looks.with_stem(f"{looks.stem}-first"))
            if not row["true picture"]: raise SystemExit(f"NOT A TRUE PICTURE: {colours} colours, {there}")
            return row
        finally:
            line = None
            if engine:
                # As a person closes it: its engine goes on.
                win.end()
            else: ends(win.at)

    def types(self, kind, many=40):
        """From a key that the system hands over to the picture that has it: `in` by the program's own clock, `out` seen from here."""
        win = self.start(kind)
        try:
            time.sleep(3)
            line = Control(win.port)
            for it in ('click "#new-tab"', 'click ".pane.on .talk .field"'):
                if not (said := line(it)).get("ok"): raise SystemExit(f"{it}: {said}")
                time.sleep(1)
            inside, shown, out = self.frames.with_suffix(".input"), self.frames.with_suffix(".shown"), []
            # The program only adds to one that is there.
            inside.write_text("")
            for n in range(many):
                time.sleep(0.15 + random.random() / 30)
                at = time.time()
                user.PostMessageW(win.hwnd, 0x102, ord("nova "[n % 5]), 1)
                time.sleep(0.12)
                after = [float(it) for it in shown.read_text().split() if float(it) >= at]
                if after: out.append((after[0] - at) * 1000)
            took = [float(it) for it in inside.read_text().split()] if inside.exists() else []
            text = str(line("tree .pane.on .talk .field"))
            if "nova nova" not in text.replace("\u00a0", " "): raise SystemExit(f"the letters are not there: {text[:500]}")
            return {"in": took, "out": out}
        finally: ends(win.at)


def fills(program, kind, many=2000):
    """A folder with so many sessions. A Nova that pretends began it, so the tables are those of that Nova."""
    import sqlite3, uuid
    win = program.start(kind)
    time.sleep(4)
    line = Control(win.port)
    for it in ('click "#new-tab"', 'click ".pane.on .talk .field"', 'commit "say Hello."', "key Enter"):
        if not (said := line(it)).get("ok"): raise SystemExit(f"{it}: {said}")
        time.sleep(1)
    time.sleep(3)
    line = None
    win.end(); ends(win.at)
    db = sqlite3.connect(win.at / "data/nova.db")
    rev, = db.execute("SELECT rev FROM host").fetchone()
    told = [json.loads(it) for it, in db.execute("SELECT json FROM rows")]
    like = next((it["thing"] for it in told if "thing" in it and "thread" in (it["thing"]["kind"] if isinstance(it["thing"]["kind"], dict) else {})), None)
    if not like: raise SystemExit(f"no session to begin with: {str(told)[:900]}")
    luck, now = random.Random(7), int(time.time() * 1000)
    for n in range(many):
        rev += 1
        at = now - (n + 1) * 600_000
        id_ = uuid.UUID(int=at << 80 | 7 << 76 | luck.getrandbits(12) << 64 | 2 << 62 | luck.getrandbits(62))
        it = {**like, "id": str(id_), "rev": rev, "name": f"Made up {n}", "mark": "seen", "settled": n > 60, "made": at, "touched": at}
        db.execute("INSERT INTO rows (id, rev, json) VALUES (?, ?, ?)", (id_.bytes, rev, json.dumps({"thing": it}, separators=(",", ":"))))
    db.execute("UPDATE host SET rev = ?", (rev,)); db.execute("UPDATE starts SET last = ?", (rev,))
    db.commit(); db.execute("PRAGMA wal_checkpoint(TRUNCATE)"); db.close()


middle = statistics.median


def within(them): return sorted(them)[math.ceil(len(them) * .95) - 1]


def table(rows, programs):
    for title, takes in (("middle", middle), ("19 of 20 within", within)):
        print(f"\n{title + ', ms from the start of the process':50}" + "".join(f"{it:>9}" for it in SHOWN))
        for (kind, name), them in rows.items():
            if kind == "types": continue
            print(f"{kind:20}{name:14}n {len(them):<14}" + "".join(f"{takes([it[key] for it in them if key in it]):9.{2 if key == 'cpu' else 0}f}" for key in SHOWN))
    print(f"\n{'the words of the session, middle':50}" + "".join(f"{it:>9}" for it in WORDS))
    for (kind, name), them in rows.items():
        if kind == "types": continue
        have = [[it[key] for it in them if key in it] for key in WORDS]
        print(f"{kind:20}{name:30}" + "".join(f"{middle(it):9.0f}" if it else f"{'-':>9}" for it in have))
    for name in programs:
        if them := rows.get(("types", name)): print(f"a key to its picture {name:12}" + "  ".join(f"{side}: middle {middle(them[side]):.1f}, 19 of 20 within {sorted(them[side])[int(len(them[side]) * .95)]:.1f}, n {len(them[side])}" for side in them if them[side]))


# ---- why

def symbols(exe):
    """The names of the places in the program, from what the linker wrote beside it."""
    tool = shutil.which("llvm-symbolizer") or r"C:\Program Files\LLVM\bin\llvm-symbolizer.exe"
    if not pathlib.Path(tool).exists(): return lambda places: {it: it for it in places}
    def names(places):
        places = sorted(places)
        said = subprocess.run([tool, f"--obj={exe}", "--relative-address", "--functions=short", "--no-inlines", "--output-style=GNU"], input="\n".join(places) + "\n", capture_output=True, text=True).stdout.splitlines()
        return dict(zip(places, [re.sub(r"::h[0-9a-f]{16}$", "", it) for it in said[::2]]))
    return names


def why(program, exe, kind):
    """The kit's own profile of one start, told in words."""
    logs = program.at / kind / "logs"
    for old in logs.glob("*.trace.json"): old.unlink()
    win = program.start(kind, {"STENCIL_TRACE": "1"})
    os.environ.pop("STENCIL_TRACE", None)
    time.sleep(4)
    said = Control(win.port)
    launch = marks(said)
    said("trace stop"); time.sleep(2)
    said = None
    ends(win.at)
    for file in logs.glob("*.trace.json"):
        if (out := os.environ.get("STARTS_OUT")): shutil.copy(file, out)
        tells(json.loads(file.read_text(encoding="utf-8", errors="replace")), launch, symbols(exe))


def tells(all_, launch, names):
    threads = {it["tid"]: it["args"]["name"] for it in all_ if it.get("name") == "thread_name"}
    mark = {}
    for it in all_:
        if it.get("ph") == "i" and (m := it.get("args", {}).get("mark")): mark.setdefault(m, it["ts"])
    print("\nmarks in the profile, ms:", {k: round(v / 1000, 1) for k, v in sorted(mark.items(), key=lambda it: it[1])}, "\nby the kit:", launch)
    # The profile begins after `main`, and one of the marks may be older than it.
    know = next(it for it in ("hooks", "attached", "renderer", "boot") if it in mark and it in launch)
    at = lambda name: mark.get(name, mark[know] + (launch[name] - launch[know]) * 1000)
    begin, hooks, frame = at("main"), at("hooks"), at("frame")
    spans, open_ = [], collections.defaultdict(list)
    for it in all_:
        if it.get("ph") == "B": open_[it["tid"]].append(it)
        elif it.get("ph") == "E" and open_[it["tid"]]:
            b = open_[it["tid"]].pop()
            spans.append((b["ts"], it["ts"], len(open_[it["tid"]]), it["tid"], b["name"], b.get("args") or {}))
    draws = next((tid for a, b, _, tid, name, _ in spans if name == "frame"), None)
    for title, a0, b0 in (("before hooks", begin, hooks), ("hooks to frame", hooks, frame)):
        print(f"\n== {title}: {(b0 - a0) / 1000:.1f} ms. What the thread that draws did, 1 ms and more")
        for a, b, deep, tid, name, args in sorted(spans):
            if tid == draws and b > a0 and a < b0 and b - a >= 1000: print(f"  {(a - begin) / 1000:8.1f} {(b - a) / 1000:8.1f}  {'  ' * deep}{name} {str(args)[:110] if args else ''}")
        print(f"-- {title}: the other threads, 3 ms and more")
        for a, b, deep, tid, name, args in sorted(spans):
            if tid != draws and b > a0 and a < b0 and b - a >= 3000: print(f"  {(a - begin) / 1000:8.1f} {(b - a) / 1000:8.1f}  {threads.get(tid, tid)}: {'  ' * deep}{name} {str(args)[:110] if args else ''}")
    # A stack for each millisecond in which a thread ran.
    nodes, stacks, clock = {}, [], {}
    for it in all_:
        if it.get("ph") != "P": continue
        data, tid = it["args"]["data"], it["tid"]
        if it["name"] == "Profile": clock[tid] = data["startTime"]; continue
        for node in data["cpuProfile"]["nodes"]: nodes[tid, node["id"]] = (node.get("parent"), node["callFrame"]["functionName"], node["callFrame"]["url"])
        for leaf, more in zip(data["cpuProfile"]["samples"], data["timeDeltas"]):
            clock[tid] = clock.get(tid, 0) + more; stacks.append((clock[tid], tid, leaf))
    name = names({f for _, f, url in nodes.values() if url.lower() == "nova.exe" and f.startswith("0x")})
    word = lambda f, url: name.get(f, f) if url.lower() == "nova.exe" else url
    def frames(tid, leaf):
        while leaf: parent, f, url = nodes[tid, leaf]; yield word(f, url), url; leaf = parent
    for title, a0, b0 in (("main to frame", begin, frame), ("hooks to frame", hooks, frame)):
        by, self_, with_, module, mine = (collections.Counter() for _ in range(5))
        for t, tid, leaf in stacks:
            if not a0 <= t <= b0: continue
            line = list(frames(tid, leaf)); by[threads.get(tid, str(tid)) + (" (draws)" if tid == draws else "")] += 1
            if not line: continue
            self_[line[0][0]] += 1; module[line[0][1]] += 1
            for f in {f for f, _ in line}: with_[f] += 1; mine[f] += tid == draws
        print(f"\n== {title}: stacks, one for each ms that a thread ran ({sum(by.values())} in {(b0 - a0) / 1000:.0f} ms)")
        for what, c, most in (("threads", by, 40), ("modules", module, 14), ("functions, with what they call", with_, 90), ("functions alone", self_, 40), ("the thread that draws, with what it calls", mine, 70)):
            print(f"-- {what}"); print("\n".join(f"  {n:6} {it[:170]}" for it, n in c.most_common(most) if n))
    sys.stdout.flush()


# ---- what it holds

class Piece(ctypes.Structure):
    _fields_ = [("base", ctypes.c_ulonglong), ("whole", ctypes.c_ulonglong), ("first", ctypes.c_ulong), ("part", ctypes.c_ushort), ("size", ctypes.c_ulonglong), ("state", ctypes.c_ulong), ("may", ctypes.c_ulong), ("kind", ctypes.c_ulong)]


def pieces(pid, where=False):
    """What the program has for itself alone, in bytes by the piece that it asked the system for: how much, and what kind. And `where`."""
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.OpenProcess.restype = ctypes.c_void_p
    kernel.VirtualQueryEx.argtypes = [ctypes.c_void_p, ctypes.c_ulonglong, ctypes.c_void_p, ctypes.c_size_t]
    kernel.CloseHandle.argtypes = [ctypes.c_void_p]
    kernel.ReadProcessMemory.argtypes = [ctypes.c_void_p, ctypes.c_ulonglong, ctypes.c_void_p, ctypes.c_size_t, ctypes.c_void_p]
    it, at, all_ = kernel.OpenProcess(0x400 | 0x10, False, pid), 0, {}
    if not it: raise SystemExit(f"the program does not open: {ctypes.get_last_error()}")
    piece = Piece()
    while kernel.VirtualQueryEx(it, at, ctypes.byref(piece), ctypes.sizeof(piece)):
        # Committed. Of what lies in a file only the pages that were written count, and those the system does not tell here.
        if piece.state == 0x1000 and piece.kind == 0x20000:
            one = all_.setdefault(piece.whole, [0, "data"])
            if not one[0]:
                begins, got = ctypes.create_string_buffer(48), ctypes.c_size_t()
                kernel.ReadProcessMemory(it, piece.base, begins, 48, ctypes.byref(got))
                one += [piece.first, begins.raw[:got.value]] + [piece.whole] * where
            one[0] += piece.size
            # The page under a stack that says when it has to grow.
            if piece.may & 0x100: one[1] = "stack"
        at = piece.base + piece.size
    kernel.CloseHandle(it)
    return list(all_.values())


def says(name, win, line):
    """One moment: what the system counts, what the kit counts, and the largest pieces."""
    run, all_ = psutil.Process(win.pid), sorted(pieces(win.pid), key=lambda it: -it[0])
    stats = line("stats")
    stats = stats.get("stats") or stats
    card = stats.get("gpu") or {}
    stacks = [n for n, kind, *_ in all_ if kind == "stack"]
    print(f"HOLDS {name:44} {run.memory_info().private / 1e6:6.1f} MB, in RAM {run.memory_info().rss / 1e6:6.1f}, {run.num_threads()} threads with {sum(stacks) / 1e6:.1f}, nodes {stats.get('nodes')}, images {stats.get('images')}")
    print(f"      the card: {json.dumps(card)[:700]}")
    sizes = collections.Counter()
    for n, kind, *_ in all_:
        if kind == "data": sizes[next((it for it in (16, 4, 1) if n >= it << 20), 0)] += n
    small = [n for n, kind, *_ in all_ if kind == "data" and n < 1 << 20]
    print(f"      {len(small)} smaller ones, most often " + ", ".join(f"{c} of {n / 1e3:.0f} KB" for n, c in collections.Counter(small).most_common(8)))
    # Who asked for many of one size: how it may be used (4 written, 40 hexadecimal run), and what it begins with.
    most = collections.Counter(small).most_common(1)[0][0]
    those = [it for it in all_ if it[0] == most]
    print(f"      those of {most}: {dict(collections.Counter(hex(it[2]) for it in those))}, begin with " + " | ".join(those[n * len(those) // 6][3].hex() for n in range(6)))
    print("      pieces of 16, 4, 1 MB and more, and smaller: " + ", ".join(f"{sizes[it] / 1e6:.1f}" for it in (16, 4, 1, 0)) + ". The largest: " + " ".join(f"{n / 1e6:.1f}" for n, *_ in all_[:24]), flush=True)


def owned(name, win):
    """By owner, as the window says it itself (`src/weighs.rs`). That opens a tab, so it comes last."""
    import whole_day
    # A Nova of before the command says nothing of itself. What it holds stands above.
    try: by = whole_day.owners(whole_day.Line(win.port), win.at / "data")
    except SystemExit as why: return print(f"OWNERS {name}: {str(why)[:120]}", flush=True)
    print(f"OWNERS {name}: {psutil.Process(win.pid).memory_info().private / 1e6:.1f} MB with that tab. " + ", ".join(f"{what} {mb:.1f}" for what, mb in by.items() if mb >= 0.05), flush=True)


FENCE = "```"
# So many MB more than after its start may a window hold after a whole day and five minutes of rest.
MORE = 30


def holds(program, kind, rounds=3, many=10):
    """A day in short: sessions with words, code, a table and a diagram come and go, round after round."""
    win = program.start(kind)
    try:
        time.sleep(3)
        line, count = Control(win.port), 0
        def does(*all_, rest=0.3):
            for it in all_:
                if not (said := line(it)).get("ok"): raise SystemExit(f"{it}: {said}")
                time.sleep(rest)
        says("at rest after the start", win, line)
        time.sleep(12)
        says("12 seconds later", win, line)
        for turn in range(rounds):
            for _ in range(many):
                count += 1
                words = f"say **Part {count}** The till was read {count} times, and `cargo test {count}` said so.\\n\\n{FENCE}rust\\nfn pays_{count}() -> u32 {{\\n    {count}\\n}}\\n{FENCE}\n"
                words += "say | Day | Sum |\\n|---|---|\\n" + "".join(f"| {n} | {n * count} |\\n" for n in range(9)) + "\n"
                words += f"say {FENCE}mermaid\\nflowchart LR\\nA[Order {count}] --> B[Paid {count}]\\nB --> C[Sent]\\n{FENCE}\n"
                words += f"say Over {count}."
                does('click "#new-tab"', 'click ".pane.on .talk .field"', "commit " + json.dumps(words), 'click ".pane.on .send"')
                end = time.time() + 20
                while f"Over {count}." not in (stands := json.dumps(line("tree .pane.on .answer"), ensure_ascii=False).replace("\u00a0", " ")):
                    if time.time() > end: raise SystemExit(f"it never said Over {count}. {stands[-1500:]}")
                    time.sleep(0.1)
                time.sleep(0.4)
            says(f"round {turn + 1}: {many} sessions more, in tabs", win, line)
            does(*['key Cmd+w'] * many, rest=0.15)
            time.sleep(12)
            says("  their tabs closed", win, line)
        # Words that come in, one answer after the other in one session.
        does('click "#new-tab"', 'click ".pane.on .talk .field"', 'commit "say Now many words."', 'click ".pane.on .send"', rest=1)
        for turn in range(1, 13):
            does('click ".pane.on .talk .field"', 'commit "stream 10"', "key Enter", rest=4)
            # An answer gets larger while words come in. Of its words only the first 200 letters are told.
            stand = lambda: [it["rect"] for it in line("tree .pane.on .answer").get("nodes") or []]
            early = stand(); time.sleep(3)
            if stand() == early: raise SystemExit(f"nothing was written in answer {turn}: {early}")
            time.sleep(4.5)
            if turn in (1, 4, 12): says(f"{turn} answers of ten seconds streamed", win, line)
        does("key Cmd+w", rest=12)
        says("  its tab closed", win, line)
        does('click "#settings"', rest=2)
        says("the settings are open", win, line)
        does("key Escape", rest=12)
        says("and shut", win, line)
        time.sleep(60)
        says("a minute later", win, line)
        line = None
        owned("a minute later", win)
    finally: ends(win.at)
    win = program.start(kind)
    try: time.sleep(15); owned("15 seconds after a start", win)
    finally: ends(win.at)


def heap(programs):
    """A trial: who holds the heap of a window that rests, and what it would be otherwise."""
    for it in programs:
        filled = False
        for kind, tries in (("warm", ""), ("warm", ""), ("warm", "nohold"), ("warm", "noprobe"), ("warm", "nohold,noprobe"), ("warm", "ownold"), ("warm", "ownnew"), ("warm", "plain"), ("warm", "late"), ("warm", "plain,late"), ("warm", ""), ("warm-2000", ""), ("warm-2000", "ownold"), ("warm-2000", "ownnew")):
            if kind == "warm-2000" and not filled: fills(it, kind); filled = True
            name = f"{it.name} {kind} with {tries or 'nothing else'}"
            win = it.start(kind, {"NOVA_TRY": tries or "marks"})
            try:
                time.sleep(15)
                says(name, win, Control(win.port))
                owned(name, win)
                print((win.at / "data/memory.txt").read_text(encoding="utf-8", errors="replace"), flush=True)
            except Exception as why: print(f"{name}: {why!r}", flush=True)
            finally: ends(win.at)


def who(program):
    """A trial: who asked for each piece of the heap, as Windows notes it when it is told to, read with one of its own debugging tools."""
    kits, out = pathlib.Path(os.environ.get("ProgramFiles(x86)", "C:/Program Files (x86)")) / "Windows Kits/10/Debuggers/x64", pathlib.Path(os.environ["STARTS_OUT"])
    print("TOOLS", kits, sorted(it.name for it in kits.glob("*.exe")) if kits.is_dir() else "are not there", flush=True)
    umdh = kits / "umdh.exe"
    if not umdh.exists(): return
    # FLG_USER_STACK_TRACE_DB, for programs of this name alone.
    key = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\Nova.exe"
    subprocess.run(["reg", "add", key, "/v", "GlobalFlag", "/t", "REG_DWORD", "/d", "0x1000", "/f"], check=True)
    env = {**os.environ, "_NT_SYMBOL_PATH": rf"srv*{out.parent}\symbols*https://msdl.microsoft.com/download/symbols"}
    win = program.start("warm", {"NOVA_TRY": "marks"})
    try:
        time.sleep(15)
        says("with who asked noted", win, Control(win.port))
        raw = out / "heap-raw.txt"
        said = subprocess.run([umdh, f"-p:{win.pid}", f"-f:{raw}"], capture_output=True, text=True, errors="replace", env=env, timeout=300)
        print("UMDH", said.returncode, said.stdout[-800:], said.stderr[-800:], flush=True)
        # Which library lies where, for paths that stay numbers.
        (out / "libraries.txt").write_text("\n".join(f"{it.addr} {it.rss} {it.path}" for it in psutil.Process(win.pid).memory_maps(grouped=False) if it.path.lower().endswith((".dll", ".exe"))), encoding="utf-8")
        named = out / "heap-named.txt"
        said = subprocess.run([umdh, "-d", raw, f"-f:{named}"], capture_output=True, text=True, errors="replace", env=env, timeout=900)
        print("UMDH", said.returncode, said.stdout[-800:], said.stderr[-800:], flush=True)
    finally:
        ends(win.at)
        subprocess.run(["reg", "delete", key, "/f"])
    whose(named if named.exists() else raw)


def whose(file):
    """By library and by what it did: the first call that is not one of the heap's own."""
    helpers = re.compile(r"^(ntdll|kernelbase|kernel32|ucrtbase|msvcrt|msvcp\w*|vcruntime\w*|combase|ole32|oleaut32|rpcrt4)!|!(malloc|operator new|_?calloc|_?realloc)", re.I)
    sums, calls, now = collections.Counter(), collections.Counter(), None
    for it in file.read_text(encoding="utf-8", errors="replace").splitlines():
        if (head := re.match(r"\+?\s*([0-9a-fA-F]+)\s.*alloc.*BackTrace", it)) and not it.startswith("//"):
            size = re.match(r"\+?\s*(\d+)\s", it)
            now = int(size[1]) if size and "0x" not in it else int(head[1], 16)
        elif now and "!" in it and not helpers.search(it.strip()):
            at = it.strip()
            sums[at.split("!")[0]] += now; calls[at.split("+")[0]] += now
            now = None
    print("WHO " + ", ".join(f"{name} {n / 1e6:.2f}" for name, n in sums.most_common(20)), flush=True)
    for name, n in calls.most_common(40): print(f"WHO   {n / 1e6:6.2f} MB  {name}", flush=True)


def kits_page(room):
    """The program by which the makers of the kit measure an empty page (`bench/perf`, `startup`), built from the kit that Nova has."""
    rev = re.search(r'stencil-ui = .*rev = "(.{7})', pathlib.Path(__file__).parents[1].joinpath("Cargo.toml").read_text())[1]
    home = pathlib.Path(os.environ.get("CARGO_HOME") or pathlib.Path.home() / ".cargo")
    kit = next((home / "git/checkouts").glob(f"tern-*/{rev}"))
    # Its lock file is written anew by a build, and cargo's own folder is not ours.
    at = room / "kit"
    for it in ("lib", "vendor", "bench", ".cargo"): shutil.copytree(kit / it, at / it)
    for it in ("Cargo.toml", "rust-toolchain.toml"): shutil.copy(kit / it, at)
    subprocess.run(["cargo", "build", "--release", "-q", "-p", "ui-bench", "--target-dir", str(at / "target")], cwd=at / "bench", check=True)
    return at / "target/release/ui-bench-stencil.exe"


def floor(programs, room, rounds=3):
    """In MB that each asked for, a minute after its start: the kit's page, Nova that nobody touched, and Nova with four talks opened."""
    page, rows = kits_page(room), collections.OrderedDict()
    for turn in range(rounds):
        at = room / f"page-{turn}"; at.mkdir()
        win = Window([str(page), "--case", "startup", "--idle-ms", "3600000"], at / "log.txt")
        try:
            time.sleep(60)
            rows.setdefault("the kit's empty page", []).append(psutil.Process(win.pid).memory_info().private / 1e6)
        finally: win.end()
        if "first_frame" not in (said := (at / "log.txt").read_text(errors="replace")): raise SystemExit(f"the kit's page drew nothing: {said[-600:]}")
        for it in programs:
            for used in (False, True):
                kind = f"floor-{turn}-{used}"
                win = it.start(kind); born = time.time()
                try:
                    line = Control(win.port)
                    for n in range(4 * used):
                        words = f"say **Part {n}** " + "\\n\\n".join(f"Part {it} of what was said, with words enough to fill a line or two." for it in range(40))
                        for word in ('click "#new-tab"', 'click ".pane.on .talk .field"', "commit " + json.dumps(words), 'click ".pane.on .send"'):
                            if not (said := line(word)).get("ok"): raise SystemExit(f"{word}: {said}")
                            time.sleep(0.4)
                        time.sleep(2)
                    time.sleep(max(0, born + 60 - time.time()))
                    rows.setdefault(f"{it.name}, {'in use' if used else 'at rest'}", []).append(psutil.Process(win.pid).memory_info().private / 1e6)
                finally: ends(win.at)
        print("FLOOR", turn, {name: round(all_[-1], 1) for name, all_ in rows.items()}, flush=True)
    page = middle(rows["the kit's empty page"])
    for name, all_ in rows.items(): print(f"FLOOR {name:24} {middle(all_):6.1f} MB, {middle(all_) - page:+6.1f} beside the kit's")
    over = {name: middle(all_) - page for name, all_ in rows.items() if name.startswith("this") and middle(all_) - page > MORE}
    if over: raise SystemExit(f"more than {MORE} MB above the kit's empty page: " + ", ".join(f"{name} {mb:.0f}" for name, mb in over.items()))


def day(program, rest, out):
    """The day of `whole_day.py` in the real window, and what is left of it. In MB, by the system's count of what is its own."""
    import whole_day
    win = program.start("day")
    whole_day.begun(whole_day.Line(win.port), win.at / "data", lambda: (win.end(), ends(win.at)))
    win = program.start("day")
    run, line = psutil.Process(win.pid), whole_day.Line(win.port)
    # From the first rest on, so that only what the day adds is told.
    asks = lambda *words: subprocess.run(["wpr", *map(str, words)], check=True, stdout=subprocess.DEVNULL)

    def tells(when):
        own, it, tabs = run.memory_info().private / 1e6, line("stats"), len(line.tabs())
        by = whole_day.owners(line, win.at / "data")
        print(f"DAY {program.name}, {when}: {own:.0f} MB; {it.get('nodes')} nodes, {it.get('images')} pictures, {tabs} tabs")
        print(whole_day.card(it))
        print("".join(f"      {mb:8.2f} MB  {name}\n" for name, mb in by.items() if mb >= 0.05), end="", flush=True)
        if not began: began.append(asks("-start", "VirtualAllocation", "-filemode"))
        return own
    began = []
    try:
        first, last = whole_day.lives(line, win.at / "data", tells, rest)
        asks("-stop", win.at / "asked.etl")
        import draws_hold
        whose = draws_hold.keeps(win.at / "asked.etl", win.pid, out / f"day-{program.name}.txt.gz")
    finally: ends(win.at)
    card = whose.get("d3d10warp.dll", 0)
    print(f"THE DAY LEFT {last - first:.0f} MB in {program.name}, {card:.0f} of them with the stand-in for a card. So {last - first - card:.0f}, of at most {MORE}", flush=True)
    return last - first - card


def turns(programs, kinds, rounds, held={}):
    """Each kind of start of each program, by turns. `held`: so many ms the first program is held back."""
    rows = collections.OrderedDict()
    for kind in kinds:
        programs[0].slowed = held.get(kind, 0)
        for turn in range(rounds):
            first = turn % len(programs)
            for it in programs[first:] + programs[:first]:
                at = f"cold-{it.count + 1}" if kind == "cold" else kind
                row = it.measures(at, kind != "cold")
                if kind == "cold": shutil.rmtree(it.at / at, ignore_errors=True)
                rows.setdefault((kind, it.name), []).append(row)
                print(f"{turn:3} {kind:10}{it.name:8}" + " ".join(f"{key} {row[key]:.0f}" for key in [*MARKS, "seen", "true"] if key in row) + f" cpu {row['cpu']:.2f} s, {row['MB']:.0f} MB, first picture {row['first']:.1%} from the last, in {row['later']}", flush=True)
    programs[0].slowed = 0
    return rows


def slower(rows, kinds):
    """How the first compares with the one before it, each start with the one beside it, and where it is too slow."""
    bad = []
    print()
    for kind in kinds:
        for key in ("frame", "true"):
            now, was = ([it[key] for it in rows[kind, name]] for name in ("this", "before"))
            ratio = middle(a / b for a, b in zip(now, was))
            print(f"{kind:10} {key:6} {middle(was):7.0f} before, {middle(now):7.0f} now: {ratio:.3f}")
            what = "the first picture" if key == "frame" else "the true one"
            if ratio > TOO_SLOW: bad.append(f"{kind}: {ratio:.2f} times as long to {what}")
        now, was = (statistics.mean(it["whole"] for it in rows[kind, name]) for name in ("this", "before"))
        print(f"{kind:10} whole  {was:7.0%} before, {now:7.0%} now: starts whose first picture lacks nothing")
        # Only there is a session in front.
        if kind == "warm-2000" and now < WHOLE: bad.append(f"{kind}: the first picture lacked something in {1 - now:.0%} of the starts")
    return bad


def same_picture(out, kinds):
    """Where the two pictures at rest differ. The meter of the computer in the footer always does, and the caret may."""
    for kind in kinds:
        one, other = (Image.open(out / f"{kind}-{name}.png").convert("RGB") for name in ("this", "before"))
        print(f"{kind:10} picture at rest: {apart(one, other) * 100:.3f} % differs, all of it in {ImageChops.difference(one, other).getbbox()} of {one.size}")


def main():
    ask = argparse.ArgumentParser()
    ask.add_argument("exes", nargs="+", type=pathlib.Path, help="up to three; the third one stands in the table only")
    # With 20, starts drawn anew from those of one job made the budget wrong six times in a thousand.
    ask.add_argument("--rounds", type=int, default=20)
    ask.add_argument("--why", action="store_true")
    ask.add_argument("--budget", action="store_true")
    ask.add_argument("--proof", action="store_true")
    ask.add_argument("--tools", action="store_true")
    ask.add_argument("--holds", action="store_true")
    ask.add_argument("--parts", action="store_true")
    ask.add_argument("--ways", nargs="?", const="all", help="with --parts: what each word to the engine of the pages brings, or only those of these numbers: 0,7,8")
    ask.add_argument("--heavy", action="store_true", help="with --parts: pages that hold as much as those of people")
    ask.add_argument("--tabs", type=int, default=5, help="with --parts: so many pages are open, 5 to 40")
    ask.add_argument("--day", action="store_true")
    ask.add_argument("--floor", action="store_true")
    ask.add_argument("--afar", action="store_true", help="how it is seen over Remote Desktop (afar.py)")
    ask.add_argument("--grows", action="store_true")
    ask.add_argument("--scrolls", action="store_true")
    ask.add_argument("--streams", action="store_true")
    ask.add_argument("--draws", action="store_true")
    ask.add_argument("--opens", nargs="?", type=int, const=0, help="so many rounds, without a number 8 at the most")
    ask.add_argument("--heap", action="store_true")
    ask.add_argument("--kinds", default="cold,warm,warm-2000")
    ask.add_argument("--rest", nargs="?", const="front,behind,away,shut,terminal,server")
    ask.add_argument("--seconds", type=int, default=60)
    ask = ask.parse_args()
    if ask.tools:
        import tools_weigh
        # Beside it the tools by themselves: so much is only the window around them.
        root = pathlib.Path(__file__).resolve().parents[2]
        subprocess.run(["cargo", "build", "--release", "--locked", "-p", "nova-mcp"], cwd=root, check=True)
        return tools_weigh.main([*(it.resolve() for it in ask.exes), root / "target/release/nova-mcp.exe"])
    if ask.afar:
        import afar
        return afar.main([it.resolve() for it in ask.exes])
    out = pathlib.Path(os.environ.get("STARTS_OUT") or tempfile.mkdtemp(prefix="starts-out-"))
    out.mkdir(exist_ok=True)
    os.environ["STARTS_OUT"] = str(out)
    room = pathlib.Path(tempfile.mkdtemp(prefix="starts-"))
    if ask.proof: ask.exes = ask.exes[:1] * 2
    if ask.draws:
        # A program of its own: this one stands on a desktop that nobody sees.
        it = subprocess.run([sys.executable, "-B", str(pathlib.Path(__file__).with_name("draws_hold.py")), *(str(it.resolve()) for it in ask.exes), *["--why"] * ask.why])
        raise SystemExit(it.returncode)
    kinds, names = ask.kinds.split(","), ["this", "before", "third"][:len(ask.exes)]
    programs = [Program(exe.resolve(), name, room) for exe, name in zip(ask.exes, names)]
    if not SCREEN: print("NO SCREEN: session 0. The card draws, nothing is shown, and no key is measured")
    print(f"{psutil.cpu_count()} processors, {psutil.virtual_memory().total >> 30} GB, rounds {ask.rounds}, " + ", ".join(f"{name} {exe.stat().st_size / 1e6:.1f} MB" for name, exe in zip(names, ask.exes)), flush=True)
    try:
        if ask.grows:
            import parts_grow, parts_hold
            return parts_grow.main(programs[0], min(ask.rounds, 3), parts_hold.serves(), ask.exes[0])
        if ask.parts:
            import parts_hold
            return parts_hold.ways(programs[0], min(ask.rounds, 2), ask.ways) if ask.ways else parts_hold.main(programs, min(ask.rounds, 3), "heavy" if ask.heavy else "page", min(max(ask.tabs, 5), 40))
        if ask.floor: return floor(programs, room, min(ask.rounds, 3))
        if ask.day:
            left = [day(it, 300, out) for it in programs]
            if left[0] > MORE: raise SystemExit(f"THE DAY LEFT {left[0]:.0f} MB, and {MORE} are the most")
            return
        if ask.rest:
            from rests import rest
            return rest(programs, ask.seconds, ask.rest.split(","))
        if ask.streams:
            import streams
            return streams.by_turns(programs, ask.rounds)
        if ask.opens is not None:
            import opens
            opens.by_turns(programs, ask.opens or min(ask.rounds, 8))
            # Both in one job, so that the two programs are built once.
            if not ask.holds and not ask.heap: return
        if ask.heap:
            try: who(programs[0])
            except Exception as why: print(f"WHO failed: {why!r}", flush=True)
            return heap(programs[:1])
        if ask.scrolls:
            import scrolls_windows
            return scrolls_windows.scrolls(programs, ask.rounds, room, out)
        if ask.holds:
            for it in programs:
                print(f"\n== {it.name}")
                fills(it, "warm-2000")
                holds(it, "warm-2000")
            return
        for kind in kinds:
            for it in programs:
                if kind == "warm-2000": fills(it, kind)
                # The first of all is for what the system itself keeps.
                it.measures(kind if kind != "cold" else "cold-0", kind != "cold", out / f"{kind}-{it.name}.png")
        rows = turns(programs, kinds, ask.rounds)
        if ask.proof:
            table(rows, names)
            same = slower(rows, kinds)
            tenth = {kind: middle(it["frame"] for it in rows[kind, "before"]) / 10 for kind in kinds}
            print(f"\nthe same again, held back by a tenth: {({kind: round(ms) for kind, ms in tenth.items()})} ms", flush=True)
            held = slower(turns(programs, kinds, ask.rounds, tenth), kinds)
            wrong = [f"{it}, and it is the same program" for it in same] + [f"{kind}: a tenth slower and not seen" for kind in kinds if not any(it.startswith(f"{kind}:") for it in held)]
            print("red when held back:", "; ".join(held))
            # And when the first picture comes as soon as ever, but what it lacks a tenth later.
            late = {key: [{**it, "true": it["true"] * 1.1} for it in them] if key[1] == "this" else them for key, them in rows.items()}
            wrong += [f"{kind}: a true picture a tenth later and not seen" for kind in kinds if not any(it.startswith(f"{kind}:") for it in slower(late, kinds))]
            # And when something is missing in one more of the first pictures than may be.
            few = int(ask.rounds * (1 - WHOLE) + 1.001)
            lacks = {key: [{**it, "whole": float(n >= few)} for n, it in enumerate(them)] if key[1] == "this" else them for key, them in rows.items()}
            if "warm-2000" in kinds and not any("lacked" in it for it in slower(lacks, kinds)): wrong.append("words that are missing at first and not seen")
            if wrong: raise SystemExit("THE BUDGET DOES NOT SEE IT: " + "; ".join(wrong))
            print("THE BUDGET SEES IT")
            return
        for turn in range(2 if SCREEN else 0):
            for it in programs if turn else programs[::-1]:
                got = it.types("types")
                have = rows.setdefault(("types", it.name), {"in": [], "out": []})
                for side in got: have[side] += got[side]
                print(f"keys {it.name}", {side: [round(n, 1) for n in them] for side, them in got.items()}, flush=True)
        table(rows, names)
        (out / "rows.json").write_text(json.dumps([[*key, them] for key, them in rows.items()]))
        bad = slower(rows, kinds) if len(programs) > 1 else []
        if len(programs) > 1: same_picture(out, kinds)
        if ask.why:
            why(programs[0], ask.exes[0].resolve(), "warm")
        if ask.budget and bad: raise SystemExit("TOO SLOW: " + "; ".join(bad))
    finally:
        ends(room)
        shutil.rmtree(room, ignore_errors=True)


if __name__ == "__main__":
    code = 0
    try: main()
    except SystemExit as why_: code = why_.code; print(code) if isinstance(code, str) else None
    except BaseException: traceback.print_exc(file=sys.stdout); code = 1
    sys.stdout.flush(); os._exit(1 if code else 0)
