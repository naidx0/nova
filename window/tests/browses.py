"""A day in Nova's browser, as a person has it: the real window on a Mac, where nobody sees it (`unseen.m`), and sites of this
computer alone. One line for each thing one does in every browser: it works, or what happens instead.

    python3 window/tests/browses.py <nova-window, built with --features harness> [part ...] [--shots folder]

The parts run at the same time, each with a Nova of its own. Exit code: how many things do not work.
"""
import contextlib, http.server, json, os, pathlib, plistlib, re, shutil, signal, socket, sqlite3, ssl, subprocess, sys, tempfile, threading, time
from urllib.parse import parse_qs, urlparse

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import unseen
from unseen import until

CODES = {c: n for n, c in enumerate("asdfhgzxcv§bqweryt123465=97-80]ou[ip\rlj'k;\\,/nm.\t `")}
CODES |= {"up": 126, "down": 125, "left": 123, "right": 124, "escape": 53, "delete": 51}
STYLE = "<!doctype html><meta charset=utf-8><style>body{margin:0;font:18px/28px Georgia;background:#fff;color:#222}p,h1{margin:20px}input,select,button{font:18px Georgia;height:36px;margin:10px 20px;display:block}</style>"
PDF = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 300]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF"
DOT = bytes.fromhex("89504e470d0a1a0a0000000d4948445200000001000000010802000000907753de0000000c4944415408d763f8cfc000000301010018dd8db00000000049454e44ae426082")


class Site(http.server.BaseHTTPRequestHandler):
    """What there is on the web. `got`: what was asked for, with the name of whoever is signed in."""
    protocol_version = "HTTP/1.1"
    got, sent = [], []

    def do_GET(self):
        at, body = urlparse(self.path), self.rfile.read(int(self.headers.get("Content-Length") or 0))
        who = next((it[4:] for it in (self.headers.get("Cookie") or "").split("; ") if it.startswith("who=")), "nobody")
        Site.got.append((at.path, who))
        if body: Site.sent.append(body)
        more, kind, code = [], "text/html", 200
        host = f"http://127.0.0.1:{self.server.server_port}"
        if at.path == "/hand":
            says = f"""<title>Hand</title><p id=words>Salted butter on bread</p><button id=b onclick="this.textContent=++n" ondblclick="d.textContent='twice'">0</button>
              <p id=d>once</p><p><a id=link href=/other>Another page</a> <a id=blank href=/other target=_blank>In its own</a></p><img id=pic src=/dot.png style="width:120px;height:80px;margin:20px">
              <div style="height:3000px"></div><script>let n=0</script>"""
        elif at.path == "/other": says = "<title>Other</title><h1>The other page</h1><a id=back href=/hand>To the hand</a>"
        elif at.path == "/dot.png": says, kind = DOT, "image/png"
        elif at.path == "/fields":
            says = """<title>Fields</title><form id=f method=post action=/took enctype=multipart/form-data><input id=text name=text><select id=list name=list><option>One<option>Two<option>Three</select>
              <input id=date type=date name=date><input id=colour type=color name=colour value=#336699><input id=file type=file name=file><button id=send>Send</button></form>
              <div id=place style="margin:20px;height:90px;background:#ddd" ondragover="event.preventDefault()" ondrop="event.preventDefault();this.textContent=event.dataTransfer.files[0]?.name">Drop here</div>"""
        elif at.path == "/took": says = "<title>Took</title><h1>Thank you</h1>"
        elif at.path == "/mail":
            says = f"""<title>Mail of {who}</title><h1 id=who>{who}</h1><button id=in onclick="w=open('{host}/door?to='+encodeURIComponent(origin),'door','width=400,height=500')">Sign in with Door</button>
              <p id=heard>nothing</p><script>addEventListener('message',e=>{{heard.textContent=e.data;fetch('/in?as='+e.data).then(()=>location.reload())}})</script>"""
        elif at.path == "/door":
            to = parse_qs(at.query)["to"][0]
            says = f"<title>Door</title><h1>Who are you?</h1><button id=ada onclick=\"opener.postMessage('ada','{to}');window.close()\">I am Ada</button>"
        elif at.path == "/in": says, more = "in", [("Set-Cookie", f"who={parse_qs(at.query)['as'][0]}; Path=/; HttpOnly")]
        elif at.path == "/long": says = "<title>Long</title>" + "".join(f"<p>Line {n} has bread</p>" if n % 20 == 0 else f"<p>Line {n}</p>" for n in range(100))
        elif at.path == "/paper.pdf": says, kind = PDF, "application/pdf"
        elif at.path == "/files": says = "<title>Files</title><p><a id=good href=/numbers.csv>Numbers</a></p><p><a id=broken href=/film.zip>Film</a></p>"
        elif at.path == "/numbers.csv": says, kind, more = "1,2\n", "text/csv", [("Content-Disposition", "attachment; filename=numbers.csv")]
        elif at.path == "/film.zip":
            self.send_response(200); self.send_header("Content-Type", "application/zip"); self.send_header("Content-Length", "900000"); self.end_headers()
            self.wfile.write(b"x" * 90000); self.wfile.flush(); time.sleep(0.6)
            self.connection.shutdown(socket.SHUT_RDWR); self.close_connection = True
            return
        elif at.path == "/film":
            says = """<title>Film</title><video id=v style="width:400px;height:220px;background:#000"></video><button id=fill onclick="v.requestFullscreen().then(()=>o.textContent='large',e=>o.textContent=''+e)">Whole screen</button><p id=o>small</p>
              <script>document.onfullscreenchange=()=>{if(!document.fullscreenElement)o.textContent='small'}</script>"""
        elif at.path == "/calls":
            says = """<title>Calls</title><button id=call onclick="navigator.mediaDevices.getUserMedia({audio:true}).then(()=>o.textContent='yes',e=>o.textContent=e.name)">Call</button><p id=o>silent</p>"""
        elif at.path == "/never": time.sleep(40); return
        else: code, says = 404, "nothing here"
        says = says if isinstance(says, bytes) else (STYLE + says if kind == "text/html" else says).encode()
        self.send_response(code)
        for name, value in [("Content-Type", kind), ("Content-Length", str(len(says))), ("Cache-Control", "no-store"), *more]: self.send_header(name, value)
        self.end_headers()
        self.wfile.write(says)

    do_POST = do_GET
    def log_message(self, *_): pass
    def handle(self):
        with contextlib.suppress(OSError, ssl.SSLError): super().handle()


def serves(tls=None):
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    server.daemon_threads = True
    server.handle_error = lambda *_: None
    if tls: server.socket = tls.wrap_socket(server.socket, server_side=True, do_handshake_on_connect=False)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server.server_port


class Wrong(Exception):
    """What happens instead."""


def must(so, instead):
    if not so: raise Wrong(instead() if callable(instead) else instead)
    return so


class Nova(unseen.Nova):
    """The window, and a hand on what is in it."""

    def __init__(self, exe, home, **more):
        self.home = home
        env = {"HOME": str(home), "CFFIXED_USER_HOME": str(home), "NOVA_UNSEEN_ASKS": "1"}
        super().__init__(exe, data=home / "data", **env, **more)
        until(lambda: "fine" in self.text(".model"), 20)

    def said(self, word, *ask, most=6):
        """The next `word` that the window says, after it was told `ask`."""
        its = re.compile(rf"^{word} ?(.*)$", re.M)
        before = len(its.findall(self.log()))
        if ask: self.tells(*ask)
        got = until(lambda: its.findall(self.log())[before:], most)
        with contextlib.suppress(ValueError): return json.loads(got[0])[0] if got else None
        return got[0]

    def tells(self, *words, rest=0.0):
        self.pipe.write((" ".join(map(str, words)) + "\n").encode())
        time.sleep(rest)

    def js(self, ask): return self.said("JS", "js", ask)
    def sees(self, ask, is_, most=6): return until(lambda: self.js(ask) == is_, most)

    def spot(self, what):
        """The middle of a thing of the page, in the window."""
        x, y, *_ = self.box(".pane.on .page-lies")
        it = self.js(f"(r=>[r.x+r.width/2,r.y+r.height/2])(document.querySelector('{what}').getBoundingClientRect())")
        must(isinstance(it, list), f"the page has no {what}: {it}")
        return x + it[0], y + it[1]

    def mouse(self, what, x, y, clicks=1, *held): self.tells("mouse", what, x, y, clicks, *held, rest=0.03)

    def presses(self, what, *held, times=1, button=""):
        x, y = self.spot(what) if isinstance(what, str) else what
        self.mouse("move", x, y)
        for n in range(times):
            self.mouse(button + "down", x, y, n + 1, *held)
            self.mouse(button + "up", x, y, n + 1, *held)
        time.sleep(0.25)

    def key(self, name, *held, rest=0.12): self.tells("press", name if len(name) == 1 and name.isalnum() else "x", CODES[name], *held, rest=rest)

    def writes(self, words):
        # What makes letters of keys answers only the program that is really in front. So the field gets them as that hands them on.
        for c in words: self.tells("types", c, rest=0.02)
        time.sleep(0.2)

    def tabs(self): return len(self.all(".tab"))
    def address(self): return self.text(".pane.on .page-address")

    def opens(self, address, waits=True):
        """In a tab of its own, as one does it."""
        self.do('click "#new-tab"', rest=0.25)
        self.do('click "#new-page"', rest=0.25)
        self.do("type " + json.dumps(address), "key Enter", rest=0.2)
        if waits:
            path = urlparse(address).path or "/"
            must(until(lambda: self.has(".pane.on .page-lies") and self.js("location.pathname") == path and self.js("document.readyState") == "complete", 12), f"{path} does not open: {self.text('.page-trouble')[:200]}")
        self.tells("front page", rest=0.35)

    def goes(self, address):
        self.do('click ".pane.on .page-address"', rest=0.2)
        self.do("type " + json.dumps(address), "key Enter", rest=0.2)

    def kills(self):
        """As when the program breaks off, and its engine with it."""
        self.run.kill(); self.run.wait()
        unseen.ends(self.data)
        self.took()
        time.sleep(0.5)


class Part:
    def __init__(self, exe, name, shots):
        self.name, self.shots = name, shots
        self.home = pathlib.Path(tempfile.mkdtemp(prefix=f"nova-browses-{name}-", dir="/private/tmp"))
        # The system gives an ear only to a program that says what for.
        self.exe = self.home / "Nova.app/Contents/MacOS/Nova"; self.exe.parent.mkdir(parents=True)
        subprocess.run(["cp", "-c", exe, self.exe], check=True)
        (self.home / "Nova.app/Contents/Info.plist").write_bytes(plistlib.dumps({"CFBundleIdentifier": "test.nova.browses", "CFBundleExecutable": "Nova", "NSMicrophoneUsageDescription": "Calls"}))
        self.plain, self.red, self.n = serves(), 0, None
        self.at = f"http://127.0.0.1:{self.plain}"

    def starts(self, **more):
        self.n = Nova(self.exe, self.home, **more)
        return self.n

    def does(self, words, how):
        """One thing a person does."""
        try: how(); print(f"works  {words}", flush=True)
        except (Wrong, KeyError, IndexError, TypeError, SystemExit) as why:
            self.red += 1
            print(f"NOT    {words}: {type(why).__name__ + ' ' if not isinstance(why, Wrong) else ''}{str(why)[:400]}", flush=True)
            self.shot("not-" + re.sub(r"\W+", "-", words)[:40])
            with contextlib.suppress(Exception): self.n.do("key Escape", "key Escape", rest=0.1)

    def shot(self, name):
        if self.shots:
            self.shots.mkdir(parents=True, exist_ok=True)
            with contextlib.suppress(Exception): self.n.shot(self.shots / f"{self.name}-{name}.png")

    def ends(self):
        if self.n: self.n.end()
        shutil.rmtree(self.home, ignore_errors=True)


def hand(p):
    n = p.starts(); n.opens(p.at + "/hand")

    def once(): n.presses("#b"); must(n.sees("b.textContent", "1"), lambda: f"it counts {n.js('b.textContent')}")
    def twice(): n.presses("#b", times=2); must(n.sees("d.textContent", "twice"), "the page hears no second press")
    p.does("press", once)
    p.does("press twice", twice)

    def words():
        n.tells("board clear")
        x, y = n.spot("#words"); n.presses((n.box(".pane.on .page-lies")[0] + 45, y), times=2)
        marked = n.js("''+getSelection()").strip()
        must(marked, "a double press marks no word")
        n.key("c", "cmd", rest=0.3)
        must(n.said("BOARD", "board")["text"].strip() == marked, "Cmd+C copies nothing")
    p.does("a word marked with a double press, and copied", words)

    def drags():
        n.js("getSelection().removeAllRanges(),1")
        x, y = n.spot("#words"); left = n.box(".pane.on .page-lies")[0] + 22
        n.mouse("down", left, y)
        for step in range(1, 9): n.mouse("drag", left + step * 30, y)
        n.mouse("up", left + 240, y); time.sleep(0.2)
        must("Salted butter" in n.js("''+getSelection()"), lambda: f"marked: {n.js(chr(39) * 2 + '+getSelection()')!r}")
    p.does("words marked by drawing over them", drags)

    def back():
        """Each of these begins on the page, however the one before it ended."""
        if n.js("location.pathname") != "/hand" or n.js("scrollY"): n.opens(p.at + "/hand")
        # An address that is open already is gone to and not opened twice.
        n.js(f"link.href=blank.href='/other?{time.time()}',1")

    def menu(what, wants, chosen=None):
        back()
        n.js("getSelection().removeAllRanges(),1")
        if chosen: n.tells("next menu", chosen)
        x, y = n.spot(what); before = len(re.findall("^MENU", n.log(), re.M))
        n.mouse("rdown", x, y); n.mouse("rup", x, y)
        got = until(lambda: re.findall(r"^MENU (.*)$", n.log(), re.M)[before:], 5)
        must(got, "no menu comes")
        lines = json.loads(got[0])[0]
        must(all(any(it in line for line in lines) for it in wants), f"the menu has {lines}")
        time.sleep(0.4)
        return lines
    p.does("the menu over a link: open in a new tab", lambda: menu("#link", ["Open Link in New Tab"]))
    def from_menu():
        before, line = n.tabs(), next(it for it in menu("#link", ["Open Link in New"]) if "Open Link in New" in it)
        menu("#link", [], line)
        must(until(lambda: n.tabs() == before + 1, 4), f"\"{line}\" opens no tab")
        must(n.js("location.pathname") == "/hand", "it takes the page from me")
    p.does("a link opened in a new tab from the menu", from_menu)
    def link():
        n.tells("board clear"); menu("#link", ["Copy Link"], "Copy Link")
        must("/other" in n.said("BOARD", "board")["text"], lambda: f"copied: {n.said('BOARD', 'board')}")
    p.does("a link copied from the menu", link)
    def picture():
        lines = menu("#pic", ["Image"])
        save = must(next((it for it in lines if "Save Image" in it or it.startswith("Download Image")), None), f"no line to save it: {lines}")
        menu("#pic", [], save)
        must(until(lambda: [it for folder in ("data/downloads", "Downloads") for it in (p.home / folder).glob("*") if it.name[0] != "."], 5), f"\"{save}\" saves nothing")
    p.does("a picture saved from the menu", picture)

    def new_tab(*held, button="", to_front=False):
        def it():
            back(); before = n.tabs(); n.presses("#link", *held, button=button)
            must(until(lambda: n.tabs() == before + 1, 4), f"{n.tabs() - before} new tabs, and the page is at {n.js('location.pathname')}")
            time.sleep(0.4)
            must((n.js("location.pathname") == "/other") == to_front, "the wrong one is in front")
            if to_front: n.do("key Cmd+w", rest=0.4)
        return it
    p.does("Cmd and a press on a link: a tab behind", new_tab("cmd"))
    p.does("the middle button on a link: a tab behind", new_tab(button="m"))
    p.does("Cmd, Shift and a press: a tab in front", new_tab("cmd", "shift", to_front=True))
    def own():
        back(); before = n.tabs(); n.presses("#blank"); must(until(lambda: n.tabs() == before + 1, 4), "it opens no tab"); time.sleep(0.5)
        must(n.sees("location.pathname", "/other"), "it is not in front"); n.do("key Cmd+w", rest=0.4)
    p.does("a link that wants a window of its own: a tab in front", own)

    def wheel():
        back(); x, y = n.spot("#words"); n.tells("wheel", x, y + 200, -300, rest=0.5)
        must(n.js("scrollY") > 100, "the page stays")
    p.does("the wheel", wheel)
    def fingers():
        back(); n.js("scrollTo(0,0),1"); x, y = n.box(".pane.on .page-lies")[:2]
        n.steps("fingers", x + 300, y + 300, -20, 30); time.sleep(0.4)
        must(n.js("scrollY") > 300, lambda: f"the page is at {n.js('scrollY')}")
    p.does("two fingers", fingers)
    def pinch():
        x, y = n.box(".pane.on .page-lies")[:2]
        n.steps("pinch", x + 300, y + 300, 6, 20); time.sleep(0.6)
        must(float(n.js("visualViewport.scale")) > 1.2, lambda: f"its scale is {n.js('visualViewport.scale')}")
        n.steps("pinch", x + 300, y + 300, -20, 20); time.sleep(0.6)
    p.does("two fingers that part make it larger", pinch)
    def swipe():
        back(); n.js("scrollTo(0,0),1"); n.presses("#link"); must(n.sees("location.pathname", "/other"), "the link does not lead on")
        time.sleep(0.6); x, y = n.box(".pane.on .page-lies")[:2]
        n.steps("swipe", x + 200, y + 300, 40, 25)
        must(n.sees("location.pathname", "/hand", 5), "two fingers to the right do not go back")
        time.sleep(0.6); n.steps("swipe", x + 700, y + 300, -40, 25)
        must(n.sees("location.pathname", "/other", 5), "two fingers to the left do not go forward")
    p.does("swipe back and forward", swipe)


def fields(p):
    n = p.starts(); n.opens(p.at + "/fields")
    paper = p.home / "bread.txt"; paper.write_text("bread")

    def types(): n.presses("#text"); n.writes("Hello ada"); must(n.sees("text.value", "Hello ada"), lambda: f"it has {n.js('text.value')!r}")
    p.does("type into a field", types)
    def chooses():
        n.tells("next menu Two"); n.presses("#list")
        must(n.sees("list.value", "Two"), lambda: f"it has {n.js('list.value')}, and {re.findall('^MENU.*', n.log(), re.M)[-1:]}")
    p.does("choose from a list", chooses)
    def picks():
        x, y = n.spot("#date"); wide = n.js("date.getBoundingClientRect().width"); before = n.log().count("POPS")
        n.presses((x + wide / 2 - 14, y)); must(until(lambda: n.log().count("POPS") > before, 3), "no calendar comes")
        n.presses((x + wide / 2 - 14, y))
    p.does("the calendar of a date field", picks)
    def date():
        # Its first part, whichever that is where this Mac is at home.
        x, y = n.box(".pane.on .page-lies")[:2]; at = n.js("(r=>[r.x+14,r.y+r.height/2])(date.getBoundingClientRect())")
        for parts in (("2026", "12", "24"), ("12", "24", "2026"), ("24", "12", "2026")):
            n.js("date.value='',date.blur(),1"); n.presses((x + at[0], y + at[1]))
            for part in parts:
                for it in part: n.key(it)
                n.key("right")
            if n.js("date.value") == "2026-12-24": return
        raise Wrong(f"it has {n.js('date.value')!r}")
    p.does("type a date", date)
    def colour():
        before = n.log().count("POPS") + n.log().count("WINDOW")
        n.presses("#colour"); must(until(lambda: n.log().count("POPS") + n.log().count("WINDOW") > before, 4), "nothing comes to choose a colour with")
    p.does("choose a colour", colour)
    def file():
        n.tells("next file", paper); n.presses("#file")
        must(n.sees("file.files[0]?.name", "bread.txt"), lambda: f"the page has no file; {re.findall('^CHOOSES.*', n.log(), re.M)}")
    p.does("choose a file", file)
    def drops():
        x, y = n.spot("#place"); got = n.said("DROPPED", "drop", x, y, paper)
        must(n.sees("place.textContent", "bread.txt", 3), f"the page does not get it: {got}")
    p.does("drop a file on the page", drops)
    def on_field():
        n.js("file.value='',1"); x, y = n.spot("#file"); n.said("DROPPED", "drop", x, y, paper)
        must(n.sees("file.files[0]?.name", "bread.txt", 3), "the field does not get it")
    p.does("drop a file on the field for one", on_field)
    def sends():
        n.presses("#send"); must(n.sees("location.pathname", "/took"), "the form does not go")
        must(any(b"Hello ada" in it and b"Two" in it and b"bread.txt" in it for it in Site.sent), "not all of it came")
    p.does("send the form with all of it", sends)
    def leaves():
        n.goes(p.at + "/fields"); n.sees("location.pathname", "/fields"); time.sleep(0.4)
        n.presses("#text"); n.writes("half a word"); n.goes(p.at + "/other"); n.sees("location.pathname", "/other")
        n.do('click ".pane.on [title=Back]"', rest=0.8)
        must(n.sees("text.value", "half a word", 4), lambda: f"back there the field has {n.js('text.value')!r}")
        n.do('click ".pane.on [title=Forward]"', rest=0.6); must(n.sees("location.pathname", "/other"), "forward does not go")
    p.does("back to a page with typed words, and forward", leaves)


def signs(p):
    n = p.starts(); n.opens(p.at + "/mail")
    is_ada = lambda: n.sees("who.textContent", "ada", 6)
    def window():
        before = n.tabs(); n.presses("#in")
        must(until(lambda: n.tabs() == before + 1, 5), "no window comes"); must(n.sees("document.title", "Door"), "it does not show the door")
        p.shot("door"); time.sleep(0.3); n.presses("#ada")
        must(until(lambda: n.tabs() == before, 5), "it does not close itself"); must(is_ada(), lambda: f"the page has {n.js('who.textContent')}, heard {n.js('heard.textContent')}")
    p.does("a sign-in that opens a window, answers the page and closes itself", window)
    def everywhere(): n.opens(p.at + "/mail"); must(is_ada(), "another tab does not know me")
    p.does("signed in in another tab", everywhere)
    def side():
        n.do('click "#new-tab"', rest=0.3); n.do('click ".pane.on .field"', 'type "say Hello"', "key Enter", rest=1)
        n.do("key Cmd+Shift+b", rest=0.5); p.shot("side")
        beside(n, p.at + "/mail"); must(n.sees("who.textContent", "ada", 8), lambda: f"in the side I am {n.js('who.textContent')}")
    p.does("signed in in the side of a talk", side)
    def second():
        windows = lambda: set(re.findall(r"^WINDOW (\d+)", n.log(), re.M))
        n.opens(p.at + "/mail"); must(is_ada(), "the tab to be moved does not know me"); had = windows()
        n.do('click ".pane.on button[aria-label=More]"', rest=0.5)
        x, y, w, h = must([it for it in n.all("[role=menuitem]") if "Move to its own window" in json.dumps(it)], "no line for a window")[0]["rect"]
        n.do(f"click {x + w / 2} {y + h / 2}", rest=0.1); must(until(lambda: windows() - had, 10), "no second window"); time.sleep(1)
        asked = len(Site.got); n.js("location.reload()")
        must(until(lambda: ("/mail", "ada") in Site.got[asked:], 8), lambda: f"asked from the second window I am {Site.got[asked:]}")
        n.do("target main", rest=0.2)
    p.does("signed in in a second window", second)
    def again(): n.end(); q = p.starts(); q.opens(p.at + "/mail"); must(q.sees("who.textContent", "ada", 6), "after closing Nova I am nobody")
    p.does("signed in after Nova was closed", again)
    def crash():
        p.n.kills(); q = p.starts(); q.opens(p.at + "/mail"); must(q.sees("who.textContent", "ada", 6), "after a crash I am nobody")
    p.does("signed in after a crash", crash)
    def newer():
        p.n.end(); other = p.home / "Newer/Contents/MacOS/Nova"; other.parent.mkdir(parents=True); shutil.copy(p.exe, other)
        p.exe = other; q = p.starts(); q.opens(p.at + "/mail"); must(q.sees("who.textContent", "ada", 6), "in another build I am nobody")
    p.does("signed in after Nova was replaced by another build", newer)


def beside(n, address):
    """A page in the side of the talk that is in front, by its plus."""
    n.do('click ".pane.on [id^=more-]"', rest=0.3)
    lines = n.all(".mi"); says = lambda it: str(it.get("text"))
    page = [it for it in lines if "A page beside it" in says(it)] or [it for it in lines if "New session beside" in says(it)]
    line = must(next(iter(page), None), lambda: f"no line for a page: {[says(it) for it in lines]}")
    x, y, w, h = line["rect"]; n.do(f"click {x + w / 2} {y + h / 2}", rest=0.3)
    n.do("type " + json.dumps(address), "key Enter", rest=1.2)
    n.tells("front page", rest=0.3)


def goes(p):
    n = p.starts(); n.opens(p.at + "/long")
    def finds():
        n.key("f", "cmd", rest=0.4); n.do('type "bread"', rest=0.8)
        must("1 of 5" in n.text(".page-finds *"), lambda: f"it says {n.text('.page-count')[:200]}")
        n.do("key Enter", rest=0.4); must("2 of 5" in n.text(".page-finds *"), "Enter does not go on"); n.do("key Escape", rest=0.3)
    p.does("find words in the page", finds)
    def zooms():
        wide = n.js("innerWidth"); n.key("=", "cmd", rest=0.5); must(n.js("innerWidth") < wide, "Cmd+plus does nothing")
        n.opens(p.at + "/hand"); must(n.js("innerWidth") < wide, "the same site in another tab has its first size again")
        n.key("0", "cmd", rest=0.4); must(n.js("innerWidth") == wide, "Cmd+0 does nothing")
        n.opens(f"http://localhost:{p.plain}/hand"); must(n.js("innerWidth") == wide, "another site has it too")
    p.does("a size that is kept for each site", zooms)
    def prints(): n.key("p", "cmd", rest=0.8); must("PRINTS" in n.log(), "the system is not asked")
    p.does("print", prints)
    folder = p.home / "data/downloads"
    def saves():
        n.key("s", "cmd", rest=1.2); must(list(folder.glob("hand*")), lambda: f"in the folder are {[it.name for it in folder.glob('*')]}")
    p.does("save the page", saves)
    def paper():
        n.opens(p.at + "/paper.pdf", waits=False); time.sleep(2); p.shot("paper")
        must(n.has(".pane.on .page-lies") and not n.has(".page-trouble"), lambda: n.text(".page-trouble")[:200]); n.do("key Escape", rest=0.2)
    p.does("a PDF", paper)
    def file():
        n.opens(p.at + "/files"); n.presses("#good"); must(until(lambda: (folder / "numbers.csv").exists(), 5), "it does not come")
        must("numbers.csv" in n.text(".page-load"), "nothing says so"); time.sleep(0.3); n.presses("#good")
        must(until(lambda: (folder / "numbers (2).csv").exists(), 5), lambda: f"the second one: {[it.name for it in folder.glob('*')]}")
    p.does("a file that comes down, twice", file)
    def broken():
        n.presses("#broken"); must(until(lambda: "stopped" in n.text(".page-load"), 8), lambda: f"it says {n.text('.page-load *')[:300]}")
        must(not (folder / "film.zip").exists(), "half a film lies in the folder")
        must("Try again" in n.text(".page-load button"), "there is no way to get it again")
    p.does("a file that breaks off", broken)
    def film():
        n.opens(p.at + "/film"); before = n.log().count("FILLS"); n.presses("#fill")
        must(until(lambda: n.log().count("FILLS") > before, 5), lambda: f"the screen is not asked for, the page has {n.js('o.textContent')}")
        must(n.sees("o.textContent", "large"), lambda: f"the page has {n.js('o.textContent')}")
        n.tells("js", "document.exitFullscreen(),1"); must(until(lambda: "EMPTIES" in n.log(), 5), "it does not come back")
        must(n.sees("o.textContent", "small"), "the page thinks it is large still"); time.sleep(0.5)
        must(n.js("innerWidth") > 300, "it does not lie in its pane again")
    p.does("a film in the whole screen, and back", film)
    def calls():
        n.opens(p.at + "/calls"); n.presses("#call")
        asked = until(lambda: "icrophone" in "".join(re.findall("^SAYS.*", n.log(), re.M)) or n.has(".page-wish"), 5)
        must(asked, lambda: f"nobody is asked, and the page hears {n.js('o.textContent')}")
    p.does("a site that wants the microphone asks", calls)
    def never():
        n.opens(p.at + "/never", waits=False); time.sleep(1); must(n.has('.pane.on [title="Stop"]'), "nothing says that it still loads")
        n.do('click ".pane.on [title=Stop]"', rest=0.4); must(n.has('.pane.on [title="Reload"]'), "it cannot be stopped")
    p.does("a site that does not answer: it says so and can be stopped", never)
    def shut():
        # A number that nobody has now. Of the small ones the engine keeps away by itself.
        with socket.socket() as it: it.bind(("127.0.0.1", 0)); nobody = it.getsockname()[1]
        n.goes(f"http://127.0.0.1:{nobody}/"); must(until(lambda: "does not answer" in n.text(".page-trouble *"), 6), lambda: n.text(".page-trouble *")[:200])
    p.does("a site that is not there", shut)
    def proof():
        made = subprocess.run(["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=elsewhere.test", "-keyout", p.home / "key", "-out", p.home / "cert"], capture_output=True)
        must(made.returncode == 0, "no certificate could be made")
        tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); tls.load_cert_chain(p.home / "cert", p.home / "key")
        n.goes(f"https://localhost:{serves(tls)}/other")
        must(until(lambda: "cannot prove who it is" in n.text(".page-trouble *"), 8), lambda: n.text(".page-trouble *")[:200]); p.shot("proof")
        must("anyway" in n.text(".page-trouble button"), "my own server at home cannot be opened at all")
        n.do('click ".page-trouble [data-does=anyway]"'); must(n.sees("location.pathname", "/other"), "and the press does nothing")
    p.does("a site with a bad certificate", proof)


def places(p):
    n = p.starts(); n.opens(p.at + "/hand")
    counts = lambda: n.js("b.textContent")
    def works(where):
        before = int(counts()); n.presses("#b"); must(n.sees("b.textContent", str(before + 1)), f"{where} it takes no press")
    p.does("a page in a tab", lambda: works("in a tab"))
    def menu():
        n.do('click ".pane.on [id^=more-]"', rest=0.5); x, y, w, h = n.box(".pop"); before = counts(); n.presses((x + w / 2, y + 3))
        must(counts() == before, "a press on the menu goes to the page"); p.shot("menu")
        n.do("key Escape", rest=0.4); works("after a menu")
    p.does("a page behind a menu, and after it", menu)
    def split():
        beside(n, p.at + "/other"); p.shot("split")
        must(len([it for it in n.all(".page-lies") if it["rect"][2] > 0]) == 2, "there are not two pages side by side")
    p.does("a page in a split", split)
    def side():
        n.do('click "#new-tab"', rest=0.3); n.do('click ".pane.on .field"', 'type "say Hello"', "key Enter", rest=1)
        beside(n, p.at + "/hand"); must(n.sees("location.pathname", "/hand"), "no page comes"); works("in the side"); p.shot("side")
    p.does("a page in the side of a talk", side)
    def gives():
        n.opens(p.at + "/hand"); n.js("getSelection().selectAllChildren(words),1"); time.sleep(0.3)
        n.key("a", "cmd", "shift", rest=0.8); p.shot("given")
        must("> Salted butter on bread" in n.text(".pane.on .field"), lambda: f"the box has {n.text('.pane.on .field')[:200]!r}")
    p.does("marked words into the box of an agent by a key", gives)
    def shut():
        n.opens(p.at + "/other"); before = n.tabs(); n.key("w", "cmd", rest=0.5); must(n.tabs() == before - 1, "Cmd+W closes nothing")
        n.key("t", "cmd", "shift", rest=0.8); must(n.tabs() == before and n.sees("location.pathname", "/other"), "Cmd+Shift+T brings nothing back")
    p.does("closed, and opened again", shut)
    def again():
        time.sleep(2.5)
        # One with nothing in it does not come back.
        tabs = n.tabs() - 1; n.end(); q = p.starts(); time.sleep(1.5); q.tells("front page", rest=0.3)
        must(q.tabs() == tabs, f"{q.tabs()} tabs of {tabs}"); must(q.sees("location.pathname", "/other", 8), lambda: f"in front is {q.js('location.pathname')}"); p.shot("again")
    p.does("the same tabs after a restart", again)


PARTS = {it.__name__: it for it in (hand, fields, signs, goes, places)}


def one(exe, name, shots):
    p = Part(exe, name, shots)
    try: PARTS[name](p)
    except (Exception, SystemExit) as why:
        p.red += 1; print(f"NOT    the part {name} came to its end: {type(why).__name__} {str(why)[-1500:]}", flush=True)
    finally: p.ends()
    return p.red


if __name__ == "__main__":
    words = sys.argv[1:]
    shots = pathlib.Path(words.pop(words.index("--shots") + 1)).resolve() if "--shots" in words else None
    exe, *names = [it for it in words if it != "--shots"]
    exe, names = pathlib.Path(exe).resolve(), names or list(PARTS)
    if len(names) == 1: sys.exit(min(one(exe, names[0], shots), 99))
    began = time.time()
    more = ["--shots", str(shots)] if shots else []
    runs = [(it, subprocess.Popen([sys.executable, __file__, str(exe), it, *more], stdout=subprocess.PIPE, text=True)) for it in names]
    said = ""
    for name, it in runs:
        its = it.communicate()[0]; said += its
        print(f"{name}\n{its}", flush=True)
    print(f"{len(re.findall('^works', said, re.M))} work, {len(re.findall('^NOT', said, re.M))} do not, {time.time() - began:.0f} s")
    sys.exit(min(len(re.findall("^NOT", said, re.M)), 99))
