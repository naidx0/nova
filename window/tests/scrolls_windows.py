"""How a long page scrolls in Nova and in a plain window of the same engine, on Windows, on a desktop that nobody sees.

    python window/tests/starts.py <nova-window.exe with --features measure> [the one before it] --scrolls [--rounds 3]

The page is `chat.html`: a talk that keeps only what is near, guesses heights and grows at its end. One scrolls up through it with
a wheel, fast with a wheel, and with a touchpad, which are many small turns. The same messages go to each window. For each:

    wheel     how many turns reached the page of those that were sent, and between two of them: middle, 19 of 20, worst
    pictures  between two pictures of the page: middle, 19 of 20, worst, and how many came later than after 25 ms
    step      how far a line that one looks at goes from picture to picture, and `uneven` how much one step differs from the next
    back      how often it went against the hand, and `behind`: least and most that it was behind what the hand asked, and at the end
    drawn     pictures of Nova's own window in that time

What is worse in Nova than in Edge is ours. The rest belongs to the page or to the engine.
"""
import ctypes, http.server, json, os, pathlib, queue, shutil, statistics, sys, tempfile, threading, time

HERE = pathlib.Path(__file__).resolve().parent
PIC = b'<svg xmlns="http://www.w3.org/2000/svg" width="640" height="%d"><rect width="640" height="900" fill="#8ab"/><circle cx="320" cy="150" r="90" fill="#fff"/></svg>'
EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
# What is sent, up through the talk: how much each time, how long to the next one, and how often.
HANDS = {"wheel": (120, 0.100, 50), "wheel fast": (240, 0.033, 120), "touchpad": (14, 0.008, 500)}


class Site(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    wants, said = queue.Queue(), queue.Queue()

    def answer(self, body, kind):
        self.send_response(200)
        for name, value in (("Content-Type", kind), ("Content-Length", len(body)), ("Cache-Control", "no-store")): self.send_header(name, str(value))
        self.end_headers(); self.wfile.write(body)

    def do_GET(self):
        path = self.path.split("?")[0]
        if path == "/next":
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


def places(frames, wheels):
    """For each picture: when, how far the line in the middle went since the one before, and how far it is behind the hand by then."""
    out, went, turns, asked = [], 0, iter(wheels), 0
    turn = next(turns, None)
    for (t0, _, old), (t1, _, new) in zip(frames, frames[1:]):
        old, new = dict(map(tuple, old)), dict(map(tuple, new))
        both = sorted(new[i] - old[i] for i in new if i in old)
        while turn and turn[0] <= t1: asked -= turn[2]; turn = next(turns, None)
        # No line of the picture before is in it: it went farther than the page is high.
        way = both[len(both) // 2] if both else None
        went += way or 0
        out.append((t1, way, asked - went))
    return out


def tells(got, sent):
    frames, wheels = got["frames"], got["wheels"]
    gaps = [b[0] - a[0] for a, b in zip(frames, frames[1:])]
    ways = places(frames, wheels)
    steps, behind = [it[1] for it in ways if it[1] is not None], [it[2] for it in ways]
    # From one picture to the next it goes faster and slower: a hand sees that as a jerk. In a hundredth of the middle step.
    moving = [it for it in steps if abs(it) > 0.5]
    uneven = [abs(b - a) for a, b in zip(moving, moving[1:])]
    return {"came": len(wheels), "sent": sent, "between": of([b[0] - a[0] for a, b in zip(wheels, wheels[1:])]),
            "asked": -sum(it[2] for it in wheels), "went": sum(steps), "gaps": of(gaps), "late": sum(it > 25 for it in gaps),
            "pictures": len(gaps), "step": of(steps), "uneven": of(uneven), "back": sum(it < -1 for it in steps),
            "lost": len(ways) - len(steps), "behind": (min(behind, default=0), max(behind, default=0), behind[-1] if behind else 0),
            "tasks": of([it[1] for it in got["tasks"]])[2]}


def row(name, it):
    f = lambda three: "/".join(f"{x:.0f}" for x in three)
    return (f"{name:32} wheel {it['came']:>3.0f} of {it['sent']:<3.0f} every {f(it['between']):>10} ms, asked {it['asked']:6.0f} went {it['went']:6.0f} | "
            f"pictures {it['pictures']:>3.0f} every {f(it['gaps']):>10} ms, late {it['late']:>2.0f} | step {f(it['step']):>10}, uneven {f(it['uneven']):>9}, "
            f"back {it['back']:>2.0f}, lost {it['lost']:.0f}, behind {f(it['behind']):>12} | script {it['tasks']:3.0f} ms"
            + (f" | Nova drew {it['drawn']:.0f}, {f(it['cost'])} ms" if "drawn" in it else ""))


def says(what=None, most=20):
    """What the page wrote down."""
    if what:
        while not Site.said.empty(): Site.said.get()
        Site.wants.put(what)
    if what in (None, "ends"): return Site.said.get(timeout=most)


def scrolls(programs, rounds, room, out):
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

    def hands(win, name, x, y, frames=None):
        for hand, (by, every, many) in HANDS.items():
            says("end"); time.sleep(1.5)
            win.post(0x200, 0, x, y); time.sleep(0.3)
            place = w.POINT(x, y); user.ClientToScreen(win.hwnd, ctypes.byref(place))
            says("begins"); time.sleep(0.3)
            drawn = lambda: [it.split() for it in frames.read_text().splitlines() if it.startswith("frame ")] if frames else []
            before = len(drawn())
            begins = time.perf_counter()
            for n in range(many):
                # By the clock, or each wait would add its own lateness.
                while (left := begins + n * every - time.perf_counter()) > 0: time.sleep(left if left > 0.002 else 0)
                user.PostMessageW(win.hwnd, 0x20A, (by & 0xFFFF) << 16, (place.y << 16) | (place.x & 0xFFFF))
            time.sleep(0.4)
            got = tells(says("ends"), many)
            if frames: its = drawn()[before:]; got |= {"drawn": len(its), "cost": of([(float(it[4]) - float(it[3])) * 1000 for it in its])}
            all_.setdefault((hand, name), []).append(got)
            print(row(f"{hand}, {name}", got), flush=True)

    def nova(program, kind, works):
        win = program.start("scrolls")
        try:
            user.SetWindowPos(win.hwnd, None, 0, 0, 1440, 900, 0x14)
            time.sleep(3)
            line = Control(win.port)
            def does(*lines):
                for it in lines:
                    if not (said := line(it)).get("ok"): raise SystemExit(f"{it}: {said}")
                    time.sleep(0.6)
            for n in range(works): does('click "#new-tab"', 'click ".pane.on .talk .field"', 'commit "stream 120"', "key Enter")
            does('click "#new-tab"', 'click "#new-page"', f'type "{at}/?{kind}"', "key Enter")
            time.sleep(4)
            r = next((it["rect"] for it in line("tree .page-lies").get("nodes") or [] if it["rect"][2] > 100), None)
            if not r: raise SystemExit(f"no page: {str(line('tree .page-lies'))[:500]}")
            try: win.shot(out / f"page-{program.name}-{kind}-{works}.png")
            except AssertionError: pass
            hands(win, f"{program.name} {kind}" + (f", {works} at work" if works else ""), int(r[0] + r[2] / 2), int(r[1] + r[3] / 2), program.frames)
        finally: ends(win.at)

    def edge(kind):
        folder = pathlib.Path(tempfile.mkdtemp(dir=room))
        win = Window([EDGE, f"--user-data-dir={folder}", "--no-first-run", "--no-default-browser-check", "--password-store=basic",
                      "--disable-features=CalculateNativeWinOcclusion", f"--app={at}/?{kind}"], folder / "log.txt").find()
        try:
            user.SetWindowPos(win.hwnd, None, 0, 0, 1440, 900, 0x14)
            time.sleep(5)
            hands(win, f"Edge {kind}", 700, 450)
        finally: ends(folder)

    for turn in range(rounds):
        todo = [lambda kind=kind: edge(kind) for kind in ("still", "chat")]
        todo += [lambda p=p, kind=kind, works=works: nova(p, kind, works) for p in programs for kind, works in (("still", 0), ("chat", 0), ("chat", 4))]
        for it in (todo if turn % 2 == 0 else todo[::-1]):
            try: it()
            except queue.Empty: print("the page said nothing", flush=True)
    print("\nThe middle one of all rounds")
    for (hand, name), them in sorted(all_.items()):
        mid = lambda key: tuple(statistics.median(it[key][n] for it in them) for n in range(3)) if isinstance(them[0][key], tuple) else statistics.median(it[key] for it in them)
        print(row(f"{hand}, {name}", {key: mid(key) for key in them[0]}))
