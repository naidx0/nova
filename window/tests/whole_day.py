"""A day as a person has it, as fast as it goes, and what the window holds in each part of it. The agent pretends.

    python3 window/tests/whole_day.py <nova-window with the harness> [sessions=30] [long=10] [rest=300] [look=<folder>]

Thirty sessions, ten of them long: 300 to 500 items each, with commands that printed 5 to 50 KB, code in three languages,
changes, twenty pictures and ten helpers. Tabs open and close, talks go to the back and come to the front, words stream. Then
nobody touches it. On Linux it goes without a window (`serve`), so nothing of a graphics card is in it but that of the program
that stands in for one. On Windows `starts.py --day` runs the same day in the real window. Made up, and the same each time.
"""
import json, os, pathlib, random, shutil, signal, socket, struct, subprocess, sys, tempfile, time, zlib

FENCE = "\x60" * 3
SAID = "the window keeps what it needs and gives back the rest while an agent reads files runs tests and says what came of it".split()
CODE = {
    "rust": "/// What is due on day {n}.\npub fn due_{n}(orders: &[Order], day: u32) -> Result<Vec<&Order>, Missing> {{\n    let open = orders.iter().filter(|it| it.day == day && !it.paid);\n    let all: Vec<_> = open.take({n}).collect();\n    if all.is_empty() {{\n        return Err(Missing {{ day, why: \"nothing is due\".into() }});\n    }}\n    Ok(all)\n}}\n",
    "tsx": "export function Row{n}({{ order, onPay }}: Props) {{\n  const [open, setOpen] = useState(false);\n  // It is paid once, and never twice.\n  const total = useMemo(() => order.lines.reduce((sum, it) => sum + it.price * {n}, 0), [order]);\n  return <li className=\"row\" onClick={{() => setOpen(!open)}}>{{order.name}}: {{total.toFixed(2)}}</li>;\n}}\n",
    "python": "def closes_{n}(day, orders):\n    \"\"\"What stands in the till at the end of the day.\"\"\"\n    paid = [it for it in orders if it.day == day and it.paid]\n    if not paid:\n        raise ValueError(f\"nobody paid on {{day}}\")\n    return sum(it.price * {n} for it in paid), len(paid)\n\n",
}


def png(at, n):
    """As large as a screen, 1600 by 1000, and no two alike."""
    wide, high = 1600, 1000
    luck = random.Random(n)
    grounds = [b"\0" + bytes([luck.randint(90, 255), luck.randint(90, 255), luck.randint(90, 255)]) * wide for _ in range(10)]
    part = lambda kind, of: struct.pack(">I", len(of)) + kind + of + struct.pack(">I", zlib.crc32(kind + of))
    rows = b"".join(grounds[y // 100] for y in range(high))
    at.write_bytes(b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", wide, high, 8, 2, 0, 0, 0)) + part(b"IDAT", zlib.compress(rows, 1)) + part(b"IEND", b""))


class Day:
    """What is said on it: each order of the person with the script behind it."""
    def __init__(self, sessions, long, pictures):
        self.luck, self.plays, self.turns, self.bytes = random.Random(7), {}, [], 0
        self.pictures, self.items = list(pictures), 0
        for n in range(sessions):
            of = []
            for turn in range(8 if n < long else 1):
                order = f"Look after part {n + 1}.{turn + 1} of the shop."
                steps = self.turn(n, self.luck.randint(38, 62) if n < long else self.luck.randint(6, 14), turn)
                self.plays[order] = "\n".join([*steps, f"say Over {n + 1}.{turn + 1}."])
                self.bytes += len(self.plays[order]); self.items += len(steps)
                of.append(order)
            self.turns.append(of)

    def line(self): return " ".join(self.luck.choice(SAID) for _ in range(self.luck.randint(6, 16)))

    def prints(self):
        """What a command said: mostly little, and now and then a lot. 5 to 50 KB."""
        size, all_ = int(5_000 * 10 ** self.luck.random()), []
        while size > 0: all_.append(f"{self.luck.randrange(10**6):06} {self.line()}"); size -= len(all_[-1])
        return "\\n".join(all_)

    def code(self):
        kind = self.luck.choice(list(CODE))
        whole = "".join(CODE[kind].format(n=self.luck.randrange(10**4)) for _ in range(self.luck.randint(2, 6)))
        return f"{FENCE}{kind}\\n" + whole.replace("\n", "\\n") + FENCE

    def turn(self, n, many, turn):
        steps = []
        # Ten helpers, one in each long session.
        if many > 30 and turn == 1:
            name = f"till{n}"
            steps += [f"help {name} asks Explore | Look at the till {n} | Read all of it and say what is due.",
                      *(f"help {name} ran grep -rn due{at} src => {self.prints()}" for at in range(12)),
                      f"help {name} say {self.line()}", f"help {name} done {self.line()}"]
        if many > 30 and turn in (2, 5) and self.pictures: steps.append(f"say {FENCE}pictures\\n{self.pictures.pop()} | The page\\n{FENCE}")
        while len(steps) < many:
            of = self.luck.random()
            if of < .45: steps.append(f"ran npm test {self.luck.randrange(10**6)} => {self.prints()}")
            elif of < .6: steps.append(f"edit src/a{self.luck.randrange(10**6)}.rs " + "\\n".join(self.line() for _ in range(self.luck.randint(20, 120))))
            elif of < .78: steps.append(f"say {self.line()}.\\n\\n{self.code()}")
            elif of < .9: steps.append(f"say **{self.line()}** {self.line()}. {self.line()}.\\n\\n- {self.line()}\\n- {self.line()}")
            else: steps.append(f"think {self.line()}. {self.line()}.")
        return steps


class Line:
    """The window's own line for tests."""
    def __init__(self, port, most=60):
        end = time.time() + most
        while True:
            try: self.f = socket.create_connection(("127.0.0.1", port), 120).makefile("rwb"); return
            except OSError:
                if time.time() > end: raise SystemExit("the window did not answer")
                time.sleep(0.1)

    def __call__(self, words):
        self.f.write((words + "\n").encode()); self.f.flush()
        if not (said := self.f.readline()): raise SystemExit(f"{words[:80]}: the window is gone")
        return json.loads(said)

    def do(self, *lines, rest=0.15):
        for it in lines:
            if not (said := self(it)).get("ok"): raise SystemExit(f"{it[:200]}: {str(said)[:600]}")
            time.sleep(rest)

    def text(self, of): return json.dumps(self(f"tree {of}"), ensure_ascii=False).replace("\u00a0", " ")

    def tabs(self): return self("tree .tab").get("nodes") or []


def lives(line, data, says, rest, sessions=30, long=10, look=None):
    """`says(when)` is called at each part of it. Gives what `says` gave after the start and after the rest."""
    pictures = []
    for n in range(20):
        pictures.append(data.parent / f"page-{n}.png"); png(pictures[-1], n)
    day = Day(sessions, long, pictures)
    (data / "plays.json").write_text(json.dumps(day.plays))
    print(f"DAY {sessions} sessions, {day.items} steps, {day.bytes / 1e6:.1f} MB of what agents did", flush=True)
    time.sleep(12)
    first = says("at rest after the start")

    def sends(order, over):
        line.do('click ".pane.on .talk .field"', "commit " + json.dumps(order), "key Enter")
        end = time.time() + 180
        while over not in line.text(".pane.on .answer"):
            if time.time() > end: raise SystemExit(f"it never said {over}: {line.text('.pane.on .answer')[-1500:]}")
            time.sleep(0.1)

    for n, of in enumerate(day.turns):
        line.do('click "#new-tab"')
        for turn, order in enumerate(of): sends(order, f"Over {n + 1}.{turn + 1}.")
        # One reads back in it, and looks at another one now and then.
        line.do("move 700 400", *["wheel 0 -1500"] * (6 if len(of) > 1 else 1), rest=0.05)
        if n % 3 == 2: line.do(*["key Ctrl+Tab"] * 3)
        # So many stay open, as somebody has them.
        if len(line.tabs()) > 12: line.do("key Ctrl+Tab", "key Ctrl+w" if sys.platform == "linux" else "key Cmd+w")
        if n + 1 == long: says(f"{long} long talks")
    says(f"{sessions} sessions")
    if look: line.do(f"shot day", rest=1)
    for _ in range(2 * len(line.tabs())): line.do("key Ctrl+Tab")
    says("each tab was in front twice")
    line.do('click "#new-tab"', 'click ".pane.on .talk .field"', 'commit "stream 20"', "key Enter")
    time.sleep(10); says("while words stream"); time.sleep(14)
    says("they are all there")
    time.sleep(rest)
    return first, says(f"{rest} seconds later")


def main():
    exe, *more = sys.argv[1:]
    how = dict(it.split("=", 1) for it in more)
    room = pathlib.Path(tempfile.mkdtemp(prefix="nova-day-"))
    data = room / "data"; data.mkdir()
    free = socket.socket(); free.bind(("127.0.0.1", 0)); port = free.getsockname()[1]; free.close()
    wrap = how["with"].split() if "with" in how else []
    with open(room / "log", "w") as log:
        run = subprocess.Popen([*wrap, exe, "serve", "--control", str(port), "--out", str(room / "out"), "--data", str(data), "--pretend"], stdout=log, stderr=log)

    def of(pid):
        """What is its own, and what of that is the heap."""
        kinds, kind = {}, ""
        for it in pathlib.Path(f"/proc/{pid}/smaps").read_text().splitlines():
            head = it.split()
            if "-" in head[0] and not head[0].endswith(":"): kind = head[5] if len(head) > 5 else "none"
            elif head[0] in ("Private_Dirty:",): kinds[kind] = kinds.get(kind, 0) + int(head[1]) / 1024
        return sum(kinds.values()), kinds.get("[heap]", 0) + kinds.get("none", 0)

    try:
        line = Line(port)
        line.do("size 1280 800", rest=2)
        # Under a tool that counts, the program is its child.
        pid = run.pid
        def says(when):
            own, heap = of(pid); it = line("stats")
            print(f"HOLDS {when}: {own:.0f} MB its own, {heap:.0f} of it heap; {it['nodes']} nodes, {it['images']} pictures, {len(line.tabs())} tabs", flush=True)
            return own
        if wrap: pid = int(subprocess.run(["pgrep", "-f", f"^{exe} serve --control {port}"], capture_output=True, text=True).stdout.split()[0])
        first, last = lives(line, data, says, int(how.get("rest", 300)), int(how.get("sessions", 30)), int(how.get("long", 10)), how.get("look"))
        print(f"THE DAY LEFT {last - first:.0f} MB")
        if wrap: line("quit"); run.wait(120)
    finally:
        run.kill()
        # Its engine and its agents, by the folder that only they have.
        for it in pathlib.Path("/proc").glob("[0-9]*/cmdline"):
            try:
                if str(data).encode() in it.read_bytes(): os.kill(int(it.parent.name), signal.SIGKILL)
            except OSError: pass
        if "look" in how: shutil.copytree(room / "out", how["look"], dirs_exist_ok=True)
        shutil.rmtree(room, ignore_errors=True)


if __name__ == "__main__": main()
