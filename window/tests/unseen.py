"""The real window on a Mac where nobody sees it (`unseen.m`): start it, press in it, and take a picture of it."""
import json, os, pathlib, re, shutil, signal, socket, subprocess, tempfile, time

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
        subprocess.run(["clang", "-dynamiclib", "-fobjc-arc", "-framework", "Cocoa", "-framework", "QuartzCore", "-framework", "Carbon", "-framework", "Metal", HERE / "unseen.m", "-o", made], check=True)
    return made


def awake():
    """Behind a locked screen no window is drawn. Nobody unlocks it for a walk."""
    said = subprocess.run(["ioreg", "-n", "Root", "-d1"], capture_output=True, text=True).stdout
    if '"CGSSessionScreenIsLocked"=Yes' in said:
        print("NOT RUN: the screen is locked"); raise SystemExit(3)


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
    return {kind: float(n) * UNITS[unit] for n, unit, kind in re.findall(line, said, re.M)}, said


def ends(at):
    """Whatever still has this folder of a walk in its line, by its number. The folder is new each time, so it is ours alone."""
    said = subprocess.run(["ps", "-axww", "-o", "pid=,command="], capture_output=True, text=True, errors="replace").stdout
    for number, line in (it.split(None, 1) for it in said.splitlines() if len(it.split(None, 1)) == 2):
        if re.search(re.escape(str(at)) + r"(?![\w.-])", line) and int(number) != os.getpid():
            try: os.kill(int(number), signal.SIGKILL)
            except OSError: pass


class Nova:
    def __init__(self, exe, size=(1280, 800), data=None, drives=True, **more):
        awake()
        self.at = WORK / f"n{len(list(WORK.iterdir()))}"
        self.at.mkdir()
        self.data = pathlib.Path(data or self.at / "data")
        pipe = self.at / "pipe"
        os.mkfifo(pipe)
        free = socket.socket(); free.bind(("127.0.0.1", 0)); port = free.getsockname()[1]; free.close()
        env = {**os.environ, "DYLD_INSERT_LIBRARIES": str(helper()), "NOVA_UNSEEN_PIPE": str(pipe), **more}
        env["PATH"] = f"{stand_ins(self.at / 'agents')}:{env['PATH']}"
        words = [str(exe), *(["--control", str(port)] if drives else []), "--data", str(self.data), "--pretend"]
        self.run = subprocess.Popen(words, stdout=open(self.at / "log", "wb"), stderr=subprocess.STDOUT, env=env)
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
        shutil.rmtree(self.at, ignore_errors=True)

    def __enter__(self): return self
    def __exit__(self, *_): self.end()
