"""A day as a person has it, as fast as it goes, and what the window holds in each part of it. The agent pretends.

    python3 window/tests/whole_day.py <nova-window with the harness> [sessions=30] [long=10] [rest=300] [empty] [look=<folder>]

Thirty sessions, ten of them long: 300 to 500 items each, with commands that printed 5 to 50 KB, code in three languages,
changes, twenty pictures and ten helpers. Tabs open and close, talks go to the back and come to the front, words stream. Then
nobody touches it. It begins on what some weeks of work leave behind (`large_store.py`), or on nothing with `empty`. The window
says itself what it keeps, by owner (`src/weighs.rs`). On Linux it goes without a window (`serve`), so nothing of a graphics card is in it but that of the program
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
        # With `/` everywhere: `\\n` is a new line in a script, also in the middle of a path.
        self.pictures, self.items = [it.as_posix() for it in pictures], 0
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


def owners(line, data):
    """What the window says of itself: MB by owner, as the person gets it from Find."""
    at = data / "memory.txt"
    at.unlink(missing_ok=True)
    line.do('click "#find"', rest=0.5)
    line.do('commit "what nova keeps in memory"', rest=0.8)
    line.do("key Enter", rest=0.5)
    end = time.time() + 20
    while not at.exists() or "still with Nova" not in at.read_text():
        if time.time() > end: raise SystemExit(f"it wrote no count: {line.text('.hit')[:600]}")
        time.sleep(0.1)
    line.do("key Cmd+w")
    return {name.strip(): float(mb) for mb, name in (it.split(" MB ", 1) for it in at.read_text().splitlines() if " MB " in it)}


def card(stats):
    """What the kit counts of the memory of the graphics, in MB by kind. Without a card of its own it lies in the program."""
    gpu = stats.get("gpu") or {}
    mb = lambda it: (it.get("total", 0) if isinstance(it, dict) else it or 0) / 1e6
    kinds = "root scratch shown hidden recycler glyphs images freeImages".split()
    return f"      the card has {mb(gpu.get('allocated')):.1f} MB, counted {mb(gpu.get('counted')):.1f}: " + ", ".join(f"{it} {mb(gpu.get(it)):.1f}" for it in kinds)


def begun(line, data, ends):
    """A Nova that pretends begins the folder, so its tables are those of this Nova, and then some weeks of work are put in."""
    import large_store
    line.do('click "#new-tab"', 'click ".pane.on .talk .field"', 'commit "say Hello."', "key Enter", rest=1)
    time.sleep(3); ends()
    large_store.fill(data)
    # The projects of that work, the first one as large as one mostly is.
    for n in range(14):
        at = pathlib.Path(f"/tmp/nova-large/{n}/src")
        at.mkdir(parents=True, exist_ok=True)
        for k in range(3_000 if n == 0 else 60): (at / f"part_{k // 40}").mkdir(exist_ok=True); (at / f"part_{k // 40}/file_{k}.rs").write_text(f"pub const N: u32 = {k};\n")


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
        end = time.time() + 900
        while over not in line.text(".pane.on .answer"):
            if time.time() > end: raise SystemExit(f"it never said {over}: {line.text('.pane.on .answer')[-1500:]}")
            time.sleep(0.1)

    for n, of in enumerate(day.turns):
        line.do('click "#new-tab"')
        for turn, order in enumerate(of): sends(order, f"Over {n + 1}.{turn + 1}.")
        # One reads back in it, and looks at another one now and then.
        line.do("move 700 400", *["wheel 0 -1500"] * (6 if len(of) > 1 else 1), rest=0.05)
        if n % 3 == 2: line.do(*["key Ctrl+Tab"] * 3)
        # Some stay open, as somebody has them, and some are done with at once.
        if n >= long and n % 2: line.do("key Cmd+w")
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
    how = dict(it.split("=", 1) for it in more if "=" in it)
    room = pathlib.Path(tempfile.mkdtemp(prefix="nova-day-"))
    data = room / "data"; data.mkdir()
    free = socket.socket(); free.bind(("127.0.0.1", 0)); port = free.getsockname()[1]; free.close()
    wrap, run = how["with"].split() if "with" in how else [], None

    def starts(wrap):
        nonlocal run
        with open(room / "log", "a") as log:
            run = subprocess.Popen([*wrap, exe, "serve", "--control", str(port), "--out", str(room / "out"), "--data", str(data), "--pretend"], stdout=log, stderr=log)
        return Line(port, 600)

    def ends():
        """The window, its engine and its agents, by the folder that only they have."""
        if run: run.kill(); run.wait()
        for it in pathlib.Path("/proc").glob("[0-9]*/cmdline"):
            try:
                if str(data).encode() in it.read_bytes(): os.kill(int(it.parent.name), signal.SIGKILL)
            except OSError: pass
        time.sleep(1)

    def of(pid):
        """What is its own."""
        its = pathlib.Path(f"/proc/{pid}/smaps_rollup").read_text().splitlines()
        return sum(int(it.split()[1]) for it in its if it.startswith("Private_Dirty:")) / 1000

    try:
        if "empty" not in more: begun(starts([]), data, ends)
        line = starts(wrap)
        line.do("size 1280 800", rest=2)
        # Under a tool that counts, the program is its child.
        pid = int(subprocess.run(["pgrep", "-f", f"^{exe} serve --control {port}"], capture_output=True, text=True).stdout.split()[0])

        def says(when):
            own, it, tabs = of(pid), line("stats"), len(line.tabs())
            by = owners(line, data)
            print(f"HOLDS {when}: {own:.0f} MB its own; {it['nodes']} nodes, {it['images']} pictures, {tabs} tabs")
            print(card(it))
            print("".join(f"      {mb:8.2f} MB  {name}\n" for name, mb in by.items() if mb >= 0.05), end="", flush=True)
            return own
        first, last = lives(line, data, says, int(how.get("rest", 300)), int(how.get("sessions", 30)), int(how.get("long", 10)), how.get("look"))
        print(f"THE DAY LEFT {last - first:.1f} MB")
        if wrap: line("quit"); run.wait(600)
    finally:
        ends()
        if "look" in how: shutil.copytree(room / "out", how["look"], dirs_exist_ok=True)
        shutil.rmtree(room, ignore_errors=True)


if __name__ == "__main__": main()
