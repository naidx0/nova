"""A folder of Nova as somebody has it after some weeks of work, all of it made up: about 1,300 rows, 39,000 steps with 57 MB in
900 talks, the longest one open, 7,000 talks of mail, 229 things in the library and 138 MB of what agents looked at.

    python3 window/tests/large_store.py <nova-window> <to>

A Nova that pretends begins the folder, so the tables are always those of that Nova. It is the same each time but for the clock.
"""
import json, os, pathlib, random, shutil, sqlite3, struct, sys, time, uuid, zlib

SAYS = "the a line page file build test small quick order table price ship river paper green window street morning harbour bread signal garden letter engine wheel copper market bridge winter lantern coffee orange silver mountain ticket pocket".split()
PICK = {"agent": "pretend", "model": "fine", "effort": "high"}
ROWS, STEPS, LOOKS, MADE, MAILS = 1_316, 39_000, 250, 229, 7_000
FENCE = "\x60" * 3
short = lambda it: json.dumps(it, separators=(",", ":"))


def begun(exe, to):
    """What a Nova leaves behind that somebody opened, wrote one line in and closed."""
    from unseen import INSTALLED, Nova, until
    with Nova(exe, **INSTALLED) as n:
        n.do('click "#new-tab"', rest=0.5)
        n.do('click ".pane.on .talk .field"', 'commit "say Hello."', "key Enter")
        if not until(lambda: "Hello." in n.text(".pane.on .answer"), 15): raise SystemExit("no store: the first answer did not come")
        time.sleep(1)
        # SQLite has the newest in a file beside it, and that comes along.
        shutil.copytree(n.data, to, ignore=lambda _, all_: [it for it in all_ if it.endswith(".sock") or it in ("changes", "work")])


def picture(at, luck):
    """As a screen looks: plain ground and lines of something, and as heavy as those are."""
    wide, high = luck.choice([(1280, 800), (1800, 1125), (2880, 1800), (3600, 2182)])
    plain = [b"\0" + bytes([luck.randint(200, 255)] * 3) * wide for _ in range(12)]
    busy = lambda: b"\0" + (bytes(luck.getrandbits(5) + 200 for _ in range(300)) * (wide // 100 + 1))[:3 * wide]
    rows = b"".join(busy() if y % 9 < 2 else plain[y // 90 % 12] for y in range(high))
    part = lambda kind, of: struct.pack(">I", len(of)) + kind + of + struct.pack(">I", zlib.crc32(kind + of))
    whole = b"\x89PNG\r\n\x1a\n" + part(b"IHDR", struct.pack(">IIBBBBB", wide, high, 8, 2, 0, 0, 0)) + part(b"IDAT", zlib.compress(rows, 1)) + part(b"IEND", b"")
    at.write_bytes(whole + bytes(max(0, 550_000 - len(whole))))


def fill(to):
    luck, now = random.Random(7), int(time.time() * 1000)
    words = lambda n: " ".join(luck.choice(SAYS) for _ in range(n)).capitalize() + "."
    new = lambda at: uuid.UUID(int=at << 80 | 7 << 76 | luck.getrandbits(12) << 64 | 2 << 62 | luck.getrandbits(62))
    db = sqlite3.connect(to / "nova.db")
    rev, = db.execute("SELECT rev FROM host").fetchone()

    def row(id_, it):
        nonlocal rev
        rev += 1
        inside = next(iter(it.values()))
        if "rev" in inside: inside["rev"] = rev
        return db.execute("INSERT INTO rows (id, rev, json) VALUES (?, ?, ?)", (id_.bytes, rev, short(it))).lastrowid

    spaces = [new(now - 9 * 10**9 + n) for n in range(14)]
    for n, it in enumerate(spaces):
        row(it, {"workspace": {"id": str(it), "rev": 0, "name": words(2)[:-1], "folder": f"/tmp/nova-large/{n}", "closed": False, "made": now - 9 * 10**9}})

    def body(k, talk, left, looks):
        """One step of a turn of fourteen, and whether it brought a picture."""
        if k == 1: return {"said": {"by": "me", "text": words(luck.randint(8, 60)), "files": [], "pick": PICK, "sent": "taken"}}
        if k == 0 or not left:
            spent = {"input": 1200, "output": 80, "cached": None, "dollars": None, "memory": [1280, 200000]}
            return {"ended": {"why": "done", "took": 24000, "spent": spent, "model": "fine", "agent": "pretend"}}
        if k in (5, 13):
            code = "\n".join(f"let {luck.choice(SAYS)} = {luck.randint(1, 999)};" for _ in range(luck.randint(3, 25)))
            return {"words": {"text": f"{words(luck.randint(20, 70))}\n\n**{words(3)}** and `{luck.choice(SAYS)}`\n\n- {words(12)}\n- {words(9)}\n\n{FENCE}rust\n{code}\n{FENCE}", "done": True}}
        if k == 2: return {"thought": {"text": words(luck.randint(20, 90)), "took": 4000}}
        call = {"target": words(4), "result": words(5), "state": "done", "took": 400, "changes": None}
        if looks and talk < 40 and k in (8, 9) and left < 90: return {"call": {**call, "tool": {"other": "Chrome"}, "picture": ""}}
        long = 120_000 if luck.random() < .0008 else min(int(luck.lognormvariate(6.6, 1.1)), 125_000)
        tool = ["read", "search", "write", "run"][k % 4]
        lines = [("+-"[at % 2] if tool == "write" else "") + words(9) for at in range(max(1, long // 52))]
        return {"call": {**call, "tool": tool, "out": "\n".join(lines), "changes": {"files": 1, "added": 9, "removed": 4} if tool == "write" else None}}

    # A few that went on for days, some of an afternoon, and most of them helpers with a step or thirty.
    sizes = [4200, 2600, 1900, 1500, 1200] + [luck.randint(200, 700) for _ in range(35)]
    rest = [luck.randint(2, 40) for _ in range(860)]
    sizes += [max(2, round(it * (STEPS - sum(sizes)) / sum(rest))) for it in rest]
    looks, talks, steps, weigh = LOOKS, [], 0, 0
    (to / "seen").mkdir(exist_ok=True)
    for nth, size in enumerate(sizes):
        at = now - (nth + 1) * 540_000 * (1 if nth < 40 else 5)
        own, helps = new(at), nth >= 40 and nth % 3 != 0
        thing = {"id": str(own), "rev": 0, "workspace": str(spaces[nth % 14]), "kind": {"thread": {"pick": PICK}}, "name": words(4)[:-1], "asked": words(12), "line": words(6),
                 "mark": "seen", "settled": nth > 60, "made": at - 10**7, "touched": at, "from": talks[nth % 40] if helps else None,
                 "times": {"last": [{"from": at - k * 60000 - 9000, "until": at - k * 60000} for k in range(5)], "hours": [[at // 3600000 - k, 9000] for k in range(6)], "heard": 0},
                 "answers": {"agent": "pretend", "model": "fine", "effort": None}, "spoke": at}
        talks.append(str(own)); key = row(own, {"thing": {**thing, **({"inside": True} if helps else {})}}); run = None
        for n in range(1, size + 1):
            rev += 1; when = at - (size - n) * 2000; id_ = new(when)
            if n % 14 == 1 or not run: run = str(new(when))
            is_ = body(n % 14, nth, size - n, looks)
            if is_.get("call", {}).get("picture") == "":
                looks -= 1; seen = to / "seen" / f"{id_}.png"; picture(seen, luck); is_["call"]["picture"] = str(seen)
            item = short({"id": str(id_), "thing": str(own), "n": n, "rev": rev, "at": when, "run": run, "body": is_})
            steps += 1; weigh += len(item)
            db.execute("INSERT INTO items VALUES (?, ?, ?, 0, ?)", (key << 32 | n, id_.bytes, rev, item))
            if text := next((it["text"] for kind, it in is_.items() if kind in ("said", "words")), None): db.execute("INSERT INTO words (rowid, text) VALUES (?, ?)", (key << 32 | n, text))
    for n in range(ROWS - db.execute("SELECT count(*) FROM rows").fetchone()[0]): row(it := new(now - n), {"gone": {"thing": str(it)}})
    (to / "made").mkdir(exist_ok=True)
    for n in range(MADE):
        id_, at, lies = new(now - n * 10**6), now - n * 10**6, to / "made" / f"{n}.md"
        lies.write_text(words(60)); file = lies.as_uri()
        piece = {"id": str(id_), "at": at, "thing": talks[n % 40], "item": str(new(at)), "from": words(3), "is": {"file": file}, "name": f"{luck.choice(SAYS)}.md", "line": words(12), "topics": [luck.choice(SAYS)]}
        key = db.execute("INSERT INTO library (id, place, mark, at, gone, changed, json) VALUES (?, ?, ?, ?, 0, ?, ?)", (id_.bytes, file, str(n), at, at, short(piece))).lastrowid
        db.execute("INSERT INTO made (rowid, text) VALUES (?, ?)", (key, "\n".join([piece["name"], piece["line"], *piece["topics"]])))
    db.execute("UPDATE host SET rev = ?", (rev,)); db.execute("UPDATE starts SET last = ?", (rev,)); db.commit()
    db.execute("PRAGMA wal_checkpoint(TRUNCATE)")
    rows, = db.execute("SELECT count(*) FROM rows").fetchone(); db.close()

    db = sqlite3.connect(to / "brain.db")
    for n in range(4): db.execute("INSERT INTO feeds (key, kind, name, place, looked) VALUES (?, 'mail', ?, ?, ?)", (f"box{n}", f"Box {n}", f"box{n}@example.com", now))
    db.executemany("INSERT INTO people (handle, name) VALUES (?, ?)", [(f"p{n}@example.com", words(2)[:-1]) for n in range(1500)])
    letters = 0
    for n in range(MAILS):
        at, many, who = now - n * 600_000, 4 if n % 5 == 0 else 1, 1 + n % 1500
        talk = db.execute("INSERT INTO talks (feed, ext, title, at, many, person, line, stand, waits, bulk, worth) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                          (f"box{n % 4}", f"t{n}", words(6), at, many, who, words(14), 0 if n < 2500 else 3, n % 30 == 0, n % 2, n % 3 != 0)).lastrowid
        for m in range(many):
            letters += 1; text = words(luck.randint(60, 420))
            it = db.execute("INSERT INTO entries (talk, feed, ext, person, mine, at, text) VALUES (?, ?, ?, ?, 0, ?, ?)", (talk, f"box{n % 4}", f"e{letters}", who, at - m * 1000, text)).lastrowid
            db.execute("INSERT INTO words (rowid, who, title, text) VALUES (?, 'p', 't', ?)", (it, text))
    db.commit(); db.execute("PRAGMA wal_checkpoint(TRUNCATE)"); db.close()

    # The longest talk stands in the only tab.
    places = json.loads((to / "window/places").read_text())
    pane = {"pane": {"id": 2, "view": {"thing": talks[0]}}}
    places |= {"tabs": [{"id": 1, "strip": "agent", "tree": pane, "at": 2, "large": None, "project": None, "group": None}], "now": 1, "used": [1], "last": 2}
    (to / "window/places").write_text(json.dumps(places))
    seen = [it.stat().st_size for it in (to / "seen").iterdir()]
    return f"{rows:,} rows, {steps:,} steps with {weigh / 1e6:.0f} MB, {letters:,} letters, {MADE} things, {len(seen)} looks with {sum(seen) / 1e6:.0f} MB"


def make(exe, to):
    """Makes it there and says its size."""
    begun(exe, to)
    return fill(to)


if __name__ == "__main__":
    import unseen
    unseen.awake = lambda: None
    print(make(pathlib.Path(sys.argv[1]).resolve(), pathlib.Path(sys.argv[2]).resolve()))
