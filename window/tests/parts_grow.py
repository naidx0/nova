"""What the window itself holds while pages come and go, by what it is: the heap, files that run in it, pieces for the card.

    python window/tests/starts.py <nova-window.exe with --features measure> --grows [--rounds 1]

One program goes through a few moments. After each stands what came and went since the one before, in MB (1,000,000 bytes):

    asked    pieces of memory that only the window has, by how large they are. `private` counts them
    files    what lies in RAM of each file that is open in it, its code above all. A part of `uss`
    card     what the kit says that it has on the graphics card. Without one it lies in the RAM of the window
"""
import collections, json, time

import psutil

from hidden import Control
from parts_hold import Site
from who_asks import Trace

MB = 1e6


def takes(pid):
    from starts import pieces
    run = psutil.Process(pid)
    is_ = run.memory_full_info()
    asked = {(it[4], it[1]): (it[0], it[2], it[3][:16].hex()) for it in pieces(pid, True)}
    files = {it.path.rsplit("\\", 1)[-1].lower(): it.rss for it in run.memory_maps(grouped=True)}
    return {"own": is_.uss, "reserved": is_.private, "asked": asked, "files": files, "threads": run.num_threads()}


def says(name, was, now, stats):
    print(f"\nGROWS {name}: own {now['own'] / MB:.1f}, reserved {now['reserved'] / MB:.1f}, {now['threads']} threads"
          + (f"; since before own {(now['own'] - was['own']) / MB:+.1f}, reserved {(now['reserved'] - was['reserved']) / MB:+.1f}" if was else ""))
    print(f"      the card: {json.dumps(stats.get('gpu'))[:900]}, images {stats.get('images')}, nodes {stats.get('nodes')}")
    if not was: return
    came = [(now["asked"][it], it) for it in now["asked"].keys() - was["asked"].keys()]
    went = [was["asked"][it] for it in was["asked"].keys() - now["asked"].keys()]
    grew = [(now["asked"][it][0] - was["asked"][it][0], it) for it in now["asked"].keys() & was["asked"].keys()]
    print(f"      asked: {len(came)} pieces came with {sum(it[0][0] for it in came) / MB:.1f}, {len(went)} went with {sum(it[0] for it in went) / MB:.1f}, those that stayed grew by {sum(it[0] for it in grew) / MB:.1f}")
    for (size, may, begins), (_, kind) in sorted(came, reverse=True)[:14]: print(f"        + {size / MB:7.2f} {kind}, may {may:#x}, begins with {begins}")
    for size, may, begins in sorted(went, reverse=True)[:8]: print(f"        - {size / MB:7.2f}, may {may:#x}, begins with {begins}")
    for size, (at, kind) in sorted(grew, reverse=True)[:5]:
        if size > 200_000: print(f"        ^ {size / MB:7.2f} {kind}, {now['asked'][at, kind][0] / MB:.2f} now")
    files = {it: now["files"].get(it, 0) - was["files"].get(it, 0) for it in now["files"].keys() | was["files"].keys()}
    print(f"      files: {sum(files.values()) / MB:+.1f}")
    for it, size in sorted(files.items(), key=lambda it: -abs(it[1]))[:14]:
        if abs(size) > 150_000: print(f"        {size / MB:+7.2f} {it}{'' if it in was['files'] else ' (new)'}")


def main(program, rounds, port, exe):
    from starts import ends
    for turn in range(rounds):
        # What Windows writes down makes it slower and not larger.
        trace = Trace(program.at)
        win = program.start(f"grows-{turn}")
        try:
            line, was = Control(win.port), None
            def does(*words, rest=0.3):
                for it in words:
                    if not (said := line(it)).get("ok"): raise SystemExit(f"{it.split()[0]}: it was not done, {str(said.get('error'))[:200]}")
                    time.sleep(rest)
            def look(name):
                nonlocal was
                now, stats = takes(win.pid), line("stats")
                says(f"run {turn + 1}, {name}", was, now, stats.get("stats") or stats)
                was = now
                trace.mark(name)
            def opens(n):
                name = f"grows-{turn}-{n}"
                does('click "#new-tab"', 'click "#new-page"', f'type "http://made-up-{n}.localhost:{port}/page/{name}"', "key Enter", rest=0.15)
                end = time.time() + 40
                while name not in Site.beats:
                    if time.time() > end: raise SystemExit(f"page {n + 1} never came")
                    time.sleep(0.05)
            tabs = lambda: [it for it in line("tree .tab").get("nodes") or [] if "made-up-" in str(it) or "Made up" in str(it)]
            time.sleep(20)
            look("after the start")
            time.sleep(20)
            look("and nothing done")
            does('click "#new-tab"', rest=6)
            look("a new tab, and with it the empty page")
            opens(0)
            time.sleep(6)
            look("one page")
            opens(1)
            time.sleep(6)
            look("two pages")
            for n in (2, 3, 4): opens(n)
            time.sleep(6)
            look("five pages")
            does('click "#new-tab"', rest=35)
            look("out of sight and asleep")
            for it in reversed(tabs()): does(f'click "#{it["id"]}" middle')
            time.sleep(6)
            look("closed")
            time.sleep(60)
            look("closed, a minute later")
            trace.tells(win.pid, exe)
        finally: ends(win.at)
