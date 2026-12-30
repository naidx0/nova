"""One update, as a person has it: a packed Nova is installed, a next one is offered, and the installed one takes only what changed.

  python tools/takes.py <Nova.exe, Nova-mac.zip or nova-linux-...> [--shots <folder>]

Both versions are the file that is given, with a note at the end that says 0.1.0 and 0.2.0. The list is signed with a key made for
this one time, and a server on this computer gives it out. It happens twice: with the installed program as it was published, and
with something in it changed, which has to take all of it packed. Each time it says what was fetched, how long that took, and how
much room it needed at its highest. Everything lies in a folder of its own, and only what was started here is ended.
Needs `psutil`, and `pillow` for the shots.
"""

import argparse, hashlib, http.server, json, os, pathlib, re, secrets, shutil, socket, subprocess, sys, tempfile, threading, time

import psutil

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import pack

LINUX, WINDOWS = sys.platform == "linux", os.name == "nt"
OLD, NEW = "0.1.0", "0.2.0"
NOTE = len(pack.note(OLD))


def named(file, version, to):
    """The same program, and in a try it says that it is this version."""
    to.parent.mkdir(parents=True, exist_ok=True)
    if not pack.MAC:
        to.write_bytes(file.read_bytes() + pack.note(version))
        to.chmod(0o755)
        return to
    with tempfile.TemporaryDirectory() as room:
        app = pack.placed(file, "macos-aarch64", pathlib.Path(room) / "app") / "Nova.app"
        program = app / "Contents/MacOS/Nova"
        with open(program, "r+b") as it:
            # The signature has more room than it needs, and nothing says what lies there. So it stays valid.
            it.seek(-NOTE, os.SEEK_END)
            assert it.read() == bytes(NOTE), "the signature needs its last bytes"
            it.seek(-NOTE, os.SEEK_END)
            it.write(pack.note(version))
        signed(app)
        subprocess.run(["ditto", "-ck", "--keepParent", str(app), str(to)], check=True)
    return to


def signed(app):
    subprocess.run(["codesign", "--verify", "--strict", "--deep", str(app)], check=True)


class Serves(http.server.BaseHTTPRequestHandler):
    folder, away, asked = None, True, []

    def do_GET(self):
        file = self.folder / self.path[1:]
        if self.away or not file.is_file():
            return self.send_error(503 if self.away else 404)
        long = file.stat().st_size
        part = re.fullmatch(r"bytes=(\d+)-(\d+)", self.headers.get("Range", ""))
        first, last = (int(part[1]), min(int(part[2]), long - 1)) if part else (0, long - 1)
        self.asked.append((time.time(), file.name, last + 1 - first))
        self.send_response(206 if part else 200)
        if part:
            self.send_header("Content-Range", f"bytes {first}-{last}/{long}")
        self.send_header("Content-Length", str(last + 1 - first))
        self.end_headers()
        with open(file, "rb") as it:
            it.seek(first)
            self.wfile.write(it.read(last + 1 - first))

    def log_message(self, *_):
        pass


def taken(folder):
    """The bytes of all that lies there. What goes away meanwhile is none."""
    all_ = 0
    for at, _, files in os.walk(folder):
        for name in files:
            try:
                all_ += os.lstat(os.path.join(at, name)).st_size
            except OSError:
                pass
    return all_


class Try:
    def __init__(self, room, installs, key):
        self.room, self.root = room, room / "Programs/Nova"
        self.env = {**os.environ, "NOVA_SETUP_TRY": str(room)}
        room.mkdir(parents=True)
        (room / "source").write_bytes(f"http://127.0.0.1:{PORT}/\n{key}\n".encode())
        if pack.MAC:
            self.first = pack.placed(installs, "macos-aarch64", room / "downloads") / "Nova.app/Contents/MacOS/Nova"
        else:
            (room / "downloads").mkdir()
            self.first = pathlib.Path(shutil.copy(installs, room / "downloads"))

    def says(self):
        """What counts here now."""
        try:
            return dict(it.split(" ", 1) for it in (self.root / "now").read_text().splitlines())
        except OSError:
            return {}

    def until(self, what, most=240):
        end = time.time() + most
        while not what(says := self.says()):
            if time.time() > end:
                logs = "\n".join(it.read_text(errors="replace")[-3000:] for it in self.room.glob("*.txt"))
                sys.exit(f"It never came. What counts: {says}\nAsked for: {Serves.asked}\n{logs}")
            time.sleep(0.05)
        return says

    def opens(self, program, *words):
        with open(self.room / f"said-{time.time():.0f}.txt", "wb") as said:
            words = [str(program), *words]
            if LINUX:
                return subprocess.run(words, env=self.env, stdout=said, stderr=said, cwd=self.room, check=True)
            subprocess.Popen(words, env=self.env, stdout=said, stderr=said, cwd=self.room)

    def door(self):
        if not pack.MAC:
            return self.root / pack.PLACES["windows-x86_64" if WINDOWS else "linux-x86_64"]
        return next(it for name in ("Everybody", "Applications") if (it := self.room / name / "Nova.app/Contents/MacOS/Nova").exists())

    def installed(self, version):
        """The program of a version, with its folder's name."""
        folder = next(self.root.glob(f"versions/{version}-*"))
        return folder / pack.PLACES["macos-aarch64" if pack.MAC else "windows-x86_64" if WINDOWS else "linux-x86_64"]

    def runs(self):
        ours = []
        for it in psutil.process_iter(["exe", "status"]):
            # One that has ended stays in the list until this program asks for it.
            if it.info["status"] != psutil.STATUS_ZOMBIE and it.info["exe"] and pathlib.Path(it.info["exe"]).is_relative_to(self.room):
                ours.append(it)
        return ours

    def answers(self):
        """The engine behind it is there. On Windows the picture of the window says so."""
        end = time.time() + 60
        while not WINDOWS:
            try:
                with socket.socket(socket.AF_UNIX) as line:
                    line.connect(str(self.room / "app.trysequence.nova/host.sock"))
                return
            except OSError as why:
                if time.time() > end:
                    sys.exit(f"Its engine does not answer: {why}")
                time.sleep(0.1)

    def ends(self):
        for _ in range(100):
            if not (ours := self.runs()):
                return
            for it in ours:
                try:
                    it.kill()
                except psutil.NoSuchProcess:
                    pass
            time.sleep(0.1)
        sys.exit(f"It does not end: {ours}")


def once(room, web, key, changed, shots):
    kind = "with something in it changed" if changed else "as it was published"
    Serves.away = True
    it = Try(room, web / "before" / OLD / FILE, key)
    try:
        # Nobody answers yet. The window has to have been there, or this version does not count as one that runs.
        it.opens(it.first, *["start"] * LINUX)
        shown = lambda version: lambda says: says.get("now", "").startswith(version) and says.get("door") == says["now"] and "tried" not in says
        it.until(shown(OLD))
        time.sleep(2)
        it.ends()
        if changed:
            file = it.installed(OLD)
            # One byte that nothing reads, the last. A Mac's program is held by its signature: there another file of the app.
            file = file / "Contents/Resources/licenses/THIRD-PARTY.md" if pack.MAC else file
            with open(file, "r+b") as to:
                to.seek(-1, os.SEEK_END)
                to.write(b"\t")
        had = taken(it.root)
        Serves.away, Serves.asked = False, []
        most, done = [had], threading.Event()

        def watches():
            while not done.is_set():
                most.append(taken(it.root))
                time.sleep(0.01)

        looks = threading.Thread(target=watches)
        looks.start()
        try:
            it.opens(it.door(), *["start"] * LINUX)
            if LINUX:
                it.opens(it.door(), "update")
            it.until(lambda says: NEW in says.get("ready", says.get("now", "")))
            ready = time.time()
        finally:
            done.set()
            looks.join()
        most.append(end := taken(it.root))
        files = [name for _, name, _ in Serves.asked if name != "latest.txt"]
        came = sum(bytes_ for _, _, bytes_ in Serves.asked)
        began = next(at for at, name, _ in Serves.asked if name != "latest.txt")
        assert not (it.root / "fetch").exists() or not any((it.root / "fetch").iterdir()), "something is left in `fetch`"
        # The next start is the new one, and it has to show its window. After that the door is that one too.
        if not LINUX:
            it.ends()
            it.opens(it.door())
        says = it.until(shown(NEW))
        program = it.installed(NEW)
        published = pack.placed(web / FILE, pack.SYSTEMS[FILE], room / "published") / program.name
        assert whole(program) == whole(published), "it is not the program that was published"
        if pack.MAC:
            signed(program)
            signed(it.door().parents[2])
        assert any(program in [pathlib.Path(one.info["exe"]), *pathlib.Path(one.info["exe"]).parents] for one in it.runs()), "the new one does not run"
        it.answers()
        if shots and not LINUX:
            from PIL import ImageGrab
            time.sleep(3)
            shots.mkdir(exist_ok=True)
            try:
                ImageGrab.grab().save(shots / f"takes-{'changed' if changed else 'published'}.png")
            except OSError as why:
                print("no picture:", why)
        wants = f"Nova-{NEW}-{pack.SYSTEMS[FILE]}" + ("" if changed else f"-from-{OLD}") + ".small"
        assert set(files) == {wants}, f"it fetched {sorted(set(files))} and not only {wants}"
        print(f"The installed one {kind}: {wants}, {came:,} bytes in {len(Serves.asked)} requests, ready after {ready - began:.1f} s. "
              f"Room at its highest {(max(most) - had) / 1e6:.1f} MB more than before, at the end {(end - had) / 1e6:.1f}. "
              f"{says['now']} " + ("runs" if LINUX else "showed its window") + (", its engine answers" if not WINDOWS else "") + (", its signature is valid" if pack.MAC else "") + ", and its sum is the published one.", flush=True)
    finally:
        it.ends()


def whole(program):
    """What counts of a program: all of its files, and which of them run."""
    if program.is_file():
        return pack.summed(program)
    names = sorted(program.rglob("*"))
    return [(str(it.relative_to(program)), it.is_dir(), it.is_file() and (pack.summed(it), os.access(it, os.X_OK))) for it in names]


def main():
    global FILE, PORT
    words = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    words.add_argument("file", type=pathlib.Path)
    words.add_argument("--shots", type=pathlib.Path)
    said = words.parse_args()
    FILE = said.file.name
    # A Mac's own folder for such things has a name so long that no engine can listen in one below it.
    room = pathlib.Path(tempfile.mkdtemp(prefix="nova-takes-", dir=None if WINDOWS else "/tmp")).resolve()
    room.chmod(0o755)
    try:
        web = room / "web"
        old = named(said.file.resolve(), OLD, web / "before" / OLD / FILE)
        new = named(said.file.resolve(), NEW, web / FILE)
        (old.parent / "latest.txt").write_text("\n" + json.dumps({"files": [{"system": pack.SYSTEMS[FILE], "sha256": pack.summed(old)}]}))
        os.environ["NOVA_SIGN"] = secrets.token_hex(32)
        key = pack.ask("cargo", "run", "-q", "-p", "nova-setup", "--bin", "sign", "--", "public")
        # As whoever publishes does it, but for the version and the one before it.
        pack.version, pack.the_one_before = lambda: NEW, lambda: OLD
        pack.offer([new], False)
        del os.environ["NOVA_SIGN"]
        Serves.folder = web
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Serves)
        PORT = server.server_address[1]
        threading.Thread(target=server.serve_forever, daemon=True).start()
        for changed in (False, True):
            once(room / ("changed" if changed else "published"), web, key, changed, said.shots)
    finally:
        shutil.rmtree(room, ignore_errors=True)


if __name__ == "__main__":
    main()
