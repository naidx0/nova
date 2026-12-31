"""How a long page scrolls in Nova and in a plain window of the same engine, on Windows, on a desktop that nobody sees.

    python window/tests/starts.py <nova-window.exe with --features measure> [the one before it] --scrolls [--rounds 3]

The page is `chat.html`: a talk that keeps only what is near, guesses heights and grows at its end. One scrolls up through it with
a wheel, fast with a wheel, with a touchpad, which are many small turns, and with the bar. The same messages go to each window. For each:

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

    def hands(win, name, room_, frames=None):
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
            says("begins"); time.sleep(0.3)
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
            all_.setdefault((hand, name), []).append(got)
            print(row(f"{hand}, {name}", got), flush=True)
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
            hands(win, f"{program.name} {kind}" + (f", {works} at work" if works else ""), r, program.frames)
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
        todo = [lambda kind=kind: edge(kind) for kind in ("chat",)]
        todo += [lambda p=p, kind=kind, works=works: nova(p, kind, works) for p in programs for kind, works in (("chat", 0), ("chat", 4))]
        for it in (todo if turn % 2 == 0 else todo[::-1]):
            try: each(it)
            except queue.Empty: print("the page said nothing", flush=True)
    print("\nThe middle one of all rounds")
    for (hand, name), them in sorted(all_.items()):
        mid = lambda key: tuple(statistics.median(it[key][n] for it in them) for n in range(3)) if isinstance(them[0][key], (list, tuple)) else statistics.median(it[key] for it in them)
        print(row(f"{hand}, {name}", {key: mid(key) for key in them[0] if key not in ('agent', 'seen', 'came_by')}))
