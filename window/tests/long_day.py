"""What a long day leaves in memory: opens and closes sessions, pictures, diagrams and pages in the real window, one program
after the other, and says what each had in memory (`phys_footprint`, the number of the Activity Monitor) at the same moments.

    python3 window/tests/long_day.py <before> <after> [sessions=50] [files=20] [diagrams=10] [pages=6] [rounds=2] [rest=20] [look]

Both are `nova-window`, release, with `--features harness`. One program alone gives half a table. The second round tells a
cache that is full from something that grows for ever. `look` keeps what `vmmap`, `heap` and `leaks` say of each window at the
end. The agent pretends, and the pages come from this computer. Exit code 1 when a step of the day did not happen.
"""
import ctypes, http.server, json, os, pathlib, re, shutil, struct, subprocess, sys, threading, time, zlib

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import unseen
from unseen import Nova, until

unseen.awake = lambda: None
os.environ.setdefault("NOVA_UNSEEN_LOCKED", "draws")
EXES = [pathlib.Path(it).resolve() for it in sys.argv[1:] if "=" not in it and it != "look"]
many = {"sessions": 50, "files": 20, "diagrams": 10, "pages": 6, "rounds": 2, "rest": 20}
many |= {k: int(v) for k, v in (it.split("=") for it in sys.argv[1:] if "=" in it)}
# A page sleeps 15 s after somebody looked at it last.
SLEEPS = 25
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


class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = f"<!doctype html><title>Page {self.path[1:]}</title>" + "<p>Some words of a page that go on for a line or two.</p>" * 400
        self.send_response(200); self.send_header("Content-Type", "text/html"); self.end_headers(); self.wfile.write(body.encode())

    def log_message(self, *_): pass


def day(exe, site):
    """Each moment of the day: its name, the second in which it was, and what window, engine and pages had in memory."""
    all_, missed, began = [], [], time.time()
    with Nova(exe) as n:
        def web():
            told = says("launchctl", "print", f"pid/{n.run.pid}")
            return re.findall(r"^\s+([1-9]\d*)\s+\S+\s+com\.apple\.WebKit\.WebContent", told, re.M)

        def tells(name):
            pages, engine = web(), says("pgrep", "-f", f"host.*{n.data}").split()
            if not engine: missed.append(f"{name}: no engine")
            all_.append((name, time.time() - began, footprint(n.run.pid), sum(map(footprint, engine)), sum(map(footprint, pages)), len(pages)))
            print(f"  {all_[-1][1]:4.0f} s  {name}", file=sys.stderr, flush=True)

        def sees(there, most=20):
            if not until(lambda: n.has(there), most): missed.append(f"{there} did not come")

        def answers(words, there):
            n.do('click "#new-tab"', rest=0.1)
            line = json.dumps("say " + words.replace("\n", "\\n"))
            n.do('click ".pane.on .talk .field"', "commit " + line, "key Enter", rest=0.1)
            sees(there)

        def shuts():
            while len(n.all(".tab")) > 1: n.do('click ".tab.on .cross"', rest=0.05)

        time.sleep(8); tells("just opened")
        for round in range(1, many["rounds"] + 1):
            then = lambda what: tells(f"round {round}, {what}")
            for at in range(many["sessions"]):
                answers(f"Answer of session {at}. " + "It goes on for some lines, with **bold** words. " * 60, ".pane.on .answer")
                shuts()
            then(f"{many['sessions']} sessions closed")
            for at in range(many["files"]):
                file = n.at / f"photo-{round}-{at}.png"; file.write_bytes(png(at + 1))
                answers(f"I made [{file.name}]({file}).", ".pane.on .answer a")
                n.do('click ".pane.on .answer a"', rest=0.1)
                sees(".file-stage", 10); time.sleep(0.3); shuts()
            then(f"{many['files']} pictures closed")
            for at in range(many["diagrams"]):
                boxes = "\n".join(f"A{i}[Step {at} {i}] --> A{i + 1}[Step {at} {i + 1}]" for i in range(14))
                answers("\x60\x60\x60mermaid\nflowchart LR\n" + boxes + "\n\x60\x60\x60\n", ".pane.on .answer"); time.sleep(0.3); shuts()
            then(f"{many['diagrams']} diagrams closed")
            for at in range(many["pages"]):
                n.do('click "#new-tab"', 'click "#new-page"', f'commit "http://127.0.0.1:{site.server_port}/{round}-{at}"', "key Enter", rest=0.7)
            then(f"{many['pages']} pages open")
            time.sleep(SLEEPS); then(f"{SLEEPS} s later, all but one asleep")
            shuts(); time.sleep(many["rest"]); then(f"all closed for {many['rest']} s")
        if "look" in sys.argv:
            to = pathlib.Path(f"/tmp/nova-long-day-{n.run.pid}"); to.mkdir()
            for name, words in {"vmmap": ["vmmap", "--summary"], "heap": ["heap", "-s"], "leaks": ["leaks"]}.items():
                (to / name).write_text(says(*words, str(n.run.pid)))
            print("kept in", to, file=sys.stderr, flush=True)
    return all_, missed


def main():
    if not EXES: raise SystemExit(__doc__)
    for it in EXES:
        if not it.is_file(): raise SystemExit(f"there is no program {it}")
    site = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=site.serve_forever, daemon=True).start()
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
