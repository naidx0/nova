"""How a long page scrolls in Nova and in a plain window of the same engine, on Windows, on a desktop that nobody sees.

    python window/tests/starts.py <nova-window.exe with --features measure> [the one before it] --scrolls [--rounds 3] [--at-work]

The page is `chat.html`: a talk that keeps only what is near, guesses heights and grows at its end. One scrolls up through it with
a wheel, fast with a wheel, with a touchpad, which are many small turns, and with the bar. The same messages go to each window. For each:

    wheel     how many turns reached the page of those that were sent, and between two of them: middle, 19 of 20, worst
    pictures  between two pictures of the page: middle, 19 of 20, worst, and how many came later than after 25 ms
    step      how far a line that one looks at goes from picture to picture, and `uneven` how much one step differs from the next
    back      how often it went against the hand, and `behind`: least and most that it was behind what the hand asked, and at the end
    drawn     pictures of Nova's own window in that time

Under that, for Nova: how often its window looked what there is to do, and how many pictures it showed for that, how long it took until all
was placed and how long to paint it, what each of its programs took of all processors, and how many of the late pictures of the page
had one of Nova's own in them. By chance it would be as many as stand behind that, so what is far more is ours.

What is worse in Nova than in Edge is ours. The rest belongs to the page or to the engine. `--at-work`: only the pages with four agents
at work beside them, so that there are more rounds in the same time.
"""
import collections, ctypes, http.server, json, math, os, pathlib, queue, shutil, statistics, sys, tempfile, threading, time

HERE = pathlib.Path(__file__).resolve().parent
PIC = b'<svg xmlns="http://www.w3.org/2000/svg" width="640" height="%d"><rect width="640" height="900" fill="#8ab"/><circle cx="320" cy="150" r="90" fill="#fff"/></svg>'
EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
# What is sent, up through the talk: how much each time, how long to the next one, and how often.
HANDS = {"wheel": (120, 0.100, 50), "wheel fast": (240, 0.033, 120), "touchpad": (14, 0.008, 500), "bar": (0, 0.008, 500)}


class Site(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    wants, said = queue.Queue(), queue.Queue()
    # Which page is meant: a tab of the start before comes back out of sight, and is asked nothing.
    run = 0

    def answer(self, body, kind):
        self.send_response(200)
        for name, value in (("Content-Type", kind), ("Content-Length", len(body)), ("Cache-Control", "no-store")): self.send_header(name, str(value))
        self.end_headers(); self.wfile.write(body)

    def do_GET(self):
        path = self.path.split("?")[0]
        if path == "/next":
            if not self.path.endswith(f"&run={Site.run}"): time.sleep(5); return self.answer(b"", "text/plain")
            try: return self.answer(Site.wants.get(timeout=5).encode(), "text/plain")
            except queue.Empty: return self.answer(b"", "text/plain")
        if path == "/pic.svg":
            n = int(self.path.rsplit("&", 1)[-1].rsplit("?", 1)[-1] or 0)
            if "late" in self.path: time.sleep(0.12 + n % 7 * 0.04)
            return self.answer(PIC % (220 + n % 9 * 30), "image/svg+xml")
        self.answer((HERE / "chat.html").read_bytes(), "text/html")

    def do_POST(self):
        Site.said.put(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
        self.answer(b"", "text/plain")

    def log_message(self, *_): pass


class Serves(http.server.ThreadingHTTPServer):
    def handle_error(self, *_): pass


def of(them):
    """Middle, 19 of 20, worst."""
    them = sorted(them)
    return (them[len(them) // 2], them[len(them) * 19 // 20], them[-1]) if them else (0, 0, 0)


def row(name, it):
    f = lambda three: "/".join(f"{x:.0f}" for x in three)
    return (f"{name:32} wheel {it['came']:>3.0f} of {it['sent']:<3.0f} every {f(it['between']):>10} ms, waited {f(it['waited']):>8}, asked {it['asked']:6.0f} went {it['went']:6.0f} | "
            f"pictures {it['pictures']:>3.0f} every {f(it['gaps']):>10} ms, late {it['late']:>2.0f} | step {f(it['step']):>10}, uneven {f(it['uneven']):>9}, "
            f"back {it['back']:>2.0f}, lost {it['lost']:.0f}, behind {f(it['behind']):>12} | script {it['script']:3.0f} ms"
            + (f" | Nova drew {it['drawn']:.0f}, {f(it['cost'])} ms" if "drawn" in it else ""))


def beside(rounds, shown, lates, begins, ends):
    """Of the late pictures of the page, in how many Nova showed one of its own, and in how many it would be by chance."""
    # Two clocks wrote that, and they are not the same to the millisecond.
    drew = [(b, e) for b, e in rounds if any(b - 0.003 <= at <= e + 0.003 for at in shown)]
    hit = [[(e - b) * 1000 for b, e in drew if b < to and e > from_] for from_, to in lates]
    chance = 0
    for from_, to in lates:
        # Where a gap as long as this one could begin and have one of them in it.
        long, free, last = to - from_, 0, begins
        for b, e in sorted(drew):
            b = max(b - long, last); free += max(0, b - last); last = max(last, min(e, ends - long))
        chance += 1 - (free + max(0, ends - long - last)) / max(ends - begins - long, 1e-9)
    return sum(map(bool, hit)), chance, [max(it) for it in hit if it]


def sums(all_):
    """Late pictures are few, and of one way to scroll there is none in most rounds. So at the end those of all ways are one number."""
    of_ = collections.defaultdict(lambda: [0, 0, 0, 0.0])
    for (hand, name), them in all_.items():
        for it in them:
            for n, key in enumerate(("late", "pictures", "with_ours", "by_chance")): of_[name][n] += it.get(key, 0)
    print("\nLate pictures of the page, all ways to scroll it in all rounds")
    for name, (late, all_of, ours, chance) in of_.items():
        print(f"{name:28} {late:>4} of {all_of}" + (f", {ours} of them with one of Nova's own, by chance {chance:.1f}" if ours or chance else ""))
        before = of_.get("before" + name[4:]) if name.startswith("this") else None
        if before and late + before[0]:
            part = (late + before[0]) / (all_of + before[1])
            apart = abs(late / all_of - before[0] / before[1]) / math.sqrt(part * (1 - part) * (1 / all_of + 1 / before[1]))
            print(f"{'':28} so far from the one before by chance alone: {math.erfc(apart / math.sqrt(2)) * 100:.0f} times of 100")


def spent(at, window):
    """What the programs of this start took of all processors until now: the window, the engine behind it, and those of the page."""
    import psutil
    took = collections.Counter()
    for it in psutil.process_iter(["pid", "name", "cmdline"]):
        line, name = it.info["cmdline"] or [], (it.info["name"] or "").lower()
        if name == "dwm.exe": kind = "the screen"
        elif not any(str(at) in word for word in line): continue
        elif it.info["pid"] == window: kind = "window"
        elif "webview" in name: kind = next((word[7:] for word in line if word.startswith("--type=")), "browser")
        else: kind = "engine"
        try: took[kind] += sum(it.cpu_times()[:2])
        except psutil.Error: pass
    return took


def own(it):
    f = lambda three: "/".join(f"{x:.1f}" for x in three)
    return (f"    Nova looked {it['looked']:.0f} times and showed {it['showed']:.0f}, placed {f(it['placed'])} ms, painted {f(it['painted'])} ms | took, ms of a second: "
            + ", ".join(f"{kind} {ms:.0f}" for kind, ms in sorted(it["took"].items(), key=lambda it: -it[1]) if ms >= 0.5)
            + f" | of {it['late']:.0f} late ones {it['with_ours']:.0f} with one of Nova's, by chance {it['by_chance']:.1f}" + (f", those took {f(of(it['theirs']))} ms" if it["theirs"] else ""))


def says(what=None, most=20):
    """What the page wrote down."""
    if what:
        while not Site.said.empty(): Site.said.get()
        Site.wants.put(what)
    if what in (None, "ends"): return Site.said.get(timeout=most)


def scrolls(programs, rounds, room, out, at_work=False):
    from ctypes import wintypes as w
    from hidden import Control, Window, user
    from starts import ends, free
    site = Serves(("127.0.0.1", 0), Site); threading.Thread(target=site.serve_forever, daemon=True).start()
    at = f"http://127.0.0.1:{site.server_port}"
    all_ = {}
    # A server has all movement switched off, and then no window glides. That is changed on a machine of GitHub's alone.
    if os.environ.get("GITHUB_ACTIONS"): user.SystemParametersInfoW(0x1043, 0, ctypes.c_void_p(1), 0)
    moves = ctypes.c_int(); user.SystemParametersInfoW(0x1042, 0, ctypes.byref(moves), 0)
    print(f"things move: {bool(moves.value)}", flush=True)

    def hands(win, name, room_, frames=None, at=None):
        x, y = int(room_[0] + room_[2] / 2), int(room_[1] + room_[3] / 2)
        for hand, (by, every, many) in HANDS.items():
            says("end"); time.sleep(1.5)
            # The thumb of the bar at its side, from its end to near its beginning.
            left, top, wide, high = room_
            thumb = lambda n: (int(left + wide - 7), int(top + high - 20 - (high - 150) * n / many))
            win.post(0x200, 0, x, y); time.sleep(0.3)
            place = w.POINT(x, y); user.ClientToScreen(win.hwnd, ctypes.byref(place))
            # No hand presses where it did not go to before.
            if not by: win.post(0x200, 0, *thumb(0))
            # Before the page writes: to look through all programs takes the processor, too.
            took, since = spent(at, win.pid) if at else {}, time.time()
            says("begins"); day = time.time(); time.sleep(0.3)
            drawn = lambda: [it.split() for it in frames.read_text().splitlines() if it.startswith("frame ")] if frames else []
            before = len(drawn())
            begins = time.perf_counter()
            for n in range(many):
                # By the clock, or each wait would add its own lateness.
                while (left := begins + n * every - time.perf_counter()) > 0: time.sleep(left if left > 0.002 else 0)
                if not by:
                    # The pointer of the system lies elsewhere, and so the window heard by now that it is gone.
                    if n == 0: win.post(0x200, 0, *thumb(0)); win.post(0x201, 1, *thumb(0))
                    win.post(0x200, 1, *thumb(n)); continue
                user.PostMessageW(win.hwnd, 0x20A, (by & 0xFFFF) << 16, (place.y << 16) | (place.x & 0xFFFF))
            if not by: win.post(0x202, 0, *thumb(many))
            time.sleep(0.4)
            got = {**says("ends"), "sent": many}
            if frames: its = drawn()[before:]; got |= {"drawn": len(its), "cost": of([(float(it[4]) - float(it[3])) * 1000 for it in its])}
            if at:
                now = time.time()
                shown = [float(it) for it in frames.with_suffix(".shown").read_text().split() if day <= float(it) <= now]
                all_rounds = [(float(it[3]), float(it[4])) for it in drawn() if float(it[4]) >= day]
                with_ours, by_chance, theirs = beside(all_rounds, shown, [[it / 1000 for it in both] for both in got["late_at"]], day, now)
                got |= {"looked": len(its), "showed": len(shown), "placed": of([float(it[6]) for it in its]), "painted": of([float(it[7]) for it in its if float(it[7]) > 0]),
                        "took": {kind: (s - took[kind]) * 1000 / (now - since) for kind, s in spent(at, win.pid).items()}, "with_ours": with_ours, "by_chance": by_chance, "theirs": theirs}
            all_.setdefault((hand, name), []).append(got)
            print(row(f"{hand}, {name}", got), *[own(got)] * bool(at), sep="\n", flush=True)
            if not by: print(f"    it lies at {[round(it) for it in room_]}, and it says that it is {got['size']}", flush=True)
            if got["seen"] != "visible": raise SystemExit("it was a page that nobody sees")

    def nova(program, kind, works):
        # A folder of its own each time: a tab that was a page last makes the next one a page as well, and no agent hears the words.
        win = program.start(f"scrolls-{Site.run}")
        try:
            user.SetWindowPos(win.hwnd, None, 0, 0, 1440, 900, 0x14)
            time.sleep(3)
            line = Control(win.port)
            def does(*lines):
                for it in lines:
                    if not (said := line(it)).get("ok"): raise SystemExit(f"{it}: {said}")
                    time.sleep(0.6)
            # One line alone would be looked for in the web.
            for n in range(works): does('click "#new-tab"', 'click ".pane.on .talk .field"', 'commit "say Begun.\\nstream 120"', "key Enter")
            if (busy := len(line("tree .session.busy").get("nodes") or [])) < works: raise SystemExit(f"{busy} of {works} at work")
            does('click "#new-tab"', 'click "#new-page"', f'type "{at}/?{kind}&run={Site.run}"', "key Enter")
            time.sleep(4)
            r = next((it["rect"] for it in line("tree .page-lies").get("nodes") or [] if it["rect"][2] > 100), None)
            if not r: raise SystemExit(f"no page: {str(line('tree .page-lies'))[:500]}")
            try: win.shot(out / f"page-{program.name}-{kind}-{works}.png")
            except AssertionError: pass
            hands(win, f"{program.name} {kind}" + (f", {works} at work" if works else ""), r, program.frames, win.at)
        finally: ends(win.at)

    def edge(kind):
        folder = pathlib.Path(tempfile.mkdtemp(dir=room))
        win = Window([EDGE, f"--user-data-dir={folder}", "--no-first-run", "--no-default-browser-check", "--password-store=basic", "--use-mock-keychain",
                      "--disable-features=CalculateNativeWinOcclusion", f"--app={at}/?{kind}&run={Site.run}"], folder / "log.txt").find()
        try:
            user.SetWindowPos(win.hwnd, None, 0, 0, 1440, 900, 0x14)
            time.sleep(5)
            r = w.RECT(); user.GetClientRect(win.hwnd, ctypes.byref(r))
            hands(win, f"Edge {kind}", (0, 40, r.right, r.bottom - 40))
        finally: ends(folder)

    def each(it):
        Site.run += 1
        it()

    for turn in range(rounds):
        todo = [lambda kind=kind: edge(kind) for kind in ("chat",) if not at_work]
        todo += [lambda p=p, kind=kind, works=works: nova(p, kind, works) for p in programs for kind, works in (("chat", 0), ("chat", 4)) if works or not at_work]
        for it in (todo if turn % 2 == 0 else todo[::-1]):
            try: each(it)
            except queue.Empty: print("the page said nothing", flush=True)
    print("\nThe middle one of all rounds")
    for (hand, name), them in sorted(all_.items()):
        mid = lambda key: tuple(statistics.median(it[key][n] for it in them) for n in range(3)) if isinstance(them[0][key], (list, tuple)) else statistics.median(it[key] for it in them)
        print(row(f"{hand}, {name}", {key: mid(key) for key in them[0] if key not in ('agent', 'seen', 'came_by', 'late_at', 'took', 'theirs')}))
        if "took" in them[0]:
            # How many came late is counted over all rounds: in most of them it is none.
            print(own({**{key: mid(key) for key in ("looked", "showed", "placed", "painted")}, **{key: sum(it[key] for it in them) for key in ("late", "with_ours", "by_chance")},
                       "theirs": [ms for it in them for ms in it["theirs"]], "took": {kind: statistics.median(it["took"].get(kind, 0) for it in them) for kind in them[0]["took"]}}))
    sums(all_)
