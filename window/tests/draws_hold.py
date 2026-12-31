"""What the drawing of Nova holds on Windows, and what of it goes when nobody sees the window.

    python window/tests/draws_hold.py <nova-window.exe with --features measure> [another one] [--why]

It opens a real window on the screen, by turns at 1440 by 900 and at 2560 by 1440, with a folder of its own and an agent that only
pretends, and reads it a minute after the start, small for a minute, back, covered for a minute, and back. In MB of 1,000,000 bytes:

    reserved   what the program asked for (`private`), what the table of the owner counts
    card       what Windows says that the program holds of the graphics card, its own memory and the shared one (`GPU Process Memory`)
    shown      the pictures that Windows shows by turns (the swapchain): width x height x 4 bytes x 3. They lie in memory that the
               program shares with the system, so they are in none of the other numbers
    frame ...  what the kit counts of itself, by what holds it (`stats`)

Without a graphics card, as at GitHub, each picture of the kit lies in the program itself and so in `reserved`, and so does the
program of Windows that stands in for the card (`d3d10warp.dll`). With a card neither does: then they lie in `card` and in its driver.
`--why`: beside it Windows writes down who asked for memory and gave none back, by module and by the call (only where `xperf` is).
"""
import collections, csv, gzip, io, json, os, pathlib, shutil, subprocess, sys, tempfile, time

os.environ["NOVA_SEEN"] = "1"
import psutil

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from hidden import Control, Window, kernel, user, w
import ctypes

SIZES = [(1440, 900), (2560, 1440)]
FENCE = "```"
TABLE = []


def card(pid):
    """What of the graphics card is this program's, by what Windows counts."""
    said = subprocess.run(["typeperf", rf"\GPU Process Memory(pid_{pid}_*)\Dedicated Usage", rf"\GPU Process Memory(pid_{pid}_*)\Shared Usage", "-sc", "1"], capture_output=True, text=True).stdout
    rows = [it for it in csv.reader(io.StringIO(said)) if len(it) > 1]
    if len(rows) < 2: return None
    return sum(float(it) for it in rows[1][1:] if it.strip() and it.strip() != "-1") / 1e6


def reads(name, win, line, size):
    stats = line("stats")
    stats = stats.get("stats") or stats
    gpu = stats["gpu"]
    mb = lambda n: round((n or 0) / 1e6, 1)
    kinds = ("frames", "pool", "cache", "backdrops", "msaa", "frameData")
    row = {"reserved": mb(psutil.Process(win.pid).memory_info().private), "in RAM": mb(psutil.Process(win.pid).memory_info().rss), "card": card(win.pid)}
    row["shown"] = mb(size[0] * size[1] * 4 * 3)
    row |= {kind: mb(sum(gpu[who][kind] for who in ("root", "scratch", "shown", "hidden"))) for kind in kinds}
    row |= {"spare": mb(gpu["recycler"] + gpu["freeImages"]), "letters": mb(gpu["glyphs"]), "images": mb(gpu["images"]), "by the kit": mb(gpu["counted"]), "by the device": mb(gpu["allocated"])}
    row["the rest"] = round(row["reserved"] - row["by the kit"], 1)
    TABLE.append((size, name, row))
    print(f"\n{size[0]}x{size[1]} {name}: {row}")
    print("   ", {who: {k: mb(v) if k != "count" else v for k, v in gpu[who].items() if v} for who in ("root", "scratch", "shown", "hidden")})
    print("   ", [(it["px"], "seen" if it["onScreen"] else "hidden", mb(it["total"]), str(it["node"])[-60:]) for it in gpu["largest"][:6]], flush=True)


def covers():
    """A window over all others, as large as the screen."""
    words = "import tkinter; t = tkinter.Tk(); t.attributes('-fullscreen', True, '-topmost', True); t.configure(bg='gray'); t.mainloop()"
    return subprocess.Popen([sys.executable, "-c", words])


def once(exe, name, size, room, why):
    at = room / f"{name}-{size[0]}"
    (at / "local").mkdir(parents=True)
    # Its name is the one that people start it by.
    shutil.copy(exe, at / "Nova.exe")
    port = 7431 + len(TABLE)
    if why: subprocess.run(["wpr", "-start", "VirtualAllocation", "-filemode"], check=True)
    began = time.time()
    win = Window([str(at / "Nova.exe"), "--control", str(port), "--data", str(at / "data"), "--pretend"], at / "log.txt", {"LOCALAPPDATA": str(at / "local"), "STENCIL_LOG_DIR": str(at / "logs")}).find()
    try:
        time.sleep(2)
        # 0x400: also when it is larger than the screen.
        user.SetWindowPos(win.hwnd, None, 0, 0, *size, 0x400)
        line = Control(port)
        time.sleep(3)
        box = w.RECT(); user.GetClientRect(win.hwnd, ctypes.byref(box))
        size = (box.right, box.bottom)
        reads("just open", win, line, size)

        def do(*all_, rest=0.5):
            for it in all_:
                if not (said := line(it)).get("ok"): raise SystemExit(f"{it}: {said}")
                time.sleep(rest)

        for n in range(4):
            words = f"say **Part {n}** The till was read.\\n\\n{FENCE}rust\\nfn pays() -> u32 {{\\n    {n}\\n}}\\n{FENCE}\n"
            words += "say " + "\\n\\n".join(f"Part {it} of what was said here, with words enough to fill a line or two of the talk and to be read." for it in range(40))
            do('click "#new-tab"', 'click ".pane.on .talk .field"', "commit " + json.dumps(words), 'click ".pane.on .send"')
            time.sleep(2.5)
        for n in range(20):
            win.wheel(size[0] // 2, size[1] // 2, 120 if n < 12 else -120); time.sleep(0.1)
        do('click "#settings"', rest=2)
        do("key Escape", rest=1)
        time.sleep(max(0, began + 60 - time.time()))
        reads("in use, a minute", win, line, size)
        if why:
            etl = at / "asked.etl"
            subprocess.run(["wpr", "-stop", str(etl)], check=True, stdout=subprocess.DEVNULL)
            keeps(etl, win.pid, pathlib.Path(os.environ["STARTS_OUT"]) / f"draws-{name}-{size[0]}.txt.gz")
        time.sleep(30)
        reads("at rest", win, line, size)
        user.ShowWindow(win.hwnd, 6)
        time.sleep(8)
        reads("small, 8 seconds", win, line, size)
        time.sleep(60)
        reads("small, a minute", win, line, size)
        user.ShowWindow(win.hwnd, 9)
        time.sleep(3)
        reads("back", win, line, size)
        over = covers()
        try:
            time.sleep(65)
            reads("covered, a minute", win, line, size)
        finally: over.kill()
        time.sleep(3)
        reads("back again", win, line, size)
    finally:
        line = None
        win.end()
        for it in psutil.process_iter():
            try:
                if str(at) in it.exe(): it.kill()
            except psutil.Error: pass


def keeps(etl, pid, to):
    """Of all that Windows wrote down only what this program did, for who reads it later."""
    all_ = etl.with_suffix(".txt")
    # The names of what is ours lie beside the program that was built, those of the system come from its maker.
    here = pathlib.Path(__file__).resolve().parents[1] / "target/release"
    names = {**os.environ, "_NT_SYMBOL_PATH": rf"{here};srv*{etl.parent / 'names'}*https://msdl.microsoft.com/download/symbols", "_NT_SYMCACHE_PATH": str(etl.parent / "cache")}
    it = subprocess.run(["xperf", "-i", str(etl), "-o", str(all_), "-symbols", "-a", "dumper"], env=names, capture_output=True, text=True)
    if it.returncode: print("no names:", it.stderr[-600:]); subprocess.run(["xperf", "-i", str(etl), "-o", str(all_), "-a", "dumper"], check=True, capture_output=True)
    who, threads, inside = f"({pid})".replace(" ", ""), set(), False
    with open(all_, encoding="utf-8", errors="replace") as read, gzip.open(to, "wt", encoding="utf-8") as out:
        head = True
        for it in read:
            if head:
                out.write(it)
                if it.startswith("EndHeader"): head = False
                continue
            kind = it.split(",", 1)[0].strip()
            if kind == "Stack":
                if inside: out.write(it)
                continue
            inside = who in it.replace(" ", "") and kind in ("VirtualAlloc", "VirtualFree", "I-Start", "I-DCStart", "I-DCEnd", "I-End")
            if inside: out.write(it)
    return asked(to)


# Whoever only passes on what another one asked for.
PASSES = {"ntoskrnl.exe", "ntdll.dll", "kernel32.dll", "kernelbase.dll", "ucrtbase.dll", "msvcrt.dll", "unknown"}


def asked(file):
    """In MB by module, page by page: who asked for what is still there at the end, by module, and by the call of Nova and of Windows that led to it."""
    done, now, pages = [], None, {}
    with gzip.open(file, "rt", errors="replace") as read:
        for line in read:
            part = [it.strip() for it in line.split(",", 5)]
            if part[0] in ("VirtualAlloc", "VirtualFree") and part[1].isdigit():
                now = (part[0], int(part[1]), int(part[3], 16) >> 12, int(part[4], 16) + 4095 >> 12, part[5], [])
                done.append(now)
            elif part[0] == "Stack" and now and part[1] == str(now[1]): now[5].append(part[5].strip())
            elif part[0] != "Stack": now = None
    module = lambda it: it.split("!")[0].strip('"').lower()
    begins, marks, first = done[0][1], [5, 10, 20, 30, 45], []
    for _, _, _, _, _, stack in done: first.append(next((module(it) for it in stack if module(it) not in PASSES), "not said"))
    def tells(when):
        by = collections.Counter(first[it] for it in pages.values())
        print(f"    asked, {when}: {len(pages) * 4096 / 1e6:.1f}", {name: round(n * 4096 / 1e6, 1) for name, n in by.most_common(8)})
        return {name: n * 4096 / 1e6 for name, n in by.items()}
    for n, (kind, at, a, b, how, _) in enumerate(done):
        while marks and at - begins > marks[0] * 1e6: tells(f"{marks.pop(0)} s")
        for page in range(a, b):
            if kind == "VirtualFree": pages.pop(page, None)
            elif "COMMIT" in how: pages.setdefault(page, n)
    whose = tells("at the end")
    for whom in ("d3d10warp.dll", "dxgmms2.sys", "nova.exe"):
        calls = collections.Counter()
        for n in pages.values():
            if first[n] != whom: continue
            stack = [it for it in done[n][5] if module(it) not in PASSES]
            at = next((i for i, it in enumerate(stack) if module(it) == "nova.exe"), None)
            ours = [it.split("!", 1)[1] for it in stack if module(it) == "nova.exe" and "alloc" not in it.lower()][:9]
            calls[(stack[at - 1] if at else "", " < ".join(it[:90] for it in ours))] += 1
        print(f"  -- {whom}, by the call")
        for (theirs, ours), n in calls.most_common(12): print(f"     {n * 4096 / 1e6:6.1f}  {theirs}  <  {ours}")
    sys.stdout.flush()
    return whose


def main(exes, why):
    room = pathlib.Path(tempfile.mkdtemp(prefix="draws-"))
    os.environ.setdefault("STARTS_OUT", str(room))
    if os.environ.get("GITHUB_ACTIONS"): subprocess.run(["powershell", "-NoProfile", "-Command", "Set-DisplayResolution -Width 1920 -Height 1080 -Force"], capture_output=True)
    names = ["this", "before"][:len(exes)]
    for size in SIZES:
        for exe, name in zip(exes, names):
            print(f"\n==== {name}")
            once(exe.resolve(), name, size, room, why)
    print("\n" + "\n".join(f"{size[0]}x{size[1]}  {name:20}" + "  ".join(f"{key} {is_}" for key, is_ in row.items()) for size, name, row in TABLE))
    pathlib.Path(os.environ["STARTS_OUT"], "draws.json").write_text(json.dumps(TABLE))


if __name__ == "__main__":
    main([pathlib.Path(it) for it in sys.argv[1:] if not it.startswith("--")], "--why" in sys.argv)
