"""What Nova writes, and how much of it lies on the disk afterwards. The agent pretends.

    python3 window/tests/disk.py writes <nova-window with the harness> [minutes=5]
    python3 window/tests/disk.py day <nova-window with the harness> <to>
    python3 window/tests/disk.py year <a day's folder> <to> [days=260]
    python3 window/tests/disk.py lies <folder>
    python3 window/tests/disk.py costs <nova-window with the harness> <folder>... [rounds=5]

`writes` (Linux, with strace) counts by file what window and engine write while one answer streams for a minute, while six agents
work at once for a minute, and in so many quiet minutes. `day` lives the day of `whole_day.py` and leaves its folder at `to`.
`year` makes so many such days of
one, each with sessions and pictures of its own, the last one yesterday. `costs` starts Nova with each folder by turns, and with an
empty one: how long until the first picture and until the box takes words, what window and engine hold a minute later, a search,
and an old session that one opens.
`lies` says what a folder of Nova holds, by kind, the largest first, and what of the store each table takes. What only the
pretended agent writes (its log) is left out everywhere. No word of a talk is in what this says.
"""
import collections, json, os, pathlib, re, shutil, signal, socket, sqlite3, subprocess, sys, tempfile, time, uuid

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from whole_day import FENCE, Day, Line, lives

# Files of the pretended agent and of the harness.
PLAYS = ("at-rest", "pretend.log", "plays.json", "log", "agents.json")


class Nova:
    """The window without a screen, with its engine beside it, in a folder of its own or in one that is there."""
    def __init__(self, exe, data=None, **env):
        self.room = pathlib.Path(tempfile.mkdtemp(prefix="nova-disk-"))
        self.data = data or self.room / "data"
        self.data.mkdir(exist_ok=True)
        # Then it looks for letters and for the end of things as seldom as the one that people have.
        (self.data / "at-rest").touch()
        self.exe, self.env = exe, os.environ | env

    def __enter__(self):
        free = socket.socket(); free.bind(("127.0.0.1", 0)); port = free.getsockname()[1]; free.close()
        self.began = time.time()
        with open(self.room / "log", "w") as log:
            self.run = subprocess.Popen([self.exe, "serve", "--control", str(port), "--out", str(self.room / "out"), "--data", str(self.data), "--pretend"], stdout=log, stderr=log, env=self.env)
        self.line = Line(port)
        return self

    def __exit__(self, *_):
        try: self.line("quit")
        except (OSError, SystemExit): pass
        try: self.run.wait(20)
        except subprocess.TimeoutExpired: self.run.kill()
        for it in self.engines(): os.kill(it, signal.SIGTERM)
        end = time.time() + 20
        while self.engines() and time.time() < end: time.sleep(0.1)
        shutil.rmtree(self.room, ignore_errors=True)

    def engines(self):
        """Every other program that has this folder in its command."""
        said = subprocess.run(["pgrep", "-f", str(self.data)], capture_output=True, text=True).stdout.split()
        return [int(it) for it in said if int(it) not in (os.getpid(), self.run.pid)]


def kind(path, data):
    """The same name for the same kind of file, whatever its number is."""
    try: at = pathlib.Path(path).relative_to(data)
    except ValueError: return None
    if at.name in PLAYS or at.name.startswith("pretend"): return None
    return re.sub(r"[0-9a-f]{8}-[0-9a-f-]{27}|[0-9a-f]{16,}|\d+", "*", str(at))


CALL = re.compile(r"(?:\[pid +\d+\] |\d+ +)?(?:[\d.]+ )?(\w+)\((?:\d+<([^>]*)>|)(.*?)\)? += (-?\d+)")


class Counts:
    """What these programs write, by file, for as long as it lasts."""
    def __init__(self, nova): self.nova = nova

    def __enter__(self):
        self.to = self.nova.room / f"trace-{time.time()}"
        pids = [self.nova.run.pid, *self.nova.engines()]
        of = "trace=write,pwrite64,writev,pwritev,fsync,fdatasync,rename,renameat2,unlink,unlinkat,ftruncate"
        self.run = subprocess.Popen(["strace", "-f", "-y", "-s", "0", "-e", of, "-o", str(self.to), *[it for pid in pids for it in ("-p", str(pid))]], stderr=subprocess.DEVNULL)
        time.sleep(1.5); self.began = time.time()
        return self

    def __exit__(self, *_):
        self.took = time.time() - self.began
        self.run.send_signal(signal.SIGINT); self.run.wait(30)
        self.files = collections.defaultdict(lambda: [0, 0, 0])
        for it in self.to.read_text(errors="replace").splitlines():
            if not (at := CALL.search(it)) or int(at[4]) < 0 or not at[2]: continue
            if not (name := kind(at[2], self.nova.data)): continue
            one = self.files[name]
            if "sync" in at[1]: one[2] += 1
            elif "write" in at[1]: one[0] += int(at[4]); one[1] += 1

    def says(self, when, words=0):
        whole = [sum(it[n] for it in self.files.values()) for n in range(3)]
        beside = f", {whole[0] / words:.1f} times its {words / 1000:.1f} KB" if words else ""
        print(f"WRITES {when}, {self.took:.0f} s: {whole[0] / 1e6:.2f} MB in {whole[1]} writes, {whole[2]} times forced to the disk{beside}", flush=True)
        for name, (size, many, sure) in sorted(self.files.items(), key=lambda it: -it[1][0])[:14]:
            print(f"    {size / 1e6:9.3f} MB {many:6} writes {sure:5} forced  {name}", flush=True)
        return whole


def table(data):
    """The bytes of each table of the store with its indexes. A build of SQLite without `dbstat` gives the words alone."""
    db = sqlite3.connect(f"file:{data / 'nova.db'}?mode=ro", uri=True)
    one = lambda sql: db.execute(sql).fetchall()
    try: said = one("SELECT name, sum(pgsize) FROM dbstat GROUP BY name ORDER BY 2 DESC")
    except sqlite3.OperationalError:
        said = [(name, one(f"SELECT coalesce(sum(length(cast(json AS BLOB))), 0) FROM {name}")[0][0]) for name in ("items", "rows", "kept", "library", "sources")]
        said += [(name, one(f"SELECT sum(length(block)) FROM {name}")[0][0]) for name in ("words_data", "made_data")]
    free, = one("SELECT freelist_count * page_size FROM pragma_freelist_count, pragma_page_size")[0]
    return sorted(said, key=lambda it: -(it[1] or 0)), free


def lies(data):
    """MB by kind. A file of the store has its log and the words that stream beside it."""
    sums = collections.Counter(); many = collections.Counter()
    for at, _, files in os.walk(data):
        for it in files:
            path = pathlib.Path(at) / it
            if not kind(path, data) or path.is_symlink(): continue
            try: size = path.stat().st_size
            except OSError: continue
            top = path.relative_to(data).parts[0]; sums[top] += size; many[top] += 1
    print(f"LIES {sum(sums.values()) / 1e6:.1f} MB in {sum(many.values())} files", flush=True)
    for name, size in sums.most_common(16): print(f"    {size / 1e6:9.2f} MB {many[name]:6} files  {name}")
    said, free = table(data)
    print(f"  the store by table, and {free / 1e6:.1f} MB of it empty")
    for name, size in said[:10]: print(f"    {(size or 0) / 1e6:9.2f} MB  {name}")
    db = sqlite3.connect(f"file:{data / 'nova.db'}?mode=ro", uri=True)
    print("  its steps by kind")
    for what, n, size in db.execute("SELECT (SELECT key FROM json_each(items.json, '$.body') LIMIT 1), count(*), sum(length(cast(json AS BLOB))) FROM items GROUP BY 1 ORDER BY 3 DESC LIMIT 8"):
        print(f"    {size / 1e6:9.2f} MB {n:6}  {what}")


def says(line, words):
    line.do('click ".pane.on .talk .field"', "commit " + json.dumps(words), "key Enter")


def writes(exe, minutes):
    with Nova(exe) as n:
        time.sleep(12)
        n.line.do("size 1280 800", 'click "#new-tab"')
        says(n.line, "say Begun."); time.sleep(4)
        with Counts(n) as it:
            says(n.line, "stream 60\nsay It is over."); time.sleep(62)
            while "It is over." not in n.line.text(".pane.on .answer"): time.sleep(0.3)
            time.sleep(4)
        db = sqlite3.connect(f"file:{n.data / 'nova.db'}?mode=ro", uri=True)
        size, = db.execute("SELECT max(length(cast(json AS BLOB))) FROM items").fetchone()
        it.says("one answer streams", size)
        day = Day(0, 0, [])
        before, = db.execute("SELECT sum(length(cast(json AS BLOB))) FROM items").fetchone()
        for _ in range(6):
            n.line.do('click "#new-tab"')
            says(n.line, "sleep 8000\n" + "\n".join(step for _ in range(5) for step in ["stream 7", *day.turn(0, 4, 0), "sleep 2500"]) + "\nsay It is over.")
        with Counts(n) as it: time.sleep(65)
        n.line.do("key Escape")
        while db.execute("SELECT count(*) FROM turns").fetchone()[0]: time.sleep(0.5)
        size, = db.execute("SELECT sum(length(cast(json AS BLOB))) FROM items").fetchone()
        it.says("six agents work", size - before)
        db.close()
        time.sleep(30)
        with Counts(n) as it: time.sleep(60 * minutes)
        it.says("nobody does anything")


def day(exe, to):
    with Nova(exe) as n:
        n.line.do("size 1280 800", rest=2)
        lives(n.line, n.data, lambda when: print(when, flush=True), 5)
        lies(n.data)
        time.sleep(3)
        n.line("quit"); n.run.wait(60)
        for it in n.engines(): os.kill(it, signal.SIGTERM)
        while n.engines(): time.sleep(0.2)
        shutil.copytree(n.data, to, ignore=lambda _, all_: [it for it in all_ if it.endswith(".sock")], symlinks=True)


IDS = re.compile(r"[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[0-9a-f]{4}-[0-9a-f]{12}")
TIMES = re.compile(r"(?<=:)1[78]\d{11}(?=[,}])")
DAY = 24 * 3_600_000


def year(one, to, days):
    """The tables of the day again and again, each time with other ids and earlier. Projects and what is only there once stay."""
    # The Inbox has a copy of what was said. The engine makes it of the talks when it is not there.
    shutil.copytree(one, to, symlinks=True, ignore=lambda _, all_: [it for it in all_ if it.startswith("brain.db")])
    db = sqlite3.connect(to / "nova.db", isolation_level=None)
    db.execute("PRAGMA synchronous = off"); db.execute("PRAGMA cache_size = -400000"); db.execute("PRAGMA journal_size_limit = 4000000")
    named = dict(db.execute("SELECT id, json FROM rows"))
    talks = {key: (id_, json_) for key, id_, json_ in db.execute("SELECT key, id, json FROM rows WHERE json LIKE '{\"thing\"%'") if uuid.UUID(bytes=id_).version == 7}
    once = {str(uuid.UUID(bytes=id_)) for id_ in named} - {str(uuid.UUID(bytes=id_)) for id_, _ in talks.values()}
    # All other tables that name one of these talks, with every word in them.
    more = {name: db.execute(f"SELECT * FROM {name}").fetchall() for name in ("talks", "chains", "renamed", "sources", "kept", "library", "ends")}
    first, = db.execute("SELECT max(key) + 1 FROM rows").fetchone()
    rev, = db.execute("SELECT rev FROM host").fetchone()
    items = lambda key: db.execute("SELECT key, id, json FROM items WHERE key BETWEEN ? AND ?", (key << 32, (key + 1 << 32) - 1))
    for day in range(1, days):
        back = day * DAY
        def moved(it):
            if it in once: return it
            raw = int(it.replace("-", ""), 16) - (back << 80)
            return str(uuid.UUID(int=raw))
        ids = lambda it: IDS.sub(lambda at: moved(at[0]), it)
        text = lambda it: TIMES.sub(lambda at: str(int(at[0]) - back), ids(it))
        blob = lambda it: uuid.UUID(moved(str(uuid.UUID(bytes=it)))).bytes if len(it) == 16 and uuid.UUID(bytes=it).version == 7 else it
        cell = lambda it: blob(it) if isinstance(it, bytes) else text(it) if isinstance(it, str) else it - back if isinstance(it, int) and 17 * 10**11 < it < 19 * 10**11 else it
        db.execute("BEGIN")
        keys = {}
        for key, (id_, json_) in talks.items():
            new = keys[key] = first; first += 1
            db.execute("INSERT INTO rows (key, id, rev, json) VALUES (?, ?, ?, ?)", (new, blob(id_), max(1, rev - back // 1000), text(json_)))
            name = json.loads(json_)["thing"]["name"]
            db.execute("INSERT INTO words (rowid, text) VALUES (?, ?)", (new << 32, name))
            for at, item, words in items(key).fetchall():
                body = json.loads(words)["body"]
                at = new << 32 | at & 0xffffffff
                db.execute("INSERT INTO items (key, id, rev, open, json) VALUES (?, ?, ?, 0, ?)", (at, blob(item), max(1, rev - back // 1000), text(words)))
                said = body.get("said", {}).get("text") or body.get("words", {}).get("text")
                if said: db.execute("INSERT INTO words (rowid, text) VALUES (?, ?)", (at, said))
        for name, rows in more.items():
            # The file fills `ends` itself.
            if name == "ends": continue
            for row in rows:
                new = [cell(it) for it in row]
                if new == list(row): continue
                if name in ("sources", "library"): new[0] = None
                db.execute(f"INSERT OR IGNORE INTO {name} VALUES ({', '.join('?' * len(new))})", new)
        db.execute("COMMIT")
        if day % 20 == 0: print(f"{day} days, {(to / 'nova.db').stat().st_size / 1e9:.2f} GB", flush=True)
        # What lies beside the store by a number of its own lies there as often.
        for part in ("seen", "small", "previews", "changes", "copies", "pieces"):
            for file in (one / part).rglob("*"):
                if file.is_file():
                    lies_ = file.relative_to(one / part)
                    at = to / part / pathlib.Path(*[ids(it) if IDS.search(it) else f"{it}.{day}" if n == 0 else it for n, it in enumerate(lies_.parts)])
                    at.parent.mkdir(parents=True, exist_ok=True); shutil.copy2(file, at)
    named_old(db)
    db.execute("PRAGMA wal_checkpoint(TRUNCATE)")
    db.close()
    lies(to)


OLD = "Zebra at the harbour"


def named_old(db):
    """The longest talk of the first day has a name of its own, so that one can look for it."""
    first, = db.execute("SELECT min(rev) FROM rows WHERE json LIKE '{\"thing\"%Over%'").fetchone()
    all_ = db.execute("SELECT key, json FROM rows WHERE rev = ? AND json LIKE '{\"thing\"%'", (first,)).fetchall()
    many = lambda key: db.execute("SELECT max(key) FROM items WHERE key BETWEEN ? AND ?", (key << 32, (key + 1 << 32) - 1)).fetchone()[0] or 0
    key, said = max(all_, key=lambda it: many(it[0]) & 0xffffffff)
    said = json.loads(said); said["thing"]["name"] = OLD
    db.execute("UPDATE rows SET json = ? WHERE key = ?", (json.dumps(said, separators=(",", ":")), key))
    db.execute("INSERT OR REPLACE INTO words (rowid, text) VALUES (?, ?)", (key << 32, OLD))


def own(pid):
    """What is its own, in MB."""
    try: said = pathlib.Path(f"/proc/{pid}/smaps_rollup").read_text()
    except OSError: return 0
    return sum(int(it.split()[1]) for it in said.splitlines() if it.startswith("Private_Dirty")) / 1024


def costs(exe, *folders, rounds):
    empty = pathlib.Path(tempfile.mkdtemp(prefix="nova-disk-empty-"))
    with Nova(exe, empty) as n:
        n.line.do("size 1280 800", 'click "#new-tab"'); says(n.line, "say " + OLD); time.sleep(3)
    seen = collections.defaultdict(lambda: collections.defaultdict(list))
    def until(so, most=60):
        end = time.time() + most
        while not so():
            if time.time() > end: raise SystemExit("it never came")
            time.sleep(0.01)
    for turn in range(rounds):
        for at in (empty, *folders):
            db = sqlite3.connect(f"file:{at / 'nova.db'}?mode=ro", uri=True)
            many, = db.execute("SELECT count(*) FROM rows").fetchone(); db.close()
            # What the system has of it in memory is not there after the computer started. Only root can say so.
            try: subprocess.run(["sync"]); pathlib.Path("/proc/sys/vm/drop_caches").write_text("3")
            except OSError: print("the files are still in memory", flush=True)
            its = seen[f"{at.name}, {many} rows"]
            with Nova(exe, at) as n:
                until(lambda: "nodes" in n.line("stats")); its["first picture, s"].append(time.time() - n.began)
                until(lambda: n.line("tree .field").get("nodes"))
                n.line.do('click ".field"', 'commit "x"', rest=0)
                until(lambda: '"x"' in n.line.text(".field")); its["the box takes words, s"].append(time.time() - n.began)
                until(lambda: n.line("tree .session").get("nodes")); its["the list is there, s"].append(time.time() - n.began)
                at = time.time()
                n.line.do('click "#find"', "commit " + json.dumps(OLD), rest=0)
                until(lambda: OLD in n.line.text(".hit")); its["it is found, s"].append(time.time() - at)
                at = time.time()
                n.line.do("key Enter", rest=0)
                until(lambda: n.line("tree .pane.on .answer").get("nodes")); its["it is open, s"].append(time.time() - at)
                if turn == 0: time.sleep(60)
                if turn == 0:
                    its["window a minute later, MB"].append(own(n.run.pid)); its["engine a minute later, MB"].append(sum(map(own, n.engines())))
    for at, its in seen.items():
        print(at, flush=True)
        for what, all_ in its.items(): print(f"    {sorted(all_)[len(all_) // 2]:8.2f}  {what}   {[round(it, 2) for it in all_]}")
    shutil.rmtree(empty)


def main():
    what, *more = sys.argv[1:]
    how = dict(it.split("=", 1) for it in more if "=" in it)
    more = [pathlib.Path(it).resolve() for it in more if "=" not in it]
    if what == "writes": writes(more[0], float(how.get("minutes", 5)))
    elif what == "day": day(*more)
    elif what == "year": year(*more, int(how.get("days", 260)))
    elif what == "lies": lies(more[0])
    elif what == "costs": costs(*more, rounds=int(how.get("rounds", 5)))
    else: raise SystemExit(__doc__)


if __name__ == "__main__": main()
