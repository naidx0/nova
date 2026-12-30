"""The plan on the phone page, in a still copy without a computer behind it: checks what a press does, and draws it.

    python crates/nova-road/tests/plans/phone.py [folder for pictures] ["words to break" "what they become"]

It needs Chrome, and shows no window. The page is the one of `crates/nova-road/web`; `phone.mjs` gives it made-up plans.
The two words are for a control: they are changed in the copy of `plan.mjs`, and the check has to say NO.
"""
import functools, html, http.server, json, os, pathlib, re, shutil, subprocess, sys, tempfile, threading

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[3]
CHROMES = ["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
           "C:/Program Files/Google/Chrome/Application/chrome.exe", shutil.which("google-chrome") or ""]
CHROME = next(it for it in CHROMES if it and os.path.exists(it))
FRAMES = """<!doctype html><meta name="color-scheme" content="light dark"><style>body{margin:0;display:flex;gap:12px;background:#777}
iframe{border:0;height:844px}</style><body><script>for (const it of location.search.slice(1).split(",")) {
const f = document.createElement("iframe"), [w, ...r] = it.split("~"); f.style.width = w + "px"
f.src = "index.html?" + r.join("&"); document.body.append(f)}</script>"""


class Quiet(http.server.SimpleHTTPRequestHandler):
    extensions_map = {**http.server.SimpleHTTPRequestHandler.extensions_map, ".mjs": "text/javascript"}

    def log_message(self, *_):
        pass


def copy(to, change):
    for it in (ROOT / "crates/nova-road/web").iterdir():
        shutil.copy(it, to / it.name)
    shutil.copy(HERE / "phone.mjs", to / "phone.mjs")
    shutil.copy(ROOT / "assets/fonts/Geist.woff2", to / "Geist.woff2")
    (to / "icons").mkdir()
    # Its signs come together as `phone.py` of the crate puts them.
    style = (to / "style.css").read_text(encoding="utf-8")
    for name in set(re.findall(r"url\(icons/([a-z0-9.-]+\.svg)\)", style)):
        kit = "material" if name.endswith("-sharp.svg") else "carbon"
        drawings = [ROOT / it / name for it in ["window/icons/own", "assets/icons", f"window/icons/{kit}"]]
        shutil.copy(next(it for it in drawings if it.is_file()), to / "icons" / name)
    drawn = [(ROOT / "docs/ideas" / it).read_text(encoding="utf-8") for it in ["third/mark.js", "third/icons.js"]]
    own = ROOT / "window/icons/own"
    who = [it.read_text(encoding="utf-8").strip() for it in [own / "cell.svg", *sorted((own / "who").iterdir())]]
    inks = re.findall(r"--helper-\d: (#\w+)", (ROOT / "window/src/tokens.css").read_text(encoding="utf-8"))
    drawn.append(f"const CELL = {json.dumps(who[0])}, WHO = {json.dumps(who[1:])}, INKS = {json.dumps(inks)}")
    (to / "dots.mjs").write_text("\n".join(drawn) + "\nexport {CELL, ICONS, INKS, WHO, mark}\n", encoding="utf-8")
    page = (to / "index.html").read_text(encoding="utf-8").replace('src="client.mjs"', 'src="phone.mjs"')
    (to / "index.html").write_text(page, encoding="utf-8")
    (to / "frames.html").write_text(FRAMES, encoding="utf-8")
    if change:
        draw = (to / "plan.mjs").read_text(encoding="utf-8")
        assert draw.count(change[0]) == 1, "these words do not stand there once"
        (to / "plan.mjs").write_text(draw.replace(*change), encoding="utf-8")


def chrome(address, *more):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as own:
        args = ["--headless=new", "--disable-gpu", "--hide-scrollbars", "--no-first-run", f"--user-data-dir={own}",
                "--use-mock-keychain", "--password-store=basic", "--virtual-time-budget=2500", *more, address]
        return subprocess.run([CHROME, *args], capture_output=True, timeout=60).stdout.decode("utf-8", "replace")


with tempfile.TemporaryDirectory() as folder:
    copy(pathlib.Path(folder), sys.argv[2:4])
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Quiet, directory=folder))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    site = f"http://127.0.0.1:{server.server_port}"
    page = chrome(f"{site}/index.html?plan=goes&check", "--dump-dom", "--window-size=500,844")
    said = re.search(r'<pre id="said">(.*?)</pre>', page, re.S)
    said = html.unescape(said[1]) if said else "FAILED: the page did not come to its end"
    print(said)
    if len(sys.argv) == 2:
        for look, prefers in [("dark", 0), ("light", 1)]:
            for name, wide, frames in [
                ("plan", 1194, "390~plan=before,390~plan=before~open,390~plan=goes~open"),
                ("settled", 724, "390~away=,320~away=With Opening hours for all shops, also those abroad".replace("shops,", "shops")),
                ("aside", 724, "390~again,320~away=~again"),
                ("gone", 1194, "390~gone~list,390~gone,390~gone~crew"),
                ("more", 1124, "390~plan=goes~open~end,320~plan=unkind~open,390~plan=own~open~reach=Away"),
            ]:
                chrome(f"{site}/frames.html?{frames}", f"--window-size={wide},844", "--force-device-scale-factor=1.5",
                       f"--blink-settings=preferredColorScheme={prefers}", *(["--force-dark-mode"] if look == "dark" else []),
                       f"--screenshot={pathlib.Path(sys.argv[1]).resolve()}/phone-{name}-{look}.png")
    server.shutdown()
sys.exit("ALL GOOD" not in said)
