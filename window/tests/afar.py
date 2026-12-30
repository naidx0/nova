"""Nova as somebody sees it over Remote Desktop: pictures a second that arrive, bytes a second, and a key to its picture there.

    python window/tests/starts.py --afar <nova-window.exe> [the one before it]

It makes a user of its own on this computer, lets a free client (FreeRDP) sign in as that one from the same computer, and runs itself in
that session, where it starts Nova with the pretend agent and works in it. What arrives is read from the client. It runs only on a
computer of GitHub that is thrown away: it makes a user and opens Remote Desktop, which nobody wants at home.
"""
import json, os, pathlib, re, secrets, shutil, statistics, subprocess, sys, time

WHO, WIDE, HIGH = "novaafar", 1600, 1000
MSYS = pathlib.Path(r"C:\msys64")


def does(*words, may=False, **more):
    it = subprocess.run([str(w) for w in words], capture_output=True, text=True, errors="replace", stdin=subprocess.DEVNULL, **more)
    if it.returncode and not may: raise SystemExit(f"{words[0]}: {it.returncode}\n{it.stdout[-1500:]}\n{it.stderr[-1500:]}")
    return it.stdout + it.stderr


# ---- in the session that is seen from elsewhere

def works(room):
    """Starts each Nova, works in it, and writes down what went on when."""
    os.environ["NOVA_SEEN"] = "1"
    import hidden
    from PIL import ImageGrab
    tells = lambda **it: (room / "told.txt").open("a", encoding="utf-8").write(json.dumps(it) + "\n")
    exes = sorted(room.glob("*/Nova.exe"))
    for n, exe in enumerate(exes):
        name, at = exe.parent.name.split("-", 1)[1], exe.parent
        env = {"LOCALAPPDATA": str(at / "local"), "NOVA_UNSEEN": str(at / "unseen"), "STENCIL_LOG_DIR": str(at / "logs")}
        for it in ("local", "unseen"): (at / it).mkdir()
        win = hidden.Window([str(exe), "--control", str(7411 + n), "--data", str(at / "data"), "--pretend"], at / "log.txt", env).find()
        time.sleep(4)
        hidden.user.SetWindowPos(win.hwnd, None, 0, 0, WIDE, HIGH, 0)
        line = hidden.Control(7411 + n)

        def do(*all_):
            for it in all_:
                if not (said := line(it)).get("ok"): raise SystemExit(f"{it}: {said}")
                time.sleep(0.6)

        def begins(words): do('click "#new-tab"', 'click ".pane.on .talk .field"', "commit " + json.dumps(words), 'click ".pane.on .send"')

        def phase(what, long, each=None):
            time.sleep(2)
            began, n = time.time(), 0
            while time.time() < began + long:
                if each: each(n)
                n += 1
                time.sleep(0.2)
            tells(who=name, what=what, began=began, ended=time.time())
            ImageGrab.grab().save(room / "out" / f"{name}-{what.replace(' ', '-')}.png")

        def types(what):
            for n in range(40):
                time.sleep(0.31 + n % 7 / 90)
                tells(who=name, what=what, key=time.time())
                hidden.user.PostMessageW(win.hwnd, 0x102, ord("nova "[n % 5]), 1)
            time.sleep(1)

        wheel = lambda n: win.wheel(WIDE // 2, HIGH // 2, 120 if n // 12 % 2 == 0 else -120)
        begins("say " + "\\n\\n".join(f"Part {n} of what was said here, with words enough to fill a line or two of the talk and to be read." for n in range(60)))
        phase("at rest", 10)
        do('click ".pane.on .talk .field"')
        types("a key at rest")
        phase("a wheel", 10, wheel)
        begins("stream 14")
        phase("an answer streams", 10)
        time.sleep(4)
        for _ in range(4): begins("sleep 600000")
        begins("sleep 600000")
        phase("five at work", 10)
        do('click ".pane.on .talk .field"')
        types("a key while five work")
        begins("stream 14")
        phase("five at work and an answer", 10)
        time.sleep(4)
        line = None
        win.end()
        does("taskkill", "/f", "/im", "Nova.exe", may=True)
        time.sleep(2)
    # What the client wrote last stays in its hands until more comes.
    for _ in range(40): does("cmd", "/c", "echo", may=True); ImageGrab.grab()
    tells(over=True)


# ---- on the side that looks

def seen(log):
    """When each picture came. The client says it of each part, and those of one picture come together."""
    today = time.strftime("%Y-%m-%d")
    parts = []
    for line in log.read_text(errors="replace").splitlines():
        m = re.match(r"\[(\d\d):(\d\d):(\d\d):(\d{3})\].*(?:logSurfaceCommand|EndFrame|end_frame)", line)
        if m: parts.append(time.mktime(time.strptime(f"{today} {m[1]}:{m[2]}:{m[3]}", "%Y-%m-%d %H:%M:%S")) + int(m[4]) / 1000)
    pictures = [at for n, at in enumerate(parts) if not n or at - parts[n - 1] > 0.008]
    return pictures, len(parts)


def main(exes):
    if os.environ.get("GITHUB_ACTIONS") != "true": raise SystemExit("only on a computer that is thrown away")
    import psutil
    out = pathlib.Path(os.environ["STARTS_OUT"])
    out.mkdir(exist_ok=True)
    room = pathlib.Path(os.environ["RUNNER_TEMP"]) / "afar"
    (room / "out").mkdir(parents=True)
    # The one before goes first, and then this one.
    for n, (exe, name) in enumerate(reversed(list(zip(exes, ("this", "before"))))):
        (room / f"{n}-{name}").mkdir()
        shutil.copy(exe, room / f"{n}-{name}" / "Nova.exe")
    does(MSYS / "usr/bin/bash.exe", "-lc", "pacman -Sy --noconfirm --needed mingw-w64-ucrt-x86_64-freerdp", timeout=900)
    word = secrets.token_urlsafe(18) + "aA1!"
    print(f"::add-mask::{word}", flush=True)
    does("net", "user", WHO, word, "/add", "/y")
    does("net", "localgroup", "Remote Desktop Users", WHO, "/add")
    does("reg", "add", r"HKLM\SYSTEM\CurrentControlSet\Control\Terminal Server", "/v", "fDenyTSConnections", "/t", "REG_DWORD", "/d", "0", "/f")
    does("net", "start", "TermService", may=True)
    here = pathlib.Path(__file__).resolve()
    does("icacls", room, "/grant", f"{WHO}:(OI)(CI)F", "/T", "/Q")
    does("icacls", here.parents[2], "/grant", f"{WHO}:(OI)(CI)RX", "/T", "/Q", "/C", may=True)
    log, exe = out / "client.txt", MSYS / "ucrt64/bin/wfreerdp.exe"
    env = {**os.environ, "WLOG_LEVEL": "INFO", "WLOG_FILTER": "com.freerdp.channels.rdpgfx.client:TRACE", "PATH": f"{exe.parent};{os.environ['PATH']}"}
    words = [str(exe), "/v:127.0.0.1", f"/u:{WHO}", f"/p:{word}", f"/size:{WIDE}x{HIGH}", "/cert:ignore", "/gfx", "/network:lan"]
    with open(log, "wb") as to:
        client = subprocess.Popen(words, stdin=subprocess.DEVNULL, stdout=to, stderr=subprocess.STDOUT, env=env)
    for _ in range(60):
        if re.search(rf"{WHO}\s+\d+\s+Active", said := does("query", "session", may=True)): break
        time.sleep(1)
    else: raise SystemExit(f"nobody signed in\n{said}\n{log.read_text(errors='replace')[-2500:]}")
    time.sleep(20)
    print(said, flush=True)
    task = room / "works.cmd"
    task.write_text(f'@echo off\nset STARTS_OUT={room / "out"}\ncd /d "{room}"\n"{sys.executable}" -B "{here}" "{room}" > "{room / "works.txt"}" 2>&1\n')
    asks = (f"$a = New-ScheduledTaskAction -Execute 'cmd.exe' -Argument '/c \"{task}\"'; "
            f"$p = New-ScheduledTaskPrincipal -UserId '{WHO}' -LogonType Interactive; "
            "Register-ScheduledTask -TaskName afar -Action $a -Principal $p | Out-Null; Start-ScheduledTask -TaskName afar")
    does("powershell", "-NoProfile", "-Command", asks)
    told, run, held, end = room / "told.txt", psutil.Process(client.pid), [], time.time() + 600
    over = lambda: told.exists() and '"over"' in told.read_text(encoding="utf-8")
    while time.time() < end and client.poll() is None and not over():
        io = run.io_counters()
        held.append((time.time(), io.read_bytes + io.other_bytes))
        time.sleep(0.05)
    time.sleep(2)
    client.kill()
    client.wait()
    does("net", "user", WHO, "/delete", may=True)
    for it in (room / "out").iterdir(): shutil.copy(it, out)
    print((room / "works.txt").read_text(errors="replace")[-3000:] if (room / "works.txt").exists() else "it never began", flush=True)
    if not told.exists(): raise SystemExit("nothing was told")
    pictures, parts = seen(log)
    print(f"{len(pictures)} pictures of {parts} parts, {held[-1][1] / 1e6:.1f} MB")
    at = lambda when: next((n for t, n in held if t >= when), held[-1][1])
    keys = {}
    print(f"\n{'':10}{'':30}{'pictures/s':>12}{'KB/s':>10}{'longest gap ms':>16}")
    for it in map(json.loads, told.read_text(encoding="utf-8").splitlines()):
        if "key" in it:
            after = next((t for t in pictures if t >= it["key"]), None)
            if after: keys.setdefault((it["who"], it["what"]), []).append((after - it["key"]) * 1000)
        elif "began" in it:
            long, those = it["ended"] - it["began"], [t for t in pictures if it["began"] <= t < it["ended"]]
            gaps = [b - a for a, b in zip(those, those[1:])] or [0]
            print(f"{it['who']:10}{it['what']:30}{len(those) / long:12.1f}{(at(it['ended']) - at(it['began'])) / long / 1000:10.1f}{max(gaps) * 1000:16.0f}")
    for (who, what), them in keys.items():
        them.sort()
        print(f"{who:10}{what:30}middle {statistics.median(them):.0f} ms, 19 of 20 within {them[int(len(them) * .95)]:.0f}, n {len(them)}")
    if not over(): raise SystemExit("it did not come to its end")


if __name__ == "__main__": works(pathlib.Path(sys.argv[1]))
