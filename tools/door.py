"""Another program works with Nova: `python tools/door.py [<program>]`. It ends with 0 when all of it went as it should.

It plays all of `nova ask | new | list | follow | say | cancel | door` against an engine of its own with pretend agents, in
folders that are gone afterwards. `<program>` knows `<folder> --pretend` and those words. Without it `nova-host` is
built here. Nothing of the person is used, and only what was started here is stopped.
"""

import json, os, pathlib, socket, struct, subprocess, sys, tempfile, threading, time, uuid

HERE = pathlib.Path(__file__).resolve().parent.parent
LONG = 60
STOPS = []


def build():
    words = ["cargo", "build", "--locked", "-p", "nova-host", "--features", "pretend", "--message-format=json"]
    out = subprocess.run(words, cwd=HERE, stdout=subprocess.PIPE, text=True, check=True).stdout
    made = [it for it in map(json.loads, out.splitlines()) if it.get("executable") and it["target"]["name"] == "nova-host"]
    return made[-1]["executable"]


def says(words):
    print(f"  {words}", flush=True)


def until(what, ready):
    end = time.monotonic() + LONG
    while time.monotonic() < end:
        got = ready()
        if got:
            return got
        time.sleep(0.05)
    raise AssertionError(f"it never came: {what}")


class Window:
    """What the person does in a window that no command does: a project."""

    def __init__(self, folder):
        if os.name == "nt":
            name = uuid.UUID((folder / "host.door").read_text()).hex
            self.line = open(rf"\\.\pipe\nova-{name}", "r+b", buffering=0)
            self.write, self.read = self.line.write, self.line.read
        else:
            self.line = socket.socket(socket.AF_UNIX)
            self.line.settimeout(LONG)
            self.line.connect(str(folder / "host.sock"))
            self.write, self.read = self.line.sendall, self.line.recv

    def say(self, words):
        words = json.dumps(words).encode()
        self.write(struct.pack("<I", len(words)) + words)

    def part(self, long):
        got = b""
        while len(got) < long:
            more = self.read(long - len(got))
            assert more, "the engine ended the line"
            got += more
        return got

    def hears(self):
        return json.loads(self.part(struct.unpack("<I", self.part(4))[0]))

    def is_at_work(self, session):
        """Whether the person sees it work."""
        self.say({"hello": {"protocol": PROTOCOL, "window": "door.py"}})
        self.say({"watch": {"since": None}})
        while True:
            for row in self.hears().get("rows", {}).get("rows", []):
                if row.get("thing", {}).get("id") == session:
                    self.line.close()
                    mark = row["thing"]["mark"]
                    return mark == "asks" or "working" in mark

    def does(self, act):
        self.say({"hello": {"protocol": PROTOCOL, "window": "door.py"}})
        id = str(uuid.uuid4())
        self.say({"do": {"id": id, "act": act}})
        while True:
            down = self.hears()
            if "done" in down and down["done"]["id"] == id:
                assert down["done"]["outcome"] == "ok", down
                return self.line.close()


def protocol():
    for line in (HERE / "crates/nova-model/src/lib.rs").read_text(encoding="utf-8").splitlines():
        if line.startswith("pub const PROTOCOL"):
            return int(line.split("=")[1].strip(" ;"))
    raise AssertionError("no protocol")


PROTOCOL = protocol()


class Nova:
    def __init__(self, program, home):
        self.program, self.data, self.work, self.key = program, home / "data", home / "work", home / "key"
        self.data.mkdir()
        self.work.mkdir()
        self.engine = None

    def begins(self):
        self.engine = subprocess.Popen([self.program, str(self.data), "--pretend"], stdin=subprocess.DEVNULL)
        STOPS.append(self.engine)
        until("the engine", lambda: self.runs("door", check=None).returncode == 0)

    def dies(self):
        self.engine.kill()
        self.engine.wait(LONG)

    def words(self, *args, key=True):
        with_key = ["--key", str(self.key)] if key and args[0] not in ("door", "ask") else []
        return [self.program, *args, "--data", str(self.data), *with_key]

    def env(self):
        return {**{k: v for k, v in os.environ.items() if k != "NOVA_KEY"}, "NOVA_DOOR_BY_SCRIPT": "1"}

    def runs(self, *args, check=0, key=True):
        done = subprocess.run(self.words(*args, key=key), stdin=subprocess.DEVNULL, capture_output=True, encoding="utf-8",
                              timeout=LONG, env=self.env())
        assert check is None or done.returncode == check, f"{args} ended with {done.returncode}: {done.stdout}{done.stderr}"
        return done

    def opens(self, *args):
        it = subprocess.Popen(self.words(*args), stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                              encoding="utf-8", env=self.env())
        STOPS.append(it)
        return it

    def new(self, *args):
        return ["new", "--agent", "pretend", "--folder", str(self.work), *args]


def lines(out):
    return [json.loads(it) for it in out.splitlines()]


def first(it, kind):
    """The next line of this kind."""
    for line in it.stdout:
        line = json.loads(line)
        if line["kind"] == kind:
            return line
    raise AssertionError(f"no {kind}: {it.stderr.read()}")


def plays(nova, home):
    nova.begins()
    Window(nova.data).does({"make_workspace": {"id": str(uuid.uuid4()), "name": "Bakery", "folder": str(nova.work)}})

    says("closed until the person opens it")
    nova.key.write_text("nova_none")
    nova.runs("list", check=3)
    assert "Closed" in nova.runs("door").stdout
    nova.runs("door", "open")
    until("the open door", lambda: nova.runs("list", check=None).returncode == 4)

    says("it asks, and the person says yes to its digits")
    asks = nova.opens("ask", "My script", "--key", str(nova.key), "--json")
    code = first(asks, "asks")["code"]
    assert code in nova.runs("door").stdout
    nova.runs("door", "yes", code)
    assert asks.wait(LONG) == 0
    if os.name != "nt":
        assert nova.key.stat().st_mode & 0o777 == 0o600

    says("it starts, gets the answer, says more and lists")
    assert nova.runs(*nova.new("--wait", "ran ls => x\nsay There is one file.")).stdout.strip() == "There is one file."
    note = home / "note.txt"
    note.write_text("From elsewhere.")
    id = nova.runs(*nova.new("--file", str(note), "say Read.")).stdout.strip()
    assert nova.runs("follow", id).stdout.strip() == "Read."
    assert nova.runs("say", id, "--wait", "say More.").stdout.strip() == "More."
    nova.runs(*nova.new("--wait", "fail"), check=1)
    assert len(lines(nova.runs("list", "--json").stdout)) == 3

    says("what makes no sense or is not allowed has its own end")
    nova.runs("new", "words", check=2)
    nova.runs("follow", str(uuid.uuid4()), check=2)
    nova.runs("new", "--agent", "pretend", "--folder", str(home), "say x", check=4)

    says("many at once, each with its own answer")
    done = {}

    def one(n):
        while True:
            it = nova.runs(*nova.new("--wait", f"sleep {n * 20}\nsay Number {n}."), check=None)
            # So many of one program work at once.
            if it.returncode != 6:
                done[n] = (it.returncode, it.stdout.strip())
                return
            time.sleep(0.1)

    all_ = [threading.Thread(target=one, args=(n,)) for n in range(12)]
    [it.start() for it in all_]
    [it.join(LONG) for it in all_]
    assert done == {n: (0, f"Number {n}.") for n in range(12)}, done

    says("a client dies in the middle, and its session goes on")
    it = nova.opens(*nova.new("--follow", "--json", "say One.\nsleep 700\nsay Two."))
    id = first(it, "started")["session"]
    it.kill()
    it.wait(LONG)
    assert "Two." in nova.runs("follow", id).stdout

    says("the engine dies in the middle, and the client goes on with the next one")
    it = nova.opens(*nova.new("--follow", "--json", "say One.\nran ls => x\nwait"))
    id = first(it, "started")["session"]
    first(it, "words")
    nova.dies()
    nova.begins()
    over = first(it, "over")
    assert over["id"] == id and over["state"] == "done" and over["answer"] == "I went on" and it.wait(LONG) == 0, over
    assert nova.runs("say", id, "--wait", "say Again.").stdout.strip() == "Again."

    says("what is no program of ours gets no word")
    if os.name != "nt":
        with socket.socket(socket.AF_UNIX) as web:
            web.settimeout(LONG)
            web.connect(str(nova.data / "door" / "host.sock"))
            web.sendall(b"GET / HTTP/1.1\r\nHost: localhost\r\nOrigin: https://example.com\r\n\r\n")
            try:
                assert web.recv(100) == b""
            except ConnectionResetError:
                pass

    says("it cancels, and the person takes the yes back during work")
    id = nova.runs(*nova.new("say One.\nwait")).stdout.strip()
    nova.runs("cancel", id)
    nova.runs("follow", id, check=5)
    it = nova.opens(*nova.new("--follow", "--json", "say One.\nran ls => x\nwait"))
    id = first(it, "started")["session"]
    first(it, "words")
    assert Window(nova.data).is_at_work(id)
    assert "My script" not in nova.runs("door", "end", "My script").stdout
    assert it.wait(LONG) == 4
    until("the end of its session", lambda: not Window(nova.data).is_at_work(id))
    nova.runs("list", check=4)

    says("closed again")
    nova.runs("door", "close")
    until("the closed door", lambda: nova.runs("list", check=None).returncode == 3)


def main():
    program = str(pathlib.Path(sys.argv[1]).resolve()) if len(sys.argv) > 1 else build()
    # A socket has a short name, and the folder for what is thrown away can have a long one on a Mac.
    with tempfile.TemporaryDirectory(prefix="nova-", dir="/tmp" if sys.platform == "darwin" else None,
                                     ignore_cleanup_errors=True) as home:
        try:
            plays(Nova(program, pathlib.Path(home)), pathlib.Path(home))
        finally:
            for it in STOPS:
                if it.poll() is None:
                    it.kill()
                    it.wait()
    print("All of it went as it should.")


if __name__ == "__main__":
    main()
