"""How soon public pages are there in Nova and in the installed Edge, on Windows, on a desktop that nobody sees. By hand only:
it reads five sites, signs in nowhere and sends nothing.

    python tests/loads_windows.py <nova-window.exe, release, built with --features harness> [another one ...] [rounds] [first] [again]

Each round starts all of them anew, each with an empty place to keep things, and who begins changes. The address is typed,
half a second later comes Enter. With `first` it is the first page after the start, as soon as the window can be typed in.
With `again` each keeps its place, and was at all of them once before: that visit is not counted.
Milliseconds from Enter, by the page's own clock:

    goes    the engine has begun with it: all before this is ours
    byte    the first word of the site
    drawn   the first words or pictures are on the glass
    large   the largest of them is
    usable  it is built, and none of its own work of more than 50 ms is left that began before it was loaded
    loaded  all of it is there
"""
import ctypes, json, os, pathlib, shutil, socket, statistics, subprocess, sys, tempfile, time, urllib.request

import psutil, websocket

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from ctypes import wintypes as w
from hidden import Control, Window, user

EDGE = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
SITES = ["https://duckduckgo.com/?q=harbour+museum", "https://www.theguardian.com/international", "https://github.com/rust-lang/rust",
         "https://www.youtube.com/", "https://en.wikipedia.org/wiki/Harbour"]
KEYS = ["goes", "byte", "drawn", "large", "usable", "loaded"]
ASKS = """new Promise(done => { const got = {}, all = {longtask: 0, 'largest-contentful-paint': 0};
  for (const type in all) new PerformanceObserver(list => { for (const e of list.getEntries()) (got[type] ??= []).push([e.startTime, e.duration]) }).observe({type, buffered: true});
  setTimeout(() => { const n = performance.getEntriesByType('navigation')[0], p = performance.getEntriesByName('first-contentful-paint')[0];
    if (!n || !n.loadEventEnd || !p) return done(null);
    const long = (got.longtask ?? []).filter(([at]) => at <= n.loadEventEnd).map(([at, took]) => at + took);
    done({from: performance.timeOrigin, goes: 0, byte: n.responseStart, drawn: p.startTime, large: (got['largest-contentful-paint'] ?? []).at(-1)?.[0],
      usable: Math.max(n.domContentLoadedEventEnd, p.startTime, ...long), loaded: n.loadEventEnd, line: n.connectEnd - n.startTime, title: document.title}) }, 50) })"""


def free():
    with socket.socket() as s: s.bind(("127.0.0.1", 0)); return s.getsockname()[1]


def door(port, path): return json.loads(urllib.request.urlopen(f"http://127.0.0.1:{port}{path}", timeout=5).read())


def ask(page, method, **params):
    s = websocket.create_connection(page["webSocketDebuggerUrl"], timeout=8, suppress_origin=True)
    try:
        s.send(json.dumps({"id": 1, "method": method, "params": params}))
        while True:
            got = json.loads(s.recv())
            if got.get("id") == 1: return got.get("result", {})
    finally: s.close()


class Browser:
    def __init__(self, name, at):
        self.name, self.port, self.at = name, free(), at

    def times(self, site, began, most=15):
        """Once all of it is there, and a moment more, for what is drawn late."""
        host, end, got = site.split("/")[2].removeprefix("www."), time.time() + most, None
        while time.time() < end:
            time.sleep(0.3)
            try:
                for page in door(self.port, "/json"):
                    if page["type"] != "page" or host not in page["url"].split("/")[2 if "//" in page["url"] else 0]: continue
                    is_ = ask(page, "Runtime.evaluate", expression=ASKS, awaitPromise=True, returnByValue=True).get("result", {}).get("value")
                    if is_ and is_["from"] > began - 50:
                        if got: return is_
                        got = is_; time.sleep(1)
            except (OSError, websocket.WebSocketException, IndexError): pass
        return got

    def ends(self):
        them = [it for it in psutil.process_iter(["cmdline"]) if it.info["cmdline"] and any(str(self.at) in word for word in it.info["cmdline"])]
        for it in them:
            try: it.kill()
            except psutil.Error: pass
        psutil.wait_procs(them, 5)


class Nova(Browser):
    def __init__(self, exe, at):
        super().__init__(exe.stem, at)
        control = free()
        self.win = Window([str(exe), "--control", str(control), "--data", str(at / "data"), "--pretend"], at / "log.txt", {"NOVA_UNSEEN": str(at), "NOVA_PAGES_DOOR": str(self.port)}).find()
        self.does = Control(control)

    def do(self, line):
        said = self.does(line)
        assert said.get("ok"), f"{line}: {said}"

    def types(self, site):
        for line in ('click "#new-tab"', 'click "#new-page"', f'type "{site}"'): self.do(line); time.sleep(0.15)

    def enter(self): self.do("key Enter")


class Edge(Browser):
    def __init__(self, at):
        super().__init__("Edge", at)
        # On a desktop that nobody sees it would else believe that something lies over it, and draw nothing.
        self.win = Window([EDGE, f"--user-data-dir={at / 'data'}", f"--remote-debugging-port={self.port}", "--remote-allow-origins=*", "--no-first-run",
                           "--no-default-browser-check", "--use-mock-keychain", "--password-store=basic", "--disable-features=CalculateNativeWinOcclusion", "about:blank"], at / "log.txt").find()

    def types(self, site):
        urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{self.port}/json/new?about:blank", method="PUT")).read()
        time.sleep(0.5)
        # A press in the page and then one in the address, and all of that is chosen to be typed over.
        for x, y in ((700, 500), (600, 60)): self.win.press(x, y); time.sleep(0.25)
        for letter in site: user.PostMessageW(self.win.hwnd, 0x102, ord(letter), 1)
        time.sleep(0.15)

    def enter(self):
        user.PostMessageW(self.win.hwnd, 0x100, 0x0D, 0x1C0001)
        user.PostMessageW(self.win.hwnd, 0x101, 0x0D, 0xC01C0001)


def main():
    words = sys.argv[1:]
    exes = [pathlib.Path(it).resolve() for it in words if it.endswith(".exe")]
    rounds, first, again = int(next((it for it in words if it.isdigit()), 5)), "first" in words, "again" in words
    room = pathlib.Path(tempfile.mkdtemp(prefix="loads-", dir=os.environ.get("CARGO_TARGET_DIR")))
    who, all = [*exes, None], {}
    try:
        for turn in range(-again, rounds):
            for it in who[turn % len(who):] + who[:turn % len(who)]:
                for sites in ([[site] for site in SITES] if first else [SITES]):
                    at = room / str(who.index(it)) if again else pathlib.Path(tempfile.mkdtemp(dir=room))
                    at.mkdir(exist_ok=True)
                    b = Nova(it, at) if it else Edge(at)
                    user.SetWindowPos(b.win.hwnd, None, 0, 0, 1440, 900, 0x14)
                    try:
                        if not first: time.sleep(4)
                        for site in sites:
                            b.types(site)
                            time.sleep(0 if first else 0.5)
                            began = time.time() * 1000
                            b.enter()
                            got = b.times(site, began)
                            if not got: print(b.name, site, "did not come", flush=True); b.win.shot(room / "failed.png"); continue
                            if turn < 0: continue
                            row = {key: got["from"] + got[key] - began for key in KEYS if got.get(key) is not None}
                            all.setdefault((site, b.name), []).append(row)
                            print(f"{turn} {b.name:14} {site[8:34]:28}", *(f"{key} {row.get(key, -1):6.0f}" for key in KEYS), f" load {psutil.cpu_percent():.0f}%", got["title"][:30].encode("ascii", "replace").decode(), flush=True)
                    finally: b.ends()
    finally:
        print(f"\n{'middle, ms from Enter':46}" + "".join(f"{key:>8}" for key in KEYS))
        for (site, name), them in sorted(all.items()):
            print(f"{site[8:36]:30}{name:12}n{len(them):<3}" + "".join(f"{statistics.median(it[key] for it in them if key in it):8.0f}" for key in KEYS))
        for name in sorted({name for _, name in all}):
            them = [it for (_, its), rows in all.items() if its == name for it in rows]
            print(f"{'all of them':30}{name:12}n{len(them):<3}" + "".join(f"{statistics.median(it[key] for it in them if key in it):8.0f}" for key in KEYS))
        if not (room / "failed.png").exists(): shutil.rmtree(room, ignore_errors=True)


if __name__ == "__main__":
    main()
    sys.stdout.flush(); os._exit(0)
