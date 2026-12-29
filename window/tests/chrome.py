"""A tab of Chrome lent to an agent, in the real window with the real engine, on a desktop that nobody sees.

    python tests/chrome.py <nova-window, built with --features harness> <folder for the pictures>

On a Mac all of it has a home folder of its own in there, whose path has to be short. It also runs behind a locked screen, and
then has no pictures. The two presses that copy are left out there, because they would reach the person's clipboard.

The browser is the one that Playwright brings for tests, without a window and on a profile of its own in that folder. It finds
Nova by a name of this walk under Software/Chromium. The person's own Chrome, its profile and its settings are never touched:
the walk looks at the end that nothing was written there. The site is on this computer, the agent only pretends. Exit code 0
when all is as it should.
"""
import http.server, json, os, pathlib, queue, re, shutil, socket, subprocess, sys, threading, time, base64
from urllib.parse import parse_qs, urlparse

sys.path.insert(0, str(pathlib.Path(__file__).parent))
MAC = sys.platform == "darwin"
if MAC:
    import unseen
    unseen.awake = lambda: None
    os.environ["NOVA_UNSEEN_LOCKED"] = "draws"
else:
    import msvcrt, winreg
    from hidden import Control, Window

EXE, OUT = str(pathlib.Path(sys.argv[1]).resolve()), pathlib.Path(sys.argv[2]).resolve()
DATA, NAME = OUT / "data", f"work.nova.walk{os.getpid()}"
HOME = OUT / "home"
TESTS, PERSONS = (HOME / f"Library/Application Support/{it}/NativeMessagingHosts" if MAC else rf"Software\{it}\NativeMessagingHosts" for it in ("Chromium", "Google/Chrome" if MAC else r"Google\Chrome"))
LEND = "Lend this tab to Nova"
bad, booked, beats = [], [], []


def ok(is_so, words):
    print("  ok  " if is_so else "  BAD ", words, flush=True)
    if not is_so: bad.append(words)


def until(so, most=12.0):
    end = time.time() + most
    while time.time() < end:
        if got := so(): return got
        time.sleep(0.02)
    return so()


def told(where):
    """What is written there, name by name."""
    if MAC: return {it.stem: it.read_text() for it in where.glob("*.json")}
    try: at = winreg.OpenKey(winreg.HKEY_CURRENT_USER, where)
    except FileNotFoundError: return {}
    names = [winreg.EnumKey(at, n) for n in range(winreg.QueryInfoKey(at)[0])]
    return {name: winreg.QueryValue(at, name) for name in names}


PAGE = """<!doctype html><meta charset=utf-8><title>TITLE</title><style>body{margin:48px;font:15px/22px system-ui;color:#222;background:#fafafa}
label{display:block;margin:12px 0}input{display:block;width:260px;height:32px}button{height:36px;padding:0 20px}</style><h1>TITLE</h1>BODY"""
FORM = """<form action=/booked><label>How many of you <input name=many></label><label>Name <input name=name></label>
<label>Password <input name=word type=password value=swordfish></label><button>Book</button></form>
<script>document.querySelector('[name=many]').addEventListener('input',e=>fetch('/beat?'+e.target.value))</script>"""


class Site(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        at = urlparse(self.path)
        if at.path == "/beat": beats.append(at.query)
        if at.path == "/booked": booked.append(parse_qs(at.query))
        title, body = {"/booked": ("Booked", "<p>Your number is 4711</p>"), "/other": ("Other", FORM)}.get(at.path, ("Harbour Table", FORM))
        self.send_response(200); self.send_header("Content-Type", "text/html"); self.end_headers()
        self.wfile.write(PAGE.replace("TITLE", title).replace("BODY", body).encode())

    def log_message(self, *_): pass


class Browser:
    """Held by its strings through a pipe: it opens tabs and presses the button of the extension as a person would."""

    def __init__(self, extension):
        at = pathlib.Path.home() / "Library/Caches/ms-playwright" if MAC else pathlib.Path(os.environ["LOCALAPPDATA"], "ms-playwright")
        inside = "chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing" if MAC else "chrome-win64/chrome.exe"
        all_ = [(int(p.name.split("-")[1]), p / inside) for p in at.glob("chromium-*")]
        exe = max((it for it in all_ if it[1].exists()), default=None)
        if not exe: raise SystemExit("NOT RUN: `npx playwright install chromium` brings the browser of this walk")
        reads, self.to = os.pipe(); self.back, writes = os.pipe()
        words = [str(exe[1]), "--headless=new", "--use-mock-keychain", "--password-store=basic", "--no-first-run", "--no-default-browser-check",
                 "--disable-background-networking", "--disable-sync", "--remote-debugging-pipe", "--enable-unsafe-extension-debugging",
                 f"--user-data-dir={TESTS.parent if MAC else OUT / 'profile'}", "about:blank"]
        if MAC:
            # There it reads its strings at 3 and answers at 4.
            words, more = ["/bin/sh", "-c", f'exec "$0" "$@" 3<&{reads} 4>&{writes}', *words], {"pass_fds": (reads, writes)}
        else:
            ends = [msvcrt.get_osfhandle(it) for it in (reads, writes)]
            for end in ends: os.set_handle_inheritable(end, True)
            si = subprocess.STARTUPINFO(); si.lpAttributeList = {"handle_list": ends}
            words, more = [*words, "--remote-debugging-io-pipes=" + ",".join(map(str, ends))], {"startupinfo": si}
        self.run = subprocess.Popen(words, **more, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env={**os.environ, "NOVA_CHROME_FOLDER": str(DATA)})
        os.close(reads); os.close(writes)
        self.said, self.calls, self.tabs = queue.Queue(), 0, {}
        threading.Thread(target=self.listen, daemon=True).start()
        self.extension = self.call("Extensions.loadUnpacked", path=str(extension))["id"]
        # A press in the first moment after it was loaded is lost.
        assert until(lambda: self.worker("chrome.action.onClicked.hasListeners()") is True), "the extension did not start"

    def listen(self):
        rest = b""
        try:
            while some := os.read(self.back, 1 << 16):
                *words, rest = (rest + some).split(b"\0")
                for word in words: self.said.put(json.loads(word))
        except OSError: pass

    def call(self, method, session=None, **params):
        self.calls += 1
        word = {"id": self.calls, "method": method, "params": params, **({"sessionId": session} if session else {})}
        os.write(self.to, json.dumps(word).encode() + b"\0")
        while True:
            said = self.said.get(timeout=20)
            if said.get("id") == self.calls:
                if "error" in said: raise RuntimeError(f"{method}: {said['error']}")
                return said["result"]

    def targets(self, kind): return self.call("Target.getTargets", filter=[{"type": kind}])["targetInfos"]

    def in_(self, target, method, **params):
        session = self.call("Target.attachToTarget", targetId=target, flatten=True)["sessionId"]
        try: return self.call(method, session, **params)
        finally: self.call("Target.detachFromTarget", sessionId=session)

    def asks(self, target, words): return self.in_(target, "Runtime.evaluate", expression=words, returnByValue=True, awaitPromise=True)["result"].get("value")

    def worker(self, words):
        ours = [it for it in self.targets("service_worker") if self.extension in it["url"]]
        return self.asks(ours[0]["targetId"], words) if ours else None

    def open(self, url):
        before = {it["targetId"] for it in self.targets("tab")}
        tab = self.call("Target.createTarget", url=url)["targetId"]
        self.tabs[tab] = next(it["targetId"] for it in self.targets("tab") if it["targetId"] not in before)
        assert until(lambda: self.asks(tab, "location.href + document.readyState") == url + "complete"), url
        return tab

    def press(self, tab): self.call("Extensions.triggerAction", id=self.extension, targetId=self.tabs[tab])
    def button(self): return self.worker("chrome.action.getTitle({})")
    def close(self, tab): self.call("Target.closeTarget", targetId=tab)

    def shot(self, tab, name): (OUT / f"{name}.png").write_bytes(base64.b64decode(self.in_(tab, "Page.captureScreenshot")["data"]))

    def end(self):
        try: self.call("Browser.close")
        except Exception: pass
        try: self.run.wait(5)
        except subprocess.TimeoutExpired: self.run.kill()


class Nova:
    def __init__(self):
        env = {"NOVA_CHROME": NAME, "NOVA_WINDOWS": "nothing of the person"}
        if MAC:
            self.win = unseen.Nova(EXE, data=DATA, HOME=str(HOME), **env)
            self.does = self.win.does
        else:
            free = socket.socket(); free.bind(("127.0.0.1", 0)); port = free.getsockname()[1]; free.close()
            self.win = Window([EXE, "--control", str(port), "--data", str(DATA), "--pretend"], OUT / "log.txt", {**env, "NOVA_UNSEEN": str(OUT)}).find()
            self.does = Control(port)
        self.do("resize 1280 800")
        # What is asked for and not there is not there: else every look at something would see the whole window.
        assert self.has("#new-tab") and not self.has("#nothing-of-the-kind") and not self.box("#nothing-of-the-kind")

    def end(self): self.win.end()

    def do(self, *lines, rest=0.25):
        for line in lines:
            said = self.does(line)
            if not said.get("ok"): ok(False, f"{line}: {said}")
        time.sleep(rest)

    def text(self, what): return json.dumps(self.does(f"tree {what}"), ensure_ascii=False)
    def has(self, what): return self.does(f"tree {what}").get("count", 0) > 0
    def line(self, *words): return all(it in self.text(".tab-line") for it in words)
    def shot(self, name): MAC or self.win.shot(OUT / f"{name}.png")

    def box(self, what):
        # Without the marks a `#` begins a remark, and it would tell of the whole window.
        said = str(self.does(f'boxes "{what}"').get("layout", ""))
        first = next((it for it in said.splitlines() if it and not it.startswith(" ")), "")
        found = re.findall(r"(-?[\d.]+),(-?[\d.]+) ([\d.]+)×([\d.]+)", first)
        return tuple(map(float, found[-1])) if found else None

    def press(self, what):
        """As a pointer does it: it comes, and goes down and up."""
        if not until(lambda: self.box(what), 5): return ok(False, f"nothing to press: {what}")
        x, y, w, h = self.box(what)
        self.do(f"move {x + w / 2:.0f} {y + h / 2:.0f}", f"click {x + w / 2:.0f} {y + h / 2:.0f}")

    def by_key(self, what):
        """Tab goes there from the box, however far it is, and Enter presses it."""
        for back in ["shift+Tab", "Tab"]:
            self.do('click ".talk .field"' if self.has(".lend-sheet") is False else "wait 1", rest=0)
            for _ in range(12):
                self.do(f"key {back}", rest=0.03)
                if self.has(f"{what}:focus"): return self.do("key Enter")
        ok(False, f"no key goes to {what}")

    def heard(self):
        log = DATA / "pretend.log"
        return log.read_text(errors="replace") if log.exists() else ""

    def told(self): return [it for it in self.heard().splitlines() if it.startswith("tool ")]
    def tell(self, words): self.do('click ".talk .field"', "type " + json.dumps(words), "key Enter")
    def runs(self, program, page="Harbour Table"):
        # What is said while it works goes into the turn it is at, and is no order of its own.
        until(lambda: '"title": "Stop"' not in self.text(".send"))
        self.tell("tool run " + json.dumps({"page": page, "program": program}))
    def free(self): return until(lambda: self.line("May use", "Stop lending"))


ENDLESS = "for (let n = 0; ; n++) type('How many of you', '' + n)"


def sets_it_up(n):
    n.do('click "#new-tab"', 'type "say Hello"', "key Enter")
    ok(until(lambda: "Hello" in n.text(".answer")), "an agent is there")
    n.press(".pane.on [id^=plus-]")
    items = [k for k in range(1, 15) if "Lend a " in n.text(f".mi:nth-child({k})")]
    n.press(f".mi:nth-child({items[0]})"); time.sleep(0.4)
    ok("Chrome needs a small extension" in n.text(".lend-tab"), "the sheet says that a tab of Chrome can be lent, and what that needs")
    ok(NAME not in told(TESTS), "nothing is told to any browser before one asks for it"); n.shot("1-sheet")
    n.press("#lend-tab")
    ok(until(lambda: NAME in told(TESTS)), "one press tells the browser which program it may start")
    folder = DATA / "chrome/extension"
    ok(sorted(it.name for it in folder.iterdir()) == ["lend.js", "manifest.json", "nova.png"], "and makes the folder to load")
    ok(n.has(".lend-steps li:nth-child(3)") and str(folder) in n.text(".lend-folder").replace("\\\\", "\\"), "three steps say the rest, with that folder"); n.shot("2-steps")
    if MAC: return folder
    n.press("#copy-folder"); ok("Copied." in n.text(".note"), "its place can be copied, by pointer"); ok(until(lambda: not n.has(".note")), "and the word about it goes")
    n.by_key("#copy-folder"); ok("Copied." in n.text(".note"), "and by key")
    return folder


def works(n, b, site):
    other, tab = b.open(site + "/other"), b.open(site + "/table")
    start = time.perf_counter(); b.press(tab)
    ok(until(lambda: n.line("May use Harbour Table")), f"one press on Nova's button in the browser lends the tab, {1000 * (time.perf_counter() - start):.0f} ms")
    ok(until(lambda: not n.has(".lend-sheet"), 1), "the sheet has done its work and goes"); ok(not n.has(".lent-pane"), "and no pane opens")
    ok("take it back" in b.button(), "the button there says that Nova may use it"); n.shot("3-lent")
    n.runs("type('How many of you', '2'); type('Name', 'Ada'); pause(2.5); press('Book'); return read()")
    ok(until(lambda: n.line("Works on Harbour Table", "Take back")), "while its agent works there the line says so"); time.sleep(1)
    n.shot("4-works"); b.shot(tab, "4-works-in-the-browser")
    ok(until(lambda: "4711" in "".join(n.told())), "the agent fills in the form and reads what came")
    ok(booked == [{"many": ["2"], "name": ["Ada"], "word": ["swordfish"]}], f"it was sent once, with what it typed: {booked}")
    ok(b.asks(other, "document.querySelector('[name=name]').value") == "", "the tab beside it is as it was")
    ok(n.free() and until(lambda: n.line("May use Booked")), "after its turn it is free, and has its new name")
    n.runs("goto('" + site + "/table'); return read()", "Booked")
    ok(until(lambda: "How many" in "".join(n.told()[-1:])) and "swordfish" not in n.heard(), "it never reads a password"); n.free()

    def takes(how, does):
        beats.clear(); heard = len(n.told()); n.runs(ENDLESS)
        if not until(lambda: len(beats) > 3): return ok(False, f"{how}: it does not type")
        does()
        ok(until(lambda: any("the person took the page" in it for it in n.told()[heard:]), 6), f"{how} takes it, and the agent hears it")
        last = len(beats); time.sleep(0.6); ok(len(beats) == last, "nothing more is done there"); n.free()
    takes("Take back, by pointer", lambda: n.press("[id^=take-]"))
    takes("Take back, by key", lambda: n.by_key("[id^=take-]"))
    takes("Escape", lambda: n.do("key Escape"))

    n.runs("yourTurn('Sign in there, then I go on.')")
    ok(until(lambda: "Sign in there" in n.text(".question")), "what only I can do is asked in the talk")
    ok(until(lambda: n.line("You have Harbour Table") and not n.has(".tab-does")), "and the line has no second button for it"); time.sleep(0.4); n.shot("5-my-turn")
    n.press(".question .pill"); ok(until(lambda: "I am done on the page" in n.heard()), "Let it go on gives it back, and the agent hears it"); n.free()
    return tab


def ends(n, b, tab, site):
    heard = len(n.told()); beats.clear(); n.runs(ENDLESS); until(lambda: len(beats) > 3)
    b.press(tab)
    ok(until(lambda: not n.has(".tab-line")), "a second press on the button in the browser ends it, also in the middle")
    ok(until(lambda: any("does not lend this tab any more" in it for it in n.told()[heard:])), "and the agent hears it")
    ok(until(lambda: b.button() == LEND), "the button is as at first")
    time.sleep(0.5)
    for how, does in [("Stop lending, by pointer,", lambda: n.press("[id^=stop-lending-]")), ("Stop lending, by key,", lambda: n.by_key("[id^=stop-lending-]"))]:
        b.press(tab); ok(n.free(), "it is lent again"); does()
        ok(until(lambda: not n.has(".tab-line") and b.button() == LEND), f"{how} ends it here and there"); time.sleep(0.3)
    b.press(tab); n.free(); b.close(tab)
    ok(until(lambda: not n.has(".tab-line")), "closing the tab ends it")
    n.do('click "#new-tab"', 'click "#new-terminal"', rest=1)
    tab = b.open(site + "/table"); b.press(tab)
    ok(until(lambda: "Open the talk" in n.text(".note")) and until(lambda: b.button() == LEND), "with a terminal in front it goes to nobody, and Nova says why"); n.shot("6-nobody")
    n.do(f"key {'cmd' if MAC else 'ctrl'}+w", 'click ".session .what"'); b.press(tab)
    ok(n.free(), "it is lent once more"); n.end()
    ok(until(lambda: b.button() == LEND), "when Nova closes, nothing is lent any more")
    b.press(tab); ok(until(lambda: b.button().startswith("Nova is not open")), "and the button says that Nova is not open")
    return tab


def walk():
    if OUT.exists(): shutil.rmtree(OUT, onexc=lambda does, path, _: (os.chmod(path, 0o700), does(path)))
    (HOME if MAC else OUT).mkdir(parents=True)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site); threading.Thread(target=server.serve_forever, daemon=True).start()
    site, before, n, b = f"http://127.0.0.1:{server.server_port}", told(PERSONS), None, None
    try:
        n = Nova(); b = Browser(sets_it_up(n))
        tab = ends(n, b, works(n, b, site), site)
        n = Nova(); until(lambda: n.has(".session")); n.do('click ".session .what"', rest=1); b.press(tab)
        ok(n.free(), "the next time it opens, a browser that knows Nova needs no more setting up"); n.shot("7-next-time")
        n.runs("type('Name', 'Tea992'); return read()")
        ok(until(lambda: b.asks(tab, "document.querySelector('[name=name]').value") == "Tea992"),
           "the next agent can write on the tab that was already open before Nova started")
    finally:
        if b: b.end()
        if n: n.end()
        if MAC: unseen.ends(HOME); (TESTS / f"{NAME}.json").unlink(missing_ok=True)
        else: forgets()
    ok(told(PERSONS) == before, f"what the person's own Chrome was told is as before, {len(before)} names"); ok(NAME not in told(TESTS), "and the browsers of tests have forgotten this walk")


def forgets():
    winreg.DeleteKey(winreg.HKEY_CURRENT_USER, rf"{TESTS}\{NAME}") if NAME in told(TESTS) else None
    what = f"Get-CimInstance Win32_Process | ? {{ $_.ProcessId -ne $PID -and $_.Name -in 'nova-window.exe','chrome.exe' -and $_.CommandLine -and $_.CommandLine.Contains('{OUT}') }} | % {{ Stop-Process -Id $_.ProcessId -Force }}"
    subprocess.run(["powershell", "-NoProfile", "-c", what])


start = time.time()
try: walk()
except Exception as why: ok(False, f"{type(why).__name__}: {why}")
print(f"  {time.time() - start:.0f} s", flush=True)
if MAC and unseen.tooks: bad.append("the keyboard")
print("all as it should" if not bad else f"{len(bad)} BAD", flush=True)
os._exit(bool(bad))
