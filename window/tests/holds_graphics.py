"""What the graphics of the real window hold, piece by piece: at rest, after use, and as long as nothing moves.

    python3 window/tests/holds_graphics.py <nova-window with harness> [1800x1091]

Nobody sees the window: it lies under the desktop, and draws because the screen is unlocked. MB. `counted` is what the kit
itself knows of (`stats`), by what holds it; the rest comes from the system.
"""
import json, pathlib, re, subprocess, sys, time

sys.path.insert(0, str(pathlib.Path(__file__).parent))
from unseen import Nova, until

exe = pathlib.Path(sys.argv[1]).resolve()
wide, high = (int(it) for it in (sys.argv[2] if len(sys.argv) > 2 else "1800x1091").split("x"))
MB = 1 << 20


def system(pid):
    """Each region of graphics by its size, largest first, and all that counts against the program."""
    said = subprocess.run(["footprint", "-v", str(pid)], capture_output=True, text=True).stdout
    all = []
    for line in said.splitlines():
        got = re.search(r"\[\w+\]\s+(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+(.*(?:graphics|IOSurface).*)", line)
        if got and int(got[2]): all.append((int(got[2]) * 16384 / MB, got[5].strip()))
    whole = re.search(r"phys_footprint: ([\d.]+) (\w+)", said)
    return sorted(all, reverse=True), f"{whole[1]} {whole[2]}"


def tells(nova, name, most=9):
    gpu = nova.does("stats")
    gpu = gpu.get("gpu") or gpu.get("stats", {}).get("gpu")
    mb = lambda n: round(n / MB, 1)
    all, whole = system(nova.run.pid)
    print(f"\n== {name}: {whole}")
    print("  system, private", mb(sum(n for n, k in all if "IOSurface" not in k) * MB), "surfaces", mb(sum(n for n, k in all if "IOSurface" in k) * MB))
    kinds = re.findall(r"^\s*([\d.]+ (?:MB|KB))\s+[\d.]+ \w+\s+[\d.]+ \w+\s+\d+\s+(.+?)\s*$", subprocess.run(["footprint", str(nova.run.pid)], capture_output=True, text=True).stdout, re.M)
    print("  kinds", ", ".join(f"{k} {n}" for n, k in kinds[:7] if "MB" in n))
    print("  largest", [f"{n:.1f} {re.sub(r'Owned physical footprint .unmapped. .graphics.', 'private', k)[:44]}" for n, k in all[:most]])
    print("  allocated", mb(gpu["allocated"] or 0), "counted", mb(gpu["counted"]), {k: mb(gpu[k]) for k in ("recycler", "glyphs", "images", "freeImages")})
    for k in ("root", "scratch", "shown", "hidden"):
        print("   ", k, {a: b if a == "count" else mb(b) for a, b in gpu[k].items() if b})
    for it in gpu["largest"][:most]:
        print("      ", it["px"], "seen" if it["onScreen"] else "hidden", {a: mb(it[a]) for a in ("total", "frames", "pool", "cache", "backdrops", "msaa", "frameData") if it[a]}, str(it["node"])[-90:])
    sys.stdout.flush()


if __name__ == "__main__":
    with Nova(exe, (wide, high)) as nova:
        def says(words, rest):
            nova.do('click ".pane.on .talk .field"', "commit " + json.dumps(words), "key Enter", rest=rest)
        time.sleep(3)
        if "use" in sys.argv:
            nova.do('click "#new-tab"', rest=0.6)
            for n in range(4): says("show", 2)
            for time_ in range(3):
                for _ in range(6):
                    nova.do('click "#settings"', rest=0.4); nova.do("key Escape", rest=0.3)
                    nova.do('click "#new-tab"', rest=0.3); nova.do('click "#control"', rest=0.3)
                nova.steps("fingers", wide // 2, high // 2, -30, 60)
                tells(nova, f"used {time_ + 1}")
            time.sleep(30)
            tells(nova, "30 s after")
            sys.exit()
        time.sleep(3)
        tells(nova, "just open")
        nova.do('click "#new-tab"', rest=0.6)
        for n in range(3): says("show", 2.5)
        tells(nova, "a talk")
        nova.do('click "#settings"', rest=1)
        tells(nova, "the settings are open")
        nova.do("key Escape", rest=1)
        tells(nova, "they are closed")
        nova.do('click "#control"', rest=1.5)
        tells(nova, "the Inbox")
        time.sleep(12)
        tells(nova, "12 s at rest")
        time.sleep(20)
        tells(nova, "32 s at rest")
