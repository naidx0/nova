"""What a long day leaves in memory: opens and closes sessions, pictures, diagrams and pages in the real window, one program
after the other, and says what each had in memory (`phys_footprint`, the number of the Activity Monitor) at the same moments.

    python3 window/tests/long_day.py <before> <after> [sessions=50] [files=20] [diagrams=10] [pages=6] [rounds=2] [rest=20] [look]
    python3 window/tests/long_day.py hour <program> [size=1800x1091] [minutes=60] [rounds=6] [sessions=10] [tabs=12] [files=40]
        [pages=3] [after=12] [look]

All are `nova-window`, release, with `--features harness`. One program alone gives half a table. The second round tells a
cache that is full from something that grows for ever. `look` keeps what `vmmap`, `heap` and `leaks` say of each window at the
end. The agent pretends, and the pages come from this computer. Exit code 1 when a step of the day did not happen.

`hour` is one person's hour, in a window of so many points: sessions with long talks, tabs that come and go, pages that stay
open, pictures, diagrams, the list of models, the Inbox, the settings, an agent that writes, and in each round then nobody.
Every five minutes it says what counts against the window, by kind, and how much of its heap is in use. One look tells little:
for each picture the surfaces and what the graphics keep come back, and go again a few seconds later. So beside it stand the
average of the last minute and the most since the look before. What is in use at the end of each round tells what grows with
every one of them. At the end nobody comes for `after` minutes. `look` keeps what the system's tools said at each moment.
"""
import contextlib, ctypes, http.server, json, os, pathlib, random, re, shutil, struct, subprocess, sys, threading, time, zlib

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import unseen
from unseen import Nova, until

unseen.measures()
HOUR = "hour" in sys.argv
EXES = [pathlib.Path(it).resolve() for it in sys.argv[1:] if "=" not in it and it not in ("look", "hour")]
many = {"sessions": 50, "files": 20, "diagrams": 10, "pages": 6, "rounds": 2, "rest": 20}
if HOUR: many |= {"sessions": 10, "files": 40, "pages": 3, "rounds": 6, "tabs": 12, "minutes": 60, "after": 12, "size": "1800x1091"}
many |= {k: v if k == "size" else int(v) for k, v in (it.split("=") for it in sys.argv[1:] if "=" in it)}
# A page sleeps 15 s after somebody looked at it last.
SLEEPS = 25
FENCE = "\x60" * 3
libproc = ctypes.CDLL("/usr/lib/libproc.dylib")


def footprint(pid):
    room = (ctypes.c_uint64 * 64)()
    return room[2 + 7] / 1e6 if libproc.proc_pid_rusage(int(pid), 2, ctypes.byref(room)) == 0 else 0.0


def says(*words): return subprocess.run(words, capture_output=True, text=True).stdout


def png(seed, wide=2400, high=1500):
    line = lambda y: b"\0" + bytes((x * seed + y * 3) % 256 for x in range(wide)) * 3
    part = lambda name, data: struct.pack(">I", len(data)) + name + data + struct.pack(">I", zlib.crc32(name + data))
    rows = [line(y) for y in range(64)]
    head = part(b"IHDR", struct.pack(">IIBBBBB", wide, high, 8, 2, 0, 0, 0))
    return b"\x89PNG\r\n\x1a\n" + head + part(b"IDAT", zlib.compress(b"".join(rows[y % 64] for y in range(high)), 1)) + part(b"IEND", b"")


def diagram(name):
    boxes = "\n".join(f"A{i}[Step {name} {i}] --> A{i + 1}[Step {name} {i + 1}]" for i in range(14))
    return f"{FENCE}mermaid\nflowchart LR\n{boxes}\n{FENCE}\n"


class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = f"<!doctype html><title>Page {self.path[1:]}</title>" + "<p>Some words of a page that go on for a line or two.</p>" * 400
        self.send_response(200); self.send_header("Content-Type", "text/html"); self.end_headers(); self.wfile.write(body.encode())

    def log_message(self, *_): pass


class Walk:
    """What a person does in the window, and what did not come of it."""
    def __init__(self, n): self.n, self.missed, self.began = n, [], time.time()

    def web(self):
        told = says("launchctl", "print", f"pid/{self.n.run.pid}")
        return re.findall(r"^\s+([1-9]\d*)\s+\S+\s+com\.apple\.WebKit\.WebContent", told, re.M)

    def engine(self, name):
        found = says("pgrep", "-f", f"host.*{self.n.data}").split()
        if not found: self.missed.append(f"{name}: no engine")
        return found

    def sees(self, there, most=20):
        if not until(lambda: self.n.has(there), most): self.missed.append(f"{there} did not come")

    def sends(self, words, rest=0.1):
        self.n.do('click ".pane.on .talk .field"', "commit " + json.dumps(words), "key Enter", rest=rest)

    def answers(self, words, there):
        self.n.do('click "#new-tab"', rest=0.1)
        self.sends("say " + words.replace("\n", "\\n")); self.sees(there)

    def looks(self, file):
        """A picture that an answer names, in its own tab."""
        self.answers(f"I made [{file.name}]({file}).", ".pane.on .answer a")
        self.n.do('click ".pane.on .answer a"', rest=0.1)
        self.sees(".file-stage", 10); time.sleep(0.3)

    def opens(self, address):
        self.n.do('click "#new-tab"', 'click "#new-page"', f'commit "{address}"', "key Enter", rest=0.7)

    def shuts(self, down_to=1):
        while len(self.n.all(".tab")) > down_to: self.n.do('click ".tab.on .cross"', rest=0.05)

    def each(self):
        """Every tab comes to the front once, by the keys: a strip that is full folds some of them away. How many there are."""
        seen = []
        while (on := [it["id"] for it in self.n.all(".tab.on")]) and on[0] not in seen:
            seen += on; self.n.do("key Ctrl+Tab", rest=0.4)
        return len(seen)

    def rows(self, of, most):
        """So many of these sessions, as they stand in the list one after the other. It shows eight, and all once that is pressed."""
        if any(it["text"].endswith("more") for it in self.n.all("#more-default")): self.n.do('click "#more-default"', rest=0.5)
        self.n.do("move 136 400", "wheel 0 -9000", rest=0.3)
        found = []
        for _ in range(40):
            found += [it["id"] for it in self.n.all(".session .what") if it["id"] in of and it["id"] not in found]
            if len(found) >= min(most, len(of)): return found[:most]
            self.n.do("wheel 0 160", rest=0.1)
        self.missed.append(f"{len(found)} of the {len(of)} long talks are in the list")
        return found

    def shuts_all(self):
        for _ in range(100):
            left = self.n.all(".tab")
            if len(left) == 1 and left[0]["text"] == "New tab": return
            self.n.do("key Cmd+w", rest=0.3)
        self.missed.append("tabs are left that were shut")

    def writes(self, name, said):
        to = pathlib.Path(f"/tmp/nova-long-day-{self.n.run.pid}"); to.mkdir(exist_ok=True)
        (to / name.replace(" ", "-")).write_text(said)
        return to

    def keeps(self):
        for name, words in {"vmmap": ["vmmap", "--summary"], "heap": ["heap", "-s"], "leaks": ["leaks"]}.items():
            to = self.writes(name, says(*words, str(self.n.run.pid)))
        print("kept in", to, file=sys.stderr, flush=True)


def day(exe, site):
    """Each moment of the day: its name, the second in which it was, and what window, engine and pages had in memory."""
    all_ = []
    with Nova(exe, **unseen.INSTALLED) as n:
        it = Walk(n)

        def tells(name):
            pages, engine = it.web(), it.engine(name)
            all_.append((name, time.time() - it.began, footprint(n.run.pid), sum(map(footprint, engine)), sum(map(footprint, pages)), len(pages)))
            print(f"  {all_[-1][1]:4.0f} s  {name}", file=sys.stderr, flush=True)

        time.sleep(8); tells("just opened")
        for round in range(1, many["rounds"] + 1):
            then = lambda what: tells(f"round {round}, {what}")
            # Of a part that was left out there is nothing to draw.
            part = lambda name: n.draws(name) if many[name] else contextlib.nullcontext()
            with part("sessions"):
                for at in range(many["sessions"]):
                    it.answers(f"Answer of session {at}. " + "It goes on for some lines, with **bold** words. " * 60, ".pane.on .answer")
                    it.shuts()
            then(f"{many['sessions']} sessions closed")
            with part("files"):
                for at in range(many["files"]):
                    file = n.at / f"photo-{round}-{at}.png"; file.write_bytes(png(at + 1))
                    it.looks(file); it.shuts()
            then(f"{many['files']} pictures closed")
            with part("diagrams"):
                for at in range(many["diagrams"]):
                    it.answers(diagram(at), ".pane.on .answer"); time.sleep(0.3); it.shuts()
            then(f"{many['diagrams']} diagrams closed")
            with part("pages"):
                for at in range(many["pages"]): it.opens(f"http://127.0.0.1:{site.server_port}/{round}-{at}")
            then(f"{many['pages']} pages open")
            time.sleep(SLEEPS); then(f"{SLEEPS} s later, all but one asleep")
            it.shuts(); time.sleep(many["rest"]); then(f"all closed for {many['rest']} s")
        if "look" in sys.argv: it.keeps()
    return all_, it.missed


REPO = pathlib.Path(__file__).resolve().parents[3]
CODE = {"rust": "native/window/src/**/*.rs", "tsx": "desktop/src/*.tsx", "ts": "desktop/src/*.ts", "css": "desktop/src/*.css",
        "python": "native/window/tests/*.py", "js": "scripts/*.mjs", "bash": "scripts/*.sh", "yaml": ".github/workflows/*.yml",
        "markdown": "docs/*.md"}
SAID = "the window keeps what it needs and gives back the rest while an agent reads files runs tests and says what came of it".split()
# Who measures beside others can put something here that says when it presses, and when it only rests.
busy = contextlib.nullcontext


def turns(luck, code):
    """What one turn has, as three orders: words and what commands printed, code in four languages, files that were changed."""
    line = lambda: " ".join(luck.choice(SAID) for _ in range(luck.randint(6, 18)))
    lines = lambda many: "\\n".join(line() for _ in range(many))

    def part(kind):
        whole = luck.choice(code[kind]).read_text(errors="replace").replace(FENCE, "").splitlines()
        at = luck.randrange(max(1, len(whole) - 60))
        return f"say Here:\\n\\n{FENCE}{kind}\\n" + "\\n".join(whole[at:at + 60]) + f"\\n{FENCE}"

    talk = [f"say **{line()}** {line()} {line()}\nran npm run {luck.randrange(10**6)} => {lines(120)}" for _ in range(12)]
    changed = [f"edit src/a{luck.randrange(10**6)}.rs {lines(60)}" for _ in range(4)]
    return ["\n".join(talk), "\n".join(map(part, luck.sample(sorted(code), 4))), "\n".join(changed)]


def hour(exe, site):
    """Each fifth minute and the end of each round, and what counts against the window then."""
    luck, code, all_ = random.Random(5), {kind: sorted(REPO.glob(where)) for kind, where in CODE.items()}, []
    code = {kind: files for kind, files in code.items() if files}
    size, each = tuple(map(int, many["size"].split("x"))), many["minutes"] * 60 / many["rounds"]
    with Nova(exe, size, **unseen.INSTALLED) as n:
        it, told, sent, long, was = Walk(n), 0, 0, [], []
        # In the MB of `footprint`, so that all of a line can be added up.
        mb = lambda pid: footprint(pid) / 1.048576

        def watches():
            while n.run.poll() is None: was.append((time.time(), mb(n.run.pid))); time.sleep(0.2)

        threading.Thread(target=watches, daemon=True).start()

        def tells(name):
            lately, high = [it for at, it in was if at > time.time() - 60], max(it for _, it in was)
            of, said = unseen.kinds(n.run.pid)
            part = lambda like: sum(mb for kind, mb in of.items() if re.search(like, kind))
            whole, heap, surfaces, graphics = part("^TOTAL"), part("^MALLOC"), part("IOSurface"), part("graphics|IOAccel")
            # Of a copy: else the window stands still for seconds, and draws all of it anew.
            holds = says("heap", "-s", "--forkCorpse", str(n.run.pid))
            used = re.search(r"All zones: \d+ nodes \((\d+) bytes\)", holds)
            pages = it.web()
            row = (whole, sum(lately) / len(lately), high, heap, int(used[1]) / 2**20 if used else 0.0, surfaces, graphics, whole - heap - surfaces - graphics,
                   sum(map(mb, it.engine(name))), sum(map(mb, pages)))
            all_.append((name, *row, len(pages))); was.clear(); was.append((time.time(), whole))
            if "look" in sys.argv: it.writes(f"{len(all_):02} {name}", said + "\n" + holds)
            print(f"  {(time.time() - it.began) / 60:5.1f} min  {name:26} window {row[0]:4.0f}, on average {row[1]:4.0f}, at most {row[2]:4.0f}: heap {row[3]:4.0f} with "
                  f"{row[4]:4.0f} in use, surfaces {row[5]:4.0f}, graphics {row[6]:4.0f}, rest {row[7]:3.0f}   engine {row[8]:4.0f}", file=sys.stderr, flush=True)

        def rests(until_=0.0):
            """Until that second nobody does anything. Whenever five more minutes are over it says what is held."""
            nonlocal told
            while True:
                now = time.time() - it.began
                if now >= (told + 1) * 300:
                    told += 1; tells(f"minute {told * 5}")
                if now >= until_: return
                time.sleep(min(2, until_ - now))

        def ends(words):
            """Sent, and all that it brings is there."""
            nonlocal sent
            sent += 1; it.sends(f"{words}\nsay Told {sent}.", 0.5)
            if not until(lambda: f"Told {sent}." in n.text(".pane.on .answer"), 120): it.missed.append(f"turn {sent} did not end")
            rests()

        def begins(name):
            n.do('click "#new-tab"', rest=0.4); it.sees(".pane.on .talk .field"); it.sends(name, 2)

        time.sleep(8); tells("just opened")
        for round in range(many["rounds"]):
            with busy():
                if round == 0:
                    for at in range(many["sessions"]):
                        begins(f"show long talk {at}"); long.append(n.all(".session .what")[0]["id"])
                        for _ in range(2):
                            for words in turns(luck, code): ends(words)
                    it.shuts_all()
                part = lambda of: range(round * of // many["rounds"], (round + 1) * of // many["rounds"])
                pictures = [n.at / f"photo-{at}.png" for at in part(many["files"])]
                for at, file in enumerate(pictures): file.write_bytes(png(round * 10 + at + 1))
                for file in pictures[4:]: it.looks(file); rests()
                it.answers(diagram(round), ".pane.on .answer"); time.sleep(0.5)
                begins("show words that come")
                with n.draws("an agent writes"): it.sends("stream 20", 20)
                rests()
                # The long talks come back from the list, each in a tab of its own. What was new in this round stands over them.
                rows = it.rows(long, many["tabs"] - len(pictures[4:]) - 2)
                for row in rows:
                    n.do(f'a11y scroll-into-view "#{row}"', f'click "#{row}"', rest=0.5); ends("say Something more.")
                for words in turns(luck, code): ends(words)
                ends("say " + "\\n\\n".join(f"![{file.stem}]({file})" for file in pictures[:4]))
                n.do('click ".pane.on .model"', rest=1.2); n.do("key Escape")
                for there in "#find", "#settings", "#control": n.do(f'click "{there}"', rest=1.5); n.do("key Escape")
                n.do('click ".session .what"', rest=0.5)
                tells(f"round {round + 1}, {it.each()} tabs open")
                it.shuts_all()
                for at in range(many["pages"]): it.opens(f"http://127.0.0.1:{site.server_port}/{at}")
            rests((round + 1) * each); tells(f"round {round + 1}, then nobody")
        rests(many["minutes"] * 60 + many["after"] * 60); tells(f"{many['after']} minutes nobody")
        if "look" in sys.argv: it.keeps()
    return all_, it.missed


def main():
    if not EXES or HOUR and len(EXES) > 1 or many["rounds"] < 1 or not HOUR and not any(many[it] for it in ("sessions", "files", "diagrams", "pages")): raise SystemExit(__doc__)
    for it in EXES:
        if not it.is_file(): raise SystemExit(f"there is no program {it}")
    site = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=site.serve_forever, daemon=True).start()
    if HOUR:
        rows, missed = hour(EXES[0], site)
        print(f"MB of memory, in a window of {many['size']} points.\n")
        print("| moment | window | on average | at most | its heap | of it in use | surfaces | graphics | rest | engine | web pages |\n|---|" + "---:|" * 10)
        for name, *all_, count in rows: print(f"| {name} | " + " | ".join(f"{mb:.0f}" for mb in all_) + f" in {count} |")
        for what in missed: print(f"NOT AS IT SHOULD: {what}")
        shutil.rmtree(unseen.WORK, ignore_errors=True)
        raise SystemExit(bool(missed))
    days = [day(exe, site) for exe in EXES]
    names = ["before", "after"][-len(days):] if len(days) < 3 else [str(it) for it in EXES]
    print("MB of memory. The second is that of each program's own day.\n")
    print("| moment | " + " | ".join(f"{name}: at second | window | engine | pages" for name in names) + " |")
    print("|---|" + "---:|" * 4 * len(days))
    for rows in zip(*(rows for rows, _ in days)):
        print(f"| {rows[0][0]} | " + " | ".join(f"{at:.0f} | {window:.0f} | {engine:.0f} | {pages:.0f} in {count}" for _, at, window, engine, pages, count in rows) + " |")
    for name, (_, missed) in zip(names, days):
        for what in missed: print(f"NOT AS IT SHOULD, {name}: {what}")
    shutil.rmtree(unseen.WORK, ignore_errors=True)
    raise SystemExit(any(missed for _, missed in days))


if __name__ == "__main__": main()
