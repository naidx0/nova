#!/usr/bin/env python3
"""What Nova's engine does while nobody does anything, counted. Linux.

    tools/rest.py [nova-host built with --features nova-host/pretend] [another one] [--minutes 5] [--cases alone,window,...] [--sessions 200]

Each case is two engines in folders of their own, all of them at once and by themselves. The second of the two is watched with `strace`,
which says how often it waited for the disk and which programs it started, and makes everything else ten times as much. Everything is made up: the pretended
agent and a pretended GitHub. Its clocks are those that people have (the file `at-rest`), so what is counted in some minutes is what an
hour has, and that is what the table says.

    alone       the engine, and no window
    window      one window of the owner on this computer
    terminal    and a terminal of the person that waits for a command
    beside      and a terminal beside a session, that waits as well
    server      and a server that an agent left running, as with `npm run dev`

    processor   milliseconds of one processor, of the engine alone
    woken       how often one of its threads slept and was woken
    gh          how often the program of GitHub would have been started, and `programs` every other one
    written     KB that it handed to the system, and `synced` how often it waited for the disk

`--works 40`: instead, an agent works for so many turns, each of ten changes to files of 20 KB in a project of 200 files, and some words. It
says what that writes, and how much of it lies in Nova's folder afterwards.
"""
import argparse, collections, json, os, pathlib, re, shutil, signal, socket, subprocess, sys, tempfile, threading, time, uuid

ROOT = pathlib.Path(__file__).resolve().parents[1]
CASES = ["alone", "window", "terminal", "beside", "server"]
SHOWN = ["processor", "woken", "gh", "programs", "written", "synced"]


class Window:
    """The words of a window: four bytes of length, low first, and so much JSON."""
    def __init__(self, folder):
        self.s = socket.socket(socket.AF_UNIX)
        for _ in range(200):
            try: self.s.connect(str(folder / "host.sock")); break
            except OSError: time.sleep(0.05)
        self.heard, self.done = collections.deque(maxlen=4000), {}
        threading.Thread(target=self.hears, daemon=True).start()
        self.up({"hello": {"protocol": 1, "window": "rest"}}); self.up({"watch": {"since": None}})
        # It looks for the agents that are there only when a window asks.
        self.up({"get": {"id": 1, "get": "agents"}})

    def up(self, words):
        words = json.dumps(words).encode(); self.s.sendall(len(words).to_bytes(4, "little") + words)

    def hears(self):
        file = self.s.makefile("rb")
        while head := file.read(4):
            it = json.loads(file.read(int.from_bytes(head, "little")))
            self.heard.append(it)
            if "done" in it: self.done[it["done"]["id"]] = it["done"]["outcome"]

    def does(self, act):
        id_ = str(uuid.uuid4()); self.up({"do": {"id": id_, "act": act}})
        for _ in range(400):
            if id_ in self.done:
                if self.done[id_] == "ok": return
                # It still looks for the agents that are there.
                if "is not on this computer" not in str(self.done[id_]): raise SystemExit(f"{act}: {self.done[id_]}")
                id_ = str(uuid.uuid4()); self.up({"do": {"id": id_, "act": act}})
            time.sleep(0.05)
        raise SystemExit(f"no answer to {act}")


def fills(folder, many):
    """So many old sessions, as copies of one that this Nova made."""
    import sqlite3, random
    if not many: return
    db = sqlite3.connect(folder / "nova.db")
    rev, = db.execute("SELECT rev FROM host").fetchone()
    like = next(it["thing"] for it, in ((json.loads(it),) for it, in db.execute("SELECT json FROM rows")) if it.get("thing", {}).get("name") == "One")
    luck, now = random.Random(7), int(time.time() * 1000)
    for n in range(many):
        rev, at = rev + 1, now - (n + 1) * 600_000
        id_ = uuid.UUID(int=at << 80 | 7 << 76 | luck.getrandbits(12) << 64 | 2 << 62 | luck.getrandbits(62))
        it = {**like, "id": str(id_), "rev": rev, "name": f"Made up {n}", "mark": "seen", "settled": n > 60, "made": at, "touched": at}
        db.execute("INSERT INTO rows (id, rev, json) VALUES (?, ?, ?)", (id_.bytes, rev, json.dumps({"thing": it}, separators=(",", ":"))))
    db.execute("UPDATE host SET rev = ?", (rev,)); db.execute("UPDATE starts SET last = ?", (rev,))
    db.commit(); db.close()


class Engine:
    def __init__(self, program, folder, case, sessions, watched=False):
        self.program, self.folder, self.case, self.space = program, folder, case, str(uuid.uuid4())
        (folder / "shop").mkdir(parents=True, exist_ok=True)
        for name in ("at-rest", "gh.asked"): (folder / name).touch()
        (folder / "gh.json").write_text(json.dumps({"data": {"asked": {"nodes": []}, "mine": {"nodes": []}}, "involves": []}))
        self.run = self.thread = None
        self.watched = watched
        self.sessions = sessions

    def begins(self):
        folder, case, sessions = self.folder, self.case, self.sessions
        self.starts(False)
        window, thing = Window(folder), str(uuid.uuid4())
        window.does({"make_workspace": {"id": self.space, "name": "Shop", "folder": str(folder / "shop")}})
        self.thread = str(uuid.uuid4())
        window.does({"make": {"id": self.thread, "workspace": self.space, "kind": {"thread": {"pick": {"agent": "pretend", "model": None, "effort": None}}}, "name": "One"}})
        self.ends(); fills(folder, sessions); self.starts(self.watched)
        window = Window(folder)
        if case in ("terminal", "beside"):
            made = {"id": thing, "workspace": self.space, "kind": {"terminal": {"shell": "/bin/sh"}}, "name": None}
            window.does({"make": made})
            if case == "beside": window.does({"with": {"id": thing, "to": self.thread}})
            window.up({"terminal": {"thing": thing, "up": {"open": {"size": {"cols": 80, "rows": 24}, "front": True, "pen": None}}}})
        if case == "server":
            text = f"serve {sys.executable} -m http.server 0 --bind 127.0.0.1"
            window.does({"say": {"thing": self.thread, "item": str(uuid.uuid4()), "text": text, "files": [], "pick": None, "how": "next"}})
        self.window = window
        if case == "alone": time.sleep(2); window.s.shutdown(socket.SHUT_RDWR); window.s.close(); self.window = None

    def starts(self, counted):
        words = [str(self.program), str(self.folder), "--pretend"]
        self.trace = self.folder / "trace"
        if counted: words = ["strace", "-f", "--seccomp-bpf", "-qq", "-e", "signal=none", "-e", "trace=fsync,fdatasync,execve", "-o", str(self.trace)] + words
        # A program that was started for a session has its mark, and this one is for none.
        env = {name: it for name, it in os.environ.items() if name != "NOVA_SESSION"}
        self.run = subprocess.Popen(words, stdin=subprocess.DEVNULL, stdout=open(self.folder / "log", "ab"), stderr=subprocess.STDOUT, start_new_session=True, env={**env, "HOME": str(self.folder)})
        self.pid = self.run.pid
        while counted and self.pid == self.run.pid:
            if self.run.poll() is not None: raise SystemExit((self.folder / "log").read_text())
            for it in pathlib.Path(f"/proc/{self.run.pid}/task/{self.run.pid}/children").read_text().split():
                # `strace` tries itself first, with children that are gone at once.
                try: line = pathlib.Path(f"/proc/{it}/cmdline").read_bytes()
                except OSError: continue
                if line.startswith(str(self.program).encode()): self.pid = int(it)

    def ends(self):
        if not self.run or self.run.poll() is not None: return
        os.kill(self.pid, signal.SIGTERM)
        try: self.run.wait(20)
        except subprocess.TimeoutExpired: os.killpg(self.run.pid, signal.SIGKILL); self.run.wait()

    def leaves_nothing(self):
        """What was started for its session goes on without the engine. It is known by the mark that Nova gives it."""
        for at in pathlib.Path("/proc").glob("[0-9]*/environ"):
            try:
                if f"NOVA_SESSION={self.thread}".encode() in at.read_bytes().split(b"\0"): os.kill(int(at.parent.name), signal.SIGKILL)
            except OSError: pass

    def waits(self):
        """Until its session has answered."""
        for _ in range(3000):
            marks = [heard["thing"]["mark"] for told in list(self.window.heard) for heard in told.get("rows", {}).get("rows", []) if heard.get("thing", {}).get("id") == self.thread]
            if marks and marks[-1] in ("fresh", "seen", "stopped", "asks") and len(marks) > 1: return
            time.sleep(0.02)
        raise SystemExit("its turn does not end")

    def slept(self):
        """How often each thread that is there now has slept until now."""
        now = {}
        for task in pathlib.Path(f"/proc/{self.pid}/task").iterdir():
            try: now[task.name] = int(re.search(r"^voluntary_ctxt_switches:\s*(\d+)", (task / "status").read_text(), re.M)[1])
            except (OSError, TypeError): pass
        return now

    def now(self):
        io = dict(it.split(": ") for it in pathlib.Path(f"/proc/{self.pid}/io").read_text().splitlines())
        trace = self.trace.read_text(errors="replace") if self.watched else ""
        return {"processor": time.clock_gettime((~self.pid << 3) | 2) * 1000, "written": int(io["wchar"]) / 1000,
                "gh": (self.folder / "gh.asked").read_text().count("\n"), "programs": len(re.findall(r"execve\(.*= 0", trace)),
                "synced": len(re.findall(r"f(?:data)?sync\(", trace))}


def works(program, room, turns):
    """What one turn writes, and what is left of all of them, by its place in Nova's folder."""
    import random
    it = Engine(program.resolve(), room / f"works-{program.parent.name}", "works", 0, True)
    shop, luck = it.folder / "shop", random.Random(7)
    (shop / "src").mkdir(parents=True)
    # Words as code has them, so that it is packed as well as code is.
    said = re.findall(r"\w+|[^\w\n]+", (ROOT / "crates/nova-host/src/turn.rs").read_text())
    line = lambda: "".join(luck.choice(said) for _ in range(12)).strip()
    for n in range(200): (shop / f"src/{n}.rs").write_text("\n".join(line() for _ in range(450)) + "\n")
    git = lambda *words: subprocess.run(["git", "-C", str(shop), "-c", "user.name=a", "-c", "user.email=a", *words], check=True, stdout=subprocess.DEVNULL)
    git("init", "-q"); git("add", "."); git("commit", "-qm", "first")
    try:
        it.begins(); time.sleep(3)
        was, began = it.now(), time.time()
        for turn in range(turns):
            steps = [f"say {' '.join(line() for _ in range(8))}"]
            for _ in range(10):
                file = shop / f"src/{luck.randrange(200)}.rs"
                lines = file.read_text().split("\n"); lines[luck.randrange(440)] = line(); (it.folder / f"new-{len(steps)}").write_text("\n".join(lines))
                steps += [f"edit src/{file.name} <= {it.folder}/new-{len(steps)}", "sleep 120"]
            it.window.heard.clear()
            it.window.does({"say": {"thing": it.thread, "item": str(uuid.uuid4()), "text": "\n".join(steps), "files": [], "pick": None, "how": "next"}})
            it.waits()
        time.sleep(6)
        now = it.now()
        each = {key: (now[key] - was[key]) / turns for key in ("processor", "written", "synced")}
        print(f"{program.parent.name}/{program.name}: {turns} turns of ten changes in {time.time() - began:.0f} s")
        print("  one turn: " + ", ".join(f"{key} {many:,.1f}" for key, many in each.items()))
        for at in sorted(it.folder.iterdir()):
            if at.name in ("shop", "trace", "log") or at.name.startswith("new-"): continue
            size = sum(max(file.lstat().st_blocks * 512, 0) for file in [at, *at.rglob("*")] if file.is_file())
            if size > 50_000: print(f"  left of it: {at.name:14}{size / 1000:>10,.0f} KB, {size / 1000 / turns:,.0f} KB a turn, {sum(1 for file in at.rglob('*') if file.is_file()):,} files")
    finally:
        it.ends(); it.leaves_nothing()


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("programs", nargs="*", type=pathlib.Path, default=[ROOT / "target/release/nova-host"])
    ask.add_argument("--minutes", type=float, default=5)
    ask.add_argument("--rests", type=float, default=60, help="seconds before it is counted")
    ask.add_argument("--cases", default=",".join(CASES))
    ask.add_argument("--sessions", type=int, default=200)
    ask.add_argument("--others", type=int, default=300, help="so many programs beside it that sleep, as on a computer that somebody uses")
    ask.add_argument("--works", type=int)
    ask = ask.parse_args()
    room = pathlib.Path(tempfile.mkdtemp(prefix="nova-rest-"))
    if ask.works:
        try:
            for it in ask.programs: works(it, room, ask.works)
        finally: shutil.rmtree(room, ignore_errors=True)
        return
    engines, others = [], [subprocess.Popen(["sleep", "infinity"], stdin=subprocess.DEVNULL) for _ in range(ask.others)]
    try:
        for n, program in enumerate(ask.programs):
            for case in ask.cases.split(","):
                for watched in (False, True):
                    engines.append((program, Engine(program.resolve(), room / f"{n}-{case}-{watched}", case, ask.sessions, watched)))
                    engines[-1][1].begins()
        time.sleep(ask.rests)
        began, first = time.time(), [it.now() for _, it in engines]
        last, woken = [it.slept() for _, it in engines], [0] * len(engines)
        while time.time() < began + ask.minutes * 60:
            time.sleep(1)
            for n, (_, it) in enumerate(engines):
                if it.watched: continue
                now = it.slept()
                woken[n] += sum(many - last[n].get(task, 0) for task, many in now.items())
                last[n] = now
        hours = (time.time() - began) / 3600
        programs = len([it for it in os.listdir("/proc") if it.isdigit()])
        print(f"One hour in which nobody does anything, as counted in {hours * 60:.1f} minutes. {ask.sessions} sessions, {programs} programs on this computer.\n")
        print(f"{'':28}" + "".join(f"{it:>11}" for it in SHOWN))
        rows = []
        for (program, it), was, many in zip(engines, first, woken):
            now = it.now()
            rows.append({key: (now[key] - was[key]) / hours for key in now} | {"woken": many / hours})
            if it.watched:
                row = rows[-2] | {key: rows[-1][key] for key in ("programs", "synced")}
                name = it.case + (f" {program.parent.name}/{program.name}"[:18] if len(ask.programs) > 1 else "")
                print(f"{name:28}" + "".join(f"{row[key]:>11,.0f}" for key in SHOWN))
    finally:
        for _, it in engines:
            try: it.ends()
            except OSError: pass
            it.leaves_nothing()
        for it in others: it.kill()
        shutil.rmtree(room, ignore_errors=True)


if __name__ == "__main__": main()
