"""The real window on a Mac where nobody sees it (`unseen.m`): start it, press in it, and take a picture of it."""
import atexit, contextlib, json, os, pathlib, re, shutil, signal, socket, subprocess, sys, tempfile, threading, time

HERE = pathlib.Path(__file__).resolve().parent
WORK = pathlib.Path(tempfile.mkdtemp(prefix="nova-unseen-"))


def until(so, most=10.0):
    end = time.time() + most
    while time.time() < end:
        if got := so(): return got
        time.sleep(0.03)
    return so()


def helper():
    made = WORK / "unseen.dylib"
    if not made.exists():
        subprocess.run(["clang", "-dynamiclib", "-fobjc-arc", "-framework", "Cocoa", "-framework", "QuartzCore", "-framework", "Carbon", "-framework", "Metal",
                        "-F/System/Library/PrivateFrameworks", "-framework", "SkyLight", HERE / "unseen.m", "-o", made], check=True)
    return made


def locked():
    said = subprocess.run(["ioreg", "-n", "Root", "-d1"], capture_output=True, text=True).stdout
    if "IOConsoleUsers" not in said: raise SystemExit("the system does not say whether the screen is locked")
    return '"CGSSessionScreenIsLocked"=Yes' in said


def awake():
    """Behind a locked screen no window is drawn. Nobody unlocks it for a walk."""
    if locked(): print("NOT RUN: the screen is locked"); raise SystemExit(3)


# Whether the screen was locked when a walk that measures began. None: this one does not measure.
screen = None


# It was locked or unlocked meanwhile, also when it is again as it was.
turned = False


def watches():
    global turned
    while not turned:
        time.sleep(2)
        try: turned = locked() != screen
        except SystemExit: turned = True


def measures():
    """For a walk that measures and takes no picture of the screen: it goes on behind a locked one, and there the window is told to
    draw by itself. It is in sight for the system in both, for one that is hidden draws nothing and looks cheap."""
    global awake, screen
    awake, screen = lambda: None, locked()
    # Not tried yet behind a screen that is really locked. One that draws nothing there ends in NOT MEASURED.
    if screen: os.environ.setdefault("NOVA_UNSEEN_LOCKED", "seen")
    threading.Thread(target=watches, daemon=True).start()
    print("measured", "behind a locked screen" if screen else "on an open screen", os.environ.get("NOVA_UNSEEN_LOCKED", ""), file=sys.stderr)


# An installed Nova is told so by its description, or by the Nova that starts it (`nova_first::lean`).
INSTALLED = {"MallocSpaceEfficient": "1"}


# Every program with which Nova starts an agent, and `gh`, which has the person's account.
AGENTS = "claude codex omp agy grok devin opencode copilot gemini gh".split()


def stand_ins(at):
    """With `--pretend` Nova looks for no agent of the person. Should it ever, it takes the first program of a name: one that
    only writes down, in `asked`, that it was called."""
    at.mkdir()
    for name in AGENTS:
        (at / name).write_text(f'#!/bin/sh\necho "{name} $*" >> "{at / "asked"}"\nexit 1\n')
        (at / name).chmod(0o755)
    return at


UNITS = {"B": 1e-6, "KB": 1 / 1024, "MB": 1, "GB": 1024}


def kinds(pid):
    """What counts against a program, by kind, in MB, and all that `footprint` said of it."""
    said = subprocess.run(["footprint", str(pid)], capture_output=True, text=True).stdout
    line = r"^\s*([\d.]+) (B|KB|MB|GB)\s+[\d.]+ (?:B|KB|MB|GB)\s+[\d.]+ (?:B|KB|MB|GB)\s+\d+\s+(.+?)\s*$"
    found = {kind: float(n) * UNITS[unit] for n, unit, kind in re.findall(line, said, re.M)}
    # Nothing is no number: it would count as 0 MB.
    if not found: raise SystemExit(f"NOT MEASURED: the system does not say what {pid} holds")
    return found, said


def ends(at):
    """Whatever still has this folder of a walk in its line, by its number. The folder is new each time, so it is ours alone."""
    said = subprocess.run(["ps", "-axww", "-o", "pid=,command="], capture_output=True, text=True, errors="replace").stdout
    for number, line in (it.split(None, 1) for it in said.splitlines() if len(it.split(None, 1)) == 2):
        if re.search(re.escape(str(at)) + r"(?![\w.-])", line) and int(number) != os.getpid():
            try: os.kill(int(number), signal.SIGKILL)
            except OSError: pass


tooks = []


@atexit.register
def verdict():
    """The first thing that is registered is the last that runs, so whatever the walk tidies up is done."""
    if not tooks: return
    # Nobody may read any more what it says. It is red all the same.
    try: sys.stdout.flush(); sys.stderr.flush()
    finally: os._exit(1)


class Nova:
    def __init__(self, exe, size=(1280, 800), data=None, drives=True, **more):
        awake()
        self.at = WORK / f"n{len(list(WORK.iterdir()))}"
        self.at.mkdir()
        self.data = pathlib.Path(data or self.at / "data")
        pipe = self.at / "pipe"
        os.mkfifo(pipe)
        free = socket.socket(); free.bind(("127.0.0.1", 0)); port = free.getsockname()[1]; free.close()
        # A walk may bring a library of its own, and never in place of this one: without it the window stood on the person's screen.
        with_ = ":".join(filter(None, [str(helper()), more.pop("DYLD_INSERT_LIBRARIES", "")]))
        env = {**os.environ, "NOVA_UNSEEN_PIPE": str(pipe), **more, "DYLD_INSERT_LIBRARIES": with_}
        env["PATH"] = f"{stand_ins(self.at / 'agents')}:{env['PATH']}"
        # With NOVA_UNSEEN_CHILDREN a Nova that this one starts writes there, too. Without, nothing is known of that one.
        env["NOVA_UNSEEN_LOG"] = str(self.at / "log")
        words = [str(exe), *(["--control", str(port)] if drives else []), "--data", str(self.data), "--pretend"]
        self.run = subprocess.Popen(words, stdout=open(self.at / "log", "ab"), stderr=subprocess.STDOUT, env=env)
        self.pipe = open(pipe, "r+b", buffering=0)
        self.line = None
        if not drives:
            if not until(lambda: "WINDOW" in self.log(), 60): raise SystemExit("Nova did not start:\n" + self.log())
            return
        self.line = until(lambda: self.dial(port), 60)
        if not self.line: raise SystemExit("Nova did not start:\n" + self.log())
        self.does(f"resize {size[0]} {size[1]}")
        if not until(lambda: self.has("#new-tab")) or self.has("#nothing-of-the-kind"): raise SystemExit("it does not see what is there")

    def dial(self, port):
        try: return socket.create_connection(("127.0.0.1", port), 30).makefile("rwb")
        except OSError: return None

    def log(self): return (self.at / "log").read_text(errors="replace")

    def does(self, line):
        self.line.write((line + "\n").encode()); self.line.flush()
        said = self.line.readline()
        if not said: raise SystemExit(f"{line}: Nova is gone, code {until(self.run.poll, 3)}:\n{self.log()[-9000:]}")
        return json.loads(said)

    def do(self, *lines, rest=0.3):
        for line in lines:
            said = self.does(line)
            if not said.get("ok"): raise SystemExit(f"{line}: {said}")
        time.sleep(rest)

    @contextlib.contextmanager
    def draws(self, what, least=5):
        """What is done within has to give `least` pictures a second. Else what was measured is worth nothing."""
        look = lambda: (self.does("stats")["frames"], time.time())
        many, at = look()
        yield
        now, then = look()
        if now - many < least * (then - at): raise SystemExit(f"NOT MEASURED: {now - many} pictures in {then - at:.0f} s ({what})")
        print(f"  drew {(now - many) / (then - at):.0f} pictures a second: {what}", file=sys.stderr, flush=True)

    def all(self, what): return self.does(f"tree {what}").get("nodes") or []
    def has(self, what): return any(it["rect"][2] > 0 for it in self.all(what))
    def text(self, what): return str(self.all(what))
    def box(self, what): return self.all(what)[0]["rect"]

    def page(self, *words):
        """Something for the web page itself, as the system would hand it over."""
        self.pipe.write((" ".join(map(str, words)) + "\n").encode())
        time.sleep(0.3)

    def steps(self, *words):
        """One step for each refresh of the screen, until the last: `fingers x y by times` or `hand x y by times`."""
        before = self.log().count("DONE")
        self.pipe.write((" ".join(map(str, words)) + "\n").encode())
        if not until(lambda: self.log().count("DONE") > before, 20): raise SystemExit(f"{words}: no end")

    def shot(self, to, high=None):
        """`high`: only so many points from above, when below stands what is the person's own."""
        number = re.findall(r"WINDOW (\d+)", self.log())[-1]
        subprocess.run(["screencapture", "-x", "-o", "-l", number, str(to)], check=True)
        if high: subprocess.run(["sips", "-c", str(high * 2), "2560", "--cropOffset", "1", "0", str(to)], check=True, stdout=subprocess.DEVNULL)
        return to

    def end(self):
        try: self.does("quit") if self.line else self.run.terminate()
        # It may be gone already, which is what some walks want.
        except (OSError, ValueError, SystemExit): pass
        try: self.run.wait(8)
        except subprocess.TimeoutExpired: self.run.kill()
        # Its engine outlives a window. This one is ours alone.
        ends(self.data)
        self.took()
        shutil.rmtree(self.at, ignore_errors=True)

    def took(self):
        """Once it has ended: whether whoever sits at this Mac wrote into a window that they do not see. However the walk ends
        after that, it is red."""
        if (self.at / "log").exists() and (all_ := re.findall(r"^TOOK THE KEYBOARD (\d+)", self.log(), re.M)):
            tooks.append(self)
            print(f"NOT WELL: it took the keyboard of the person at this Mac: {', '.join(all_)}", flush=True)

    def __enter__(self): return self
    def __exit__(self, kind, *_):
        self.end()
        if turned and not kind: raise SystemExit("NOT MEASURED: the screen was locked or unlocked on the way")
