"""Nova as somebody sees it over Remote Desktop: pictures a second that arrive, bytes a second, and a key to its picture there.

    python window/tests/starts.py --afar <nova-window.exe> [the one before it]

It makes a user of its own on this computer, lets a free client (FreeRDP) sign in as that one from the same computer, and runs itself in
that session, where it starts Nova with the pretend agent and works in it. What arrives is read from the client. It runs only on a
computer of GitHub that is thrown away: it makes a user and opens Remote Desktop, which nobody wants at home.
"""
import bisect, collections, json, os, pathlib, queue, re, secrets, shutil, socket, statistics, subprocess, sys, threading, time

WHO, WIDE, HIGH = "novaafar", 1600, 1000
COUNTS = ["Input Frames/Second", "Output Frames/Second", "Average Encoding Time", "Frames Skipped/Second - Insufficient Network Resources",
    "Frames Skipped/Second - Insufficient Client Resources", "Frames Skipped/Second - Insufficient Server Resources"]
MSYS = pathlib.Path(r"C:\msys64")


def does(*words, may=False, **more):
    it = subprocess.run([str(w) for w in words], capture_output=True, text=True, errors="replace", stdin=subprocess.DEVNULL, **more)
    if it.returncode and not may: raise SystemExit(f"{words[0]}: {it.returncode}\n{it.stdout[-1500:]}\n{it.stderr[-1500:]}")
    return it.stdout + it.stderr


# ---- in the session that is seen from elsewhere

def works(room):
    """Starts each Nova, works in it, and writes down what went on when."""
    os.environ["NOVA_SEEN"] = "1"
    import hidden
    from PIL import ImageGrab
    notes = lambda **it: (room / "told.txt").open("a", encoding="utf-8").write(json.dumps(it) + "\n")
    exes = sorted(room.glob("*/Nova.exe"))
    if not exes:
        notes(film="try", began=time.time())
        it = subprocess.Popen(["conhost", "cmd", "/c", r"dir /s C:\Windows\System32"], creationflags=0x10)
        time.sleep(23)
        notes(film="try", ended=time.time())
        it.kill()
    for n, exe in enumerate(exes):
        name, at = exe.parent.name.split("-", 1)[1], exe.parent
        env = {"NOVA_FRAMES": str(room / "out" / f"frames-{name}.txt"), "LOCALAPPDATA": str(at / "local"), "NOVA_UNSEEN": str(at / "unseen"), "STENCIL_LOG_DIR": str(at / "logs")}
        for it in ("local", "unseen"): (at / it).mkdir()
        win = hidden.Window([str(exe), "--control", str(7411 + n), "--data", str(at / "data"), "--pretend"], at / "log.txt", env).find()
        time.sleep(4)
        hidden.user.SetWindowPos(win.hwnd, None, 0, 0, WIDE, HIGH - 48, 0)
        line = hidden.Control(7411 + n)

        def do(*all_):
            for it in all_:
                if not (said := line(it)).get("ok"): raise SystemExit(f"{it}: {said}")
                time.sleep(0.6)

        # One short line in the box of a new tab would be looked for in the web. This is told to the agent.
        def begins(words):
            do('click "#new-tab"', 'click ".pane.on .talk .field"', "commit " + json.dumps("say I look at it now, and then I tell you what I found.\n" + words + "\n"), 'click ".pane.on .send"')

        def phase(what, long, each=None, every=0.2):
            time.sleep(2)
            began, n = time.time(), 0
            while time.time() < began + long:
                if each: each(n)
                n += 1
                time.sleep(max(0, began + n * every - time.time()))
            notes(who=name, what=what, began=began, ended=time.time())
            ImageGrab.grab().save(room / "out" / f"{name}-{what.replace(' ', '-')}.png")

        def types(what):
            for n in range(40):
                time.sleep(0.31 + n % 7 / 90)
                notes(who=name, what=what, key=time.time())
                hidden.user.PostMessageW(win.hwnd, 0x102, ord("nova "[n % 5]), 1)
            time.sleep(1)

        # A wheel that turns ten times a second, and a touchpad that sends sixty small steps. Both go up for a while and down again.
        def turns(by, many):
            def one(n): win.post(0x20A, ((by if n // many % 2 == 0 else -by) & 0xFFFF) << 16, *middle)
            return one

        at = hidden.w.POINT(WIDE // 2, HIGH // 2)
        hidden.user.ClientToScreen(win.hwnd, hidden.ctypes.byref(at))
        middle = (at.x, at.y)
        wheel, touches = turns(120, 20), turns(12, 90)
        talk = "say " + "\\n\\n".join(f"Part {n} of what was said here, with words enough to fill a line or two of the talk and to be read." for n in range(60))
        goes = lambda how: (room / "line.txt").write_text(how)
        goes("fast")
        begins(talk)
        phase("at rest", 10)
        for how in ("fast", "slow"):
            goes(how)
            win.post(0x200, 0, WIDE // 2, HIGH // 2)
            phase(f"a wheel, {how}", 10, wheel, 0.1)
            phase(f"a touchpad, {how}", 10, touches, 1 / 60)
        for how in ("fast", "slow"):
            goes(how)
            begins("stream 14")
            phase(f"an answer streams, {how}", 10)
            time.sleep(4)
            do('click ".pane.on .talk .field"')
            types(f"a key at rest, {how}")
        goes("fast")
        for _ in range(5): begins("sleep 900000")
        phase("five at work", 10)
        for how in ("fast", "slow"):
            goes(how)
            do('click ".pane.on .talk .field"')
            types(f"a key while five work, {how}")
            begins("stream 14")
            phase(f"five and an answer, {how}", 10)
            time.sleep(4)
        goes("fast")
        # The same seconds of each version for a film: a wheel, then an answer, and five work all the time.
        begins(talk)
        time.sleep(4)
        win.post(0x200, 0, WIDE // 2, HIGH // 2)
        began, n = time.time(), 0
        notes(film=name, began=began)
        while time.time() < began + 7:
            wheel(n)
            n += 1
            time.sleep(max(0, began + n * 0.1 - time.time()))
        begins("stream 12")
        time.sleep(max(0, began + 22 - time.time()))
        notes(film=name, ended=time.time())
        time.sleep(2)
        line = None
        win.end()
        does("taskkill", "/f", "/im", "Nova.exe", may=True)
        time.sleep(2)
    # What the client wrote last stays in its hands until more comes.
    for _ in range(40): does("cmd", "/c", "echo", may=True); ImageGrab.grab()


# ---- on the side that looks

class Line:
    """Between the client and the service. `slow` is 10 Mbit a second and 15 ms each way, `fast` holds nothing back."""
    def __init__(self, room):
        self.says, self.slow = room / "line.txt", False
        self.at = socket.create_server(("127.0.0.1", 0))
        self.port = self.at.getsockname()[1]
        for it in (self.looks, self.takes): threading.Thread(target=it, daemon=True).start()

    def looks(self):
        while True:
            try: self.slow = self.says.read_text() == "slow"
            except OSError: pass
            time.sleep(0.1)

    def takes(self):
        while True:
            one, _ = self.at.accept()
            other = socket.create_connection(("127.0.0.1", 3389))
            for it in (one, other): it.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
            for a, b in ((one, other), (other, one)):
                way = queue.Queue(32)
                threading.Thread(target=self.reads, args=(a, way), daemon=True).start()
                threading.Thread(target=self.gives, args=(b, way), daemon=True).start()

    def reads(self, a, way):
        free = 0.0
        while True:
            try: it = a.recv(8192)
            except OSError: it = b""
            now = time.perf_counter()
            free = max(free, now) + len(it) * 8 / 10e6 if self.slow else now
            way.put((free + 0.015 if self.slow else now, it))
            if not it: return

    def gives(self, b, way):
        while True:
            due, it = way.get()
            if (left := due - time.perf_counter()) > 0: time.sleep(left)
            try:
                if not it: return b.shutdown(socket.SHUT_WR)
                b.sendall(it)
            except OSError: return


def films(told, pid, out):
    """What the window of the client shows, 25 times a second, with the clock of that film in its corner. In a process of its own:
    the one that measures starts may stand on a desktop that nobody sees (`hidden.py`), and the client does not. It reads the
    screen and asks the client for nothing: asked for its picture, the client stood still."""
    from PIL import ImageDraw, ImageGrab
    os.environ["NOVA_SEEN"] = "1"
    import hidden
    while True:
        told_ = [json.loads(it) for it in told.read_text(encoding="utf-8").splitlines() if it.startswith('{"film') and it.endswith("}")] if told.exists() else []
        begun = [it for it in told_ if "began" in it]
        if len(begun) * 2 == len(told_):
            time.sleep(0.2)
            continue
        name, began = begun[-1]["film"], begun[-1]["began"]
        win = hidden.Window.__new__(hidden.Window)
        win.hwnd = next(h for _, h, whose, _ in win.all(True) if whose == pid)
        # In front of all others, and nobody waits for it.
        hidden.user.SetWindowPos(win.hwnd, hidden.w.HWND(-1), 0, 0, 0, 0, 0x0001 | 0x0010 | 0x4000)
        time.sleep(0.2)
        place = hidden.w.RECT()
        hidden.user.GetWindowRect(win.hwnd, hidden.ctypes.byref(place))
        place, ffmpeg = (place.left, place.top, place.right, place.bottom), None
        n = 0
        while (at := time.time() - began) < 22:
            im = ImageGrab.grab(place).convert("RGB")
            im = im.crop((0, 0, im.width // 2 * 2, im.height // 2 * 2))
            ImageDraw.Draw(im).rectangle((im.width - 250, 0, im.width, 26), fill="black")
            ImageDraw.Draw(im).text((im.width - 240, 5), f"{name}  {at:5.2f} s", fill="white", font_size=16)
            if ffmpeg is None:
                ffmpeg = subprocess.Popen([MSYS / "ucrt64/bin/ffmpeg.exe", "-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{im.width}x{im.height}", "-r", "25",
                    "-i", "-", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "20", "-pix_fmt", "yuv420p", str(out / f"film-{name}.mp4")], stdin=subprocess.PIPE)
            # A late one stands for as long as it took, so the clock of the film is that of the wall.
            bits = im.tobytes()
            while n <= at * 25:
                ffmpeg.stdin.write(bits)
                n += 1
            time.sleep(max(0, began + n / 25 - time.time()))
        ffmpeg.stdin.close()
        print("FILM", name, n, "pictures", ffmpeg.wait(), flush=True)
        time.sleep(3)


def seen(log, about):
    """When each picture was whole there, and when how many bytes had come: the client says it of every part. It says no day, so
    `about` is a moment of the trial, which may go over midnight."""
    today, pictures, came, all_ = time.strftime("%Y-%m-%d", time.localtime(about)), [], [(0, 0)], 0
    for line in log.read_text(errors="replace").splitlines():
        m = re.match(r"\[(\d\d:\d\d:\d\d):(\d{3})\].*cmdId: RDPGFX_CMDID_(\w+) .*pduLength: (\d+)", line)
        if not m: continue
        at = time.mktime(time.strptime(f"{today} {m[1]}", "%Y-%m-%d %H:%M:%S")) + int(m[2]) / 1000
        at += round((about - at) / 86400) * 86400
        all_ += int(m[4])
        came.append((at, all_))
        if m[3] == "ENDFRAME": pictures.append(at)
    return pictures, came


def tells(told, log):
    notes = [json.loads(it) for it in told.read_text(encoding="utf-8").splitlines()]
    pictures, came = seen(log, next(it["began"] for it in notes if "began" in it))
    if not pictures: raise SystemExit("no picture came")
    times = [t for t, _ in came]
    at = lambda when: came[bisect.bisect_right(times, when) - 1][1]
    text = log.read_text(errors="replace")
    print(f"{len(pictures)} pictures, {came[-1][1] / 1e6:.1f} MB, packed as", dict(collections.Counter(re.findall(r"Got GFX RDPGFX_CODECID_(\w+)", text))))
    # Nova says which of its pictures has new letters and how many. It arrives with the next one that the client has whole: most
    # letters were seen before and come out of a store there, so the client alone cannot tell.
    added = {}
    for file in told.parent.glob("frames-*.txt"):
        lines = [it.split() for it in file.read_text().splitlines() if it.startswith("frame ")]
        added[file.stem.split("-", 1)[1]] = [(float(it[4]), int(it[-1])) for it in lines if it[-1] != "0"]
    print(f"\n{'':10}{'':32}{'pictures/s':>12}{'KB/s':>10}{'KB each':>10}{'with words':>12}{'letters/s':>11}{'pause: middle':>15}{'19 of 20':>10}{'longest':>9}  ms")
    keys = {}
    for it in notes:
        if "key" in it:
            after = next((t for t in pictures if t >= it["key"]), None)
            if after: keys.setdefault((it["who"], it["what"]), []).append((after - it["key"]) * 1000)
        elif "what" in it:
            long, those = it["ended"] - it["began"], [p for p in pictures if it["began"] <= p < it["ended"]]
            new = [(t, many) for t, many in added.get(it["who"], []) if it["began"] <= t < it["ended"]]
            words = sorted({pictures[n] for t, _ in new if (n := bisect.bisect_left(pictures, t)) < len(pictures)}) or those
            gaps, many = sorted((b - a) * 1000 for a, b in zip(words, words[1:])) or [0], at(it["ended"]) - at(it["began"])
            print(f"{it['who']:10}{it['what']:32}{len(those) / long:12.1f}{many / long / 1000:10.1f}{many / max(len(those), 1) / 1000:10.1f}{len(words) / long:12.1f}{sum(many for _, many in new) / long:11.0f}{statistics.median(gaps):15.0f}{gaps[int(len(gaps) * .95)]:10.0f}{gaps[-1]:9.0f}")
    print()
    for (who, what), them in keys.items():
        them.sort()
        print(f"{who:10}{what:32}middle {statistics.median(them):.0f} ms, 19 of 20 within {them[int(len(them) * .95)]:.0f}, n {len(them)}")


def main(exes):
    if os.environ.get("GITHUB_ACTIONS") != "true": raise SystemExit("only on a computer that is thrown away")
    out = pathlib.Path(os.environ["STARTS_OUT"])
    out.mkdir(exist_ok=True)
    room = pathlib.Path(os.environ["RUNNER_TEMP"]) / "afar"
    (room / "out").mkdir(parents=True)
    # The one before goes first, and then this one.
    for n, (exe, name) in enumerate([]):
        (room / f"{n}-{name}").mkdir()
        shutil.copy(exe, room / f"{n}-{name}" / "Nova.exe")
    does(MSYS / "usr/bin/bash.exe", "-lc", "pacman -Sy --noconfirm --needed mingw-w64-ucrt-x86_64-freerdp mingw-w64-ucrt-x86_64-ffmpeg", timeout=900)
    word = secrets.token_urlsafe(18) + "aA1!"
    print(f"::add-mask::{word}", flush=True)
    does("net", "user", WHO, word, "/add", "/y")
    does("net", "localgroup", "Remote Desktop Users", WHO, "/add")
    does("reg", "add", r"HKLM\SYSTEM\CurrentControlSet\Control\Terminal Server", "/v", "fDenyTSConnections", "/t", "REG_DWORD", "/d", "0", "/f")
    does("net", "start", "TermService", may=True)
    here = pathlib.Path(__file__).resolve()
    does("icacls", room, "/grant", f"{WHO}:(OI)(CI)F", "/T", "/Q")
    does("icacls", here.parents[2], "/grant", f"{WHO}:(OI)(CI)RX", "/T", "/Q", "/C", may=True)
    line = Line(room)
    # The client is to stand on the screen as a whole.
    print(does("powershell", "-NoProfile", "-Command", "Set-DisplayResolution -Width 1920 -Height 1080 -Force; Get-DisplayResolution", may=True)[-200:])
    log, exe = out / "client.txt", MSYS / "ucrt64/bin/wfreerdp.exe"
    env = {**os.environ, "WLOG_LEVEL": "INFO", "WLOG_FILTER": "com.freerdp.channels.rdpgfx.client:TRACE", "PATH": f"{exe.parent};{os.environ['PATH']}"}
    words = [str(exe), f"/v:127.0.0.1:{line.port}", f"/u:{WHO}", f"/p:{word}", f"/size:{WIDE}x{HIGH}", "/cert:ignore", "/gfx", "/network:lan"]
    with open(log, "wb") as to:
        client = subprocess.Popen(words, stdin=subprocess.DEVNULL, stdout=to, stderr=subprocess.STDOUT, env=env)
    for _ in range(60):
        if re.search(rf"{WHO}\s+\d+\s+Active", said := does("query", "session", may=True)): break
        time.sleep(1)
    else: raise SystemExit(f"nobody signed in\n{said}\n{log.read_text(errors='replace')[-2500:]}")
    time.sleep(20)
    print(said, flush=True)
    task = room / "works.cmd"
    task.write_text(f'@echo off\nset STARTS_OUT={room / "out"}\ncd /d "{room}"\n"{sys.executable}" -B "{here}" "{room}" > "{room / "works.txt"}" 2>&1\n')
    asks = (f"$a = New-ScheduledTaskAction -Execute 'cmd.exe' -Argument '/c \"{task}\"'; "
            f"$p = New-ScheduledTaskPrincipal -UserId '{WHO}' -LogonType Interactive; "
            "Register-ScheduledTask -TaskName afar -Action $a -Principal $p | Out-Null; Start-ScheduledTask -TaskName afar")
    does("powershell", "-NoProfile", "-Command", asks)
    # What Windows itself counts, by the same command that a person can give at a real computer.
    counts = subprocess.Popen(["typeperf", *(rf"\RemoteFX Graphics(*)\{it}" for it in COUNTS), "-si", "1", "-f", "CSV", "-o", str(out / "counts.csv"), "-y"],
        stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    told, end = room / "told.txt", time.time() + 1800
    film = subprocess.Popen([sys.executable, "-B", str(here), "--films", str(told), str(client.pid), str(out)], stdin=subprocess.DEVNULL)
    over = lambda: told.exists() and '"over"' in told.read_text(encoding="utf-8")
    while time.time() < end and client.poll() is None and not over(): time.sleep(0.5)
    film.kill()
    counts.kill()
    client.kill()
    client.wait()
    does("net", "user", WHO, "/delete", may=True)
    for it in (room / "out").iterdir(): shutil.copy(it, out)
    said = (room / "works.txt").read_text(errors="replace") if (room / "works.txt").exists() else "it never began"
    print(said[-3000:], flush=True)
    if not told.exists(): raise SystemExit("nothing was told")
    told = pathlib.Path(shutil.copy(told, out))
    if word in log.read_text(errors="replace"): log.unlink(); raise SystemExit("the client writes down the word")
    print("\n" + "\n".join((out / "counts.csv").read_text(errors="replace").splitlines()[:1] + (out / "counts.csv").read_text(errors="replace").splitlines()[60:64]) if (out / "counts.csv").exists() else "Windows counted nothing")
    if said.strip(): raise SystemExit("it did not come to its end")


if __name__ == "__main__":
    if sys.argv[1] == "--films": sys.exit(films(pathlib.Path(sys.argv[2]), int(sys.argv[3]), pathlib.Path(sys.argv[4])))
    room = pathlib.Path(sys.argv[1])
    try: works(room)
    finally: (room / "told.txt").open("a", encoding="utf-8").write('{"over": true}\n')
