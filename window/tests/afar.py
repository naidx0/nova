"""Nova as somebody sees it over Remote Desktop, on a computer of GitHub that is thrown away afterwards.

    python window/tests/afar.py <nova-window.exe with --features measure> [the one before it]

It makes a user of its own for this computer, lets a free client (FreeRDP) sign in as that one from the same computer, starts Nova in
that session, and reads from the client's own log when each picture came and how large it was. It ends when the computer is not one of
GitHub's: it makes a user and opens Remote Desktop, which nobody wants at home.
"""
import os, pathlib, re, secrets, subprocess, sys, time

if os.environ.get("GITHUB_ACTIONS") != "true": raise SystemExit("only on a computer that is thrown away")
WHO = "novaafar"
ROOM = pathlib.Path(os.environ.get("RUNNER_TEMP", ".")) / "afar"
MSYS = pathlib.Path(r"C:\msys64")
WIDE, HIGH = 1600, 1000


def does(*words, may=False, **more):
    it = subprocess.run([str(w) for w in words], capture_output=True, text=True, errors="replace", **more)
    if it.returncode and not may: raise SystemExit(f"{words[0]}: {it.returncode}\n{it.stdout[-1500:]}\n{it.stderr[-1500:]}")
    return it.stdout + it.stderr


def client():
    """FreeRDP from the packages of MSYS2, which these computers have."""
    does(MSYS / "usr/bin/bash.exe", "-lc", "pacman -Sy --noconfirm --needed mingw-w64-ucrt-x86_64-freerdp", timeout=600)
    found = sorted((MSYS / "ucrt64/bin").glob("*freerdp*.exe"))
    print("CLIENT", [it.name for it in found], flush=True)
    return found


def opens():
    word = secrets.token_urlsafe(18) + "aA1!"
    does("net", "user", WHO, word, "/add", "/y")
    does("net", "localgroup", "Remote Desktop Users", WHO, "/add")
    server = r"HKLM\SYSTEM\CurrentControlSet\Control\Terminal Server"
    does("reg", "add", server, "/v", "fDenyTSConnections", "/t", "REG_DWORD", "/d", "0", "/f")
    print("SERVICE", does("sc", "query", "TermService", may=True).split("STATE")[-1][:60].strip(), flush=True)
    does("net", "start", "TermService", may=True)
    return word


def looks(exe, word, log):
    env = {**os.environ, "SDL_VIDEODRIVER": "dummy", "SDL_RENDER_DRIVER": "software", "WLOG_LEVEL": "DEBUG", "PATH": f"{exe.parent};{os.environ['PATH']}"}
    words = [str(exe), "/v:127.0.0.1", f"/u:{WHO}", f"/p:{word}", f"/size:{WIDE}x{HIGH}", "/cert:ignore", "/gfx", "/network:lan"]
    return subprocess.Popen(words, stdout=open(log, "wb"), stderr=subprocess.STDOUT, env=env, stdin=subprocess.DEVNULL)


def trial():
    ROOM.mkdir(parents=True, exist_ok=True)
    began = time.time()
    all_ = client()
    word = opens()
    for exe in all_:
        if "server" in exe.name or "proxy" in exe.name or "shadow" in exe.name: continue
        log = ROOM / f"{exe.stem}.txt"
        run = looks(exe, word, log)
        time.sleep(25)
        print("LOOKS", exe.name, "runs" if run.poll() is None else f"ended {run.returncode}", f"{time.time() - began:.0f} s", flush=True)
        print(does("query", "session", may=True))
        text = log.read_text(errors="replace").replace(word, "***")
        kinds = {}
        for line in text.splitlines():
            kind = re.sub(r"[\d.:\[\]]+", "#", line)[:150]
            kinds[kind] = kinds.get(kind, 0) + 1
        for kind, n in sorted(kinds.items(), key=lambda it: -it[1])[:45]: print(f"{n:6} {kind}")
        print("LAST", *text.splitlines()[-12:], sep="\n  ", flush=True)
        run.kill()
        time.sleep(3)


if __name__ == "__main__": trial()
