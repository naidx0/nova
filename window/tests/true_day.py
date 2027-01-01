"""A true day of work in ten minutes, in the real window on a Mac, and what is left of it in memory.

    python3 window/tests/true_day.py <nova-window with harness> [out=<folder>] [size=1800x1091] [sessions=40] [long=4] [steps=2000]
        [tabs=12] [pictures=60] [helpers=10] [pages=6] [rest=300] [callers] [store=large] [paste=<KB>]
        [only=<part,part>] [env:NAME=value]

Forty sessions, some of 2,000 steps, code, tables and diagrams, pictures, helpers at work, tabs that are opened and left, pages, the
Inbox and the settings, and then nobody. After each part it says what counts against the window, by kind (`footprint`), and how much of
its heap is in use (`heap`, of a copy, so that the window does not stand still). `out` keeps all of it, and `day.json` for a chart.

`callers`: it remembers who asked for each piece (`MallocStackLogging`), and says at the start and at the end what the heap is for and
who asked for most. That makes the numbers larger, so it takes a run of its own. `only` plays only these parts: sessions, pictures,
helpers, pages, rooms, stream.

`store=large`: on what some weeks of work leave behind (`large_store.py`), with its longest talk in front, and twelve of its talks are
opened besides. `paste=160`: a person also pastes a log of so many KB.

`later=400`: after that rest it looks once more, so many seconds later.
`alone=120`: at the end all tabs but one are closed, and after so many seconds it looks again.

Nobody sees the window and it takes no keyboard (`unseen.py`). The agent pretends, and the pages come from this computer. Exit code 1
when something of the day did not happen.
"""
import http.server, itertools, json, pathlib, random, re, shutil, sys, threading, time

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
asked = sys.argv[1:]
sys.argv = [sys.argv[0]]
import unseen
from unseen import Nova, until
from long_day import FENCE, SAID, Site, Walk, diagram, footprint, png, says

many = {"sessions": 40, "long": 4, "steps": 2000, "tabs": 12, "pictures": 60, "helpers": 10, "pages": 6, "rest": 300, "size": "1800x1091", "out": "", "only": "", "store": "", "paste": 0, "alone": 0, "later": 0}
many |= {k: v if k in ("size", "out", "only", "store") else int(v) for k, v in (it.split("=", 1) for it in asked if "=" in it and not it.startswith("env:"))}
callers = "callers" in asked
CODE = {"rust": "window/src/**/*.rs", "python": "window/tests/*.py", "css": "window/src/*.css", "js": "**/press.mjs", "toml": "crates/*/Cargo.toml", "markdown": "*.md"}
# What a person does not see is not measured: the kinds that are none of these are one line, "rest".
KINDS = {"heap": "^MALLOC", "surfaces": "IOSurface", "graphics": "graphics|IOAccel", "layers": "CoreAnimation"}


TURN = 200  # steps


def words(luck, least=6, most=18): return " ".join(luck.choice(SAID) for _ in range(luck.randint(least, most)))


def steps(luck, count):
    """One long turn of so many steps: commands with what they said, files that were read, thoughts and notes between them."""
    all_ = []
    for n in range(count):
        kind = n % 10
        if kind < 5: all_.append(f"ran npm run part{n} => " + "\\n".join(words(luck) for _ in range(luck.choice((3, 12, 40)))))
        elif kind < 7: all_.append(f"read src/part{n}.rs, src/other{n}.rs")
        elif kind == 7: all_.append(f"edit src/part{n}.rs " + "\\n".join(words(luck) for _ in range(12)))
        elif kind == 8: all_.append(f"think {words(luck)}")
        else: all_.append(f"notes {words(luck)}")
    return "\n".join(all_)


def answer(luck, code, n):
    """What an agent says at the end: words, a table, code, and in every fourth a diagram."""
    kind = luck.choice(sorted(code))
    lines = luck.choice(code[kind]).read_text(errors="replace").replace(FENCE, "").replace("\\", "/").splitlines()
    at = luck.randrange(max(1, len(lines) - 60))
    table = "| Part | Before | After |\n|---|---:|---:|\n" + "\n".join(f"| {words(luck, 2, 4)} | {luck.randint(1, 99)} ms | {luck.randint(1, 9)} ms |" for _ in range(12))
    parts = ["\n\n".join(f"**{words(luck, 2, 5)}** {words(luck, 30, 60)}" for _ in range(4)), table, f"{FENCE}{kind}\n" + "\n".join(lines[at:at + 60]) + f"\n{FENCE}"]
    if n % 4 == 0: parts.append(diagram(n))
    return "say " + "\n\n".join(parts).replace("\n", "\\n")


def main():
    exes = [it for it in asked if "=" not in it and it != "callers"]
    if len(exes) != 1: raise SystemExit(__doc__)
    exe = pathlib.Path(exes[0]).resolve()
    out = pathlib.Path(many["out"] or f"/tmp/nova-true-day-{exe.name}-{int(time.time())}"); out.mkdir(parents=True, exist_ok=True)
    luck = random.Random(7)
    code = {kind: files for kind, where in CODE.items() if (files := [it for it in sorted(HERE.parents[1].glob(where)) if "vendor" not in it.parts])}
    parts = many["only"].split(",") if many["only"] else ["sessions", "pictures", "helpers", "pages", "rooms", "stream"]
    more = {**unseen.INSTALLED, **({"MallocStackLogging": "lite"} if callers else {})}
    more |= dict(it[4:].split("=", 1) for it in asked if it.startswith("env:"))
    unseen.measures()
    site = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Site)
    threading.Thread(target=site.serve_forever, daemon=True).start()
    rows, data = [], None
    if many["store"]:
        # Made once for each program, for its tables are that one's.
        import large_store
        made = pathlib.Path(f"/tmp/nova-true-day-store-{exe.name}")
        if not made.exists(): large_store.make(exe, made)
        # What agents looked at stays where it was made, for its rows name that place.
        data = unseen.WORK / "store"; shutil.copytree(made, data)
    with Nova(exe, tuple(map(int, many["size"].split("x"))), data=data, **more) as n:
        it = Walk(n); n.does("stats")

        def tells(name, pieces=False):
            pid = n.run.pid
            # The most and the average of ten seconds: a frame that was just drawn has three surfaces, and a window at rest one.
            looks = []
            for _ in range(20): looks.append(footprint(pid) / 1.048576); time.sleep(0.5)
            of, said = unseen.kinds(pid)
            holds = says("heap", "-s", "--forkCorpse", str(pid))
            used = re.search(r"All zones: \d+ nodes \((\d+) bytes\)", holds)
            row = {"name": name, "second": round(time.time() - it.began), "whole": of["TOTAL"], "average": sum(looks) / len(looks), "most": max(looks)}
            for kind, like in KINDS.items(): row[kind] = sum(mb for what, mb in of.items() if what != "TOTAL" and re.search(like, what))
            row["rest"] = row["whole"] - sum(row[kind] for kind in KINDS)
            row["used"] = int(used[1]) / 2**20 if used else None
            row["engine"] = sum(footprint(pid) for pid in it.engine(name)) / 1.048576
            row["pages"], row["count"] = sum(map(footprint, it.web())) / 1.048576, len(it.web())
            gpu = n.does("stats"); gpu = gpu.get("gpu") or gpu.get("stats", {}).get("gpu") or {}
            row["counted"], row["tabs"] = (gpu.get("counted") or 0) / 2**20, len(n.all(".tab"))
            rows.append(row); at = f"{len(rows):02}-{name.replace(' ', '-')}"
            (out / f"{at}.txt").write_text(said + "\n" + holds + "\n" + json.dumps(gpu, indent=1))
            if pieces and callers: (out / f"{at}.pieces").write_text(says("malloc_history", str(pid), "-allBySize"))
            print(f"{row['second']:5} s  {name:28} window {row['whole']:5.0f} (average {row['average']:4.0f}, most {row['most']:4.0f})  heap {row['heap']:4.0f}"
                  + (f" of it in use {row['used']:4.0f}" if used else "") + f"  surfaces {row['surfaces']:4.0f}  graphics {row['graphics']:4.0f}  layers {row['layers']:3.0f}"
                  f"  rest {row['rest']:3.0f}  engine {row['engine']:4.0f}  pages {row['pages']:4.0f} in {row['count']}  tabs {row['tabs']}", flush=True)

        turns = itertools.count(1)

        def ends(what, most=60):
            """Sent, and all of it is there. Each turn has an end of its own, for that of the one before still stands there."""
            n_ = next(turns); end = f"That was turn {n_}."
            # The person says little, and the work lies ready beside the log: a message of 160 KB was measured with it before.
            said = f"say Go on with part {n_}.\nAll of it, please."
            (n.data / "plays.json").write_text(json.dumps({said: f"{what}\nsay {end}"}))
            it.sends(said, 0.3)
            if not until(lambda: end in n.text(".pane.on .answer"), most): it.missed.append(f"a turn did not end: {what[:60]}")

        def begins(name): n.do('click "#new-tab"', rest=0.4); it.sees(".pane.on .talk .field")

        def leaves(most):
            """The tabs that are too many go, and the newest stay."""
            while len(n.all(".tab")) > most: n.do('click ".tab .cross"', rest=0.1)

        # Its pictures and what it was built with go in the first half minute, and until then it is twice as large as at rest.
        time.sleep(45); tells("after the start", True)
        if "sessions" in parts:
            for at in range(many["sessions"]):
                begins(at)
                if at < many["long"]:
                    for turn in range(0, many["steps"], TURN): ends(steps(luck, min(TURN, many["steps"] - turn)))
                ends(answer(luck, code, at)); ends(answer(luck, code, at + 1))
                # One reads up in it.
                n.do("wheel 0 -2400", rest=0.2); n.do("wheel 0 2400", rest=0.1)
                leaves(many["tabs"])
                if at + 1 == many["long"]: tells(f"{at + 1} sessions of {many['steps']} steps")
            tells(f"{many['sessions']} sessions")
        if many["paste"]:
            # What a person pastes whole, a log of so many KB, stands in its message and was in the box before.
            begins("paste"); it.sends("say Thank you.\n" + "\n".join(words(luck) for _ in range(many["paste"] * 1024 // 75)), 3)
            tells(f"{many['paste']} KB pasted")
        if data:
            for row in it.rows({it_["id"] for it_ in n.all(".session .what")}, 12): n.do(f'click "#{row}"', rest=2)
            leaves(many["tabs"]); tells("talks of before opened")
        if "pictures" in parts:
            files = [n.at / f"photo-{at}.png" for at in range(many["pictures"])]
            for at, file in enumerate(files): file.write_bytes(png(at + 1))
            begins("pictures")
            for at in range(0, len(files), 8):
                it.sends("say " + FENCE + "pictures\\n" + "\\n".join(f"{file} | Page" for file in files[at:at + 8]) + "\\n" + FENCE, 2)
            for file in files[:: max(1, len(files) // 6)]: it.looks(file)
            leaves(many["tabs"]); tells(f"{many['pictures']} pictures")
        if "helpers" in parts:
            begins("helpers")
            many_ = range(many["helpers"])
            script = [f"help h{at} asks Explore | Look at part {at} | {words(luck)}\nhelp h{at} behind" for at in many_]
            for round_ in range(12):
                script += [f"help h{at} ran npm run h{at}x{round_} => {words(luck)}\nhelp h{at} read src/h{at}x{round_}.rs" for at in many_] + ["sleep 700"]
            script += [f"help h{at} done {words(luck)}" for at in many_]
            with n.draws("ten helpers at work", 1): ends("\n".join(script))
            leaves(many["tabs"]); tells(f"{many['helpers']} helpers")
        if "pages" in parts:
            for at in range(many["pages"]): it.opens(f"http://127.0.0.1:{site.server_port}/{at}")
            tells(f"{many['pages']} pages open")
            for _ in range(many["pages"]): n.do("key Cmd+w", rest=0.3)
            tells("pages closed")
        if "rooms" in parts:
            begins("rooms")
            n.do('click ".pane.on .model"', rest=1.5); n.do("key Escape")
            for there in "#find", "#settings", "#control": n.do(f'click "{there}"', rest=2); n.do("key Escape")
            n.do('click ".session .what"', rest=0.5); tells("Inbox and settings")
        if "stream" in parts:
            # Two words alone in a new tab would be looked for on the web (`nova-desk/src/leans.rs`), and nothing here leaves this computer.
            begins("stream")
            with n.draws("an agent writes", 1): it.sends("say Here it comes.\nstream 20", 20)
            tells("an agent wrote")
        time.sleep(min(60, many["rest"])); tells("a minute of rest")
        time.sleep(max(0, many["rest"] - 70)); tells(f"{many['rest'] / 60:g} minutes of rest", True)
        if many["later"]:
            # What goes by its age alone is still there after five minutes.
            time.sleep(many["later"]); tells(f"and {many['later'] / 60:g} minutes more", True)
        if many["alone"]:
            # What the tabs hold goes with them, and what is still there then belongs to nobody.
            leaves(1); time.sleep(20); tells("all tabs but one closed")
            time.sleep(many["alone"]); tells(f"and {many['alone'] / 60:g} minutes later", True)
        (out / "vmmap.txt").write_text(says("vmmap", "--summary", str(n.run.pid)))
    (out / "day.json").write_text(json.dumps({"program": exe.name, "size": many["size"], "callers": callers, "asked": many, "rows": rows}, indent=1))
    print(f"the day left {rows[-1]['average'] - rows[0]['average']:.0f} MB more than there was after the start. Kept in {out}")
    for what in it.missed: print("NOT AS IT SHOULD:", what)
    raise SystemExit(bool(it.missed))


if __name__ == "__main__": main()
