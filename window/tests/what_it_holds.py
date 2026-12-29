"""Where the memory of the real window and its engine goes: at rest, with a long talk open, while an agent writes, and after.

    python3 window/tests/what_it_holds.py <nova-window> [turns=60] [callers] [beside=<dylib>] [env:NAME=value]

By what the system calls it (`footprint`), in MB that count against the program. `callers` starts it so that it remembers who
asked for each piece, which makes the numbers larger, and says what of the heap is for fonts, pictures, SQLite and so on
(`FOR`), and which places in the code ask for most. So it takes two runs: one without it for how much, one with it for what. Nobody sees the window: a
real screen has one more picture of it, and glass over other windows is not there. The agent pretends.
"""
import ctypes, functools, json, os, pathlib, re, subprocess, sys, time

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import unseen
from unseen import Nova, until

unseen.awake = lambda: None
os.environ.setdefault("NOVA_UNSEEN_LOCKED", "draws")
exe = pathlib.Path(sys.argv[1]).resolve()
turns = next((int(it[6:]) for it in sys.argv if it.startswith("turns=")), 60)
callers = {"MallocStackLogging": "lite"} if "callers" in sys.argv else {}
# A library of one's own beside ours, for a trial before anything is built.
for it in sys.argv:
    if it.startswith("env:"): callers |= [it[4:].split("=", 1)]
    if it.startswith("beside="): callers["DYLD_INSERT_LIBRARIES"] = f"{unseen.helper()}:{it[7:]}"
UNITS = {"B": 1e-6, "KB": 1 / 1024, "MB": 1, "GB": 1024}
to = pathlib.Path(f"/tmp/nova-holds-{os.getpid()}"); to.mkdir()


libproc = ctypes.CDLL("/usr/lib/libproc.dylib")


def worked(pid):
    """Millions of instructions and cycles so far."""
    room = (ctypes.c_uint64 * 64)()
    libproc.proc_pid_rusage(int(pid), 4, ctypes.byref(room))
    return room[31] / 1e6, room[32] / 1e6


def says(*words): return subprocess.run(words, capture_output=True, text=True).stdout


def parts(pid, name):
    """What counts against the program, by kind."""
    said = says("footprint", str(pid)); (to / name).write_text(said)
    line = r"^\s*([\d.]+) (B|KB|MB|GB)\s+[\d.]+ (?:B|KB|MB|GB)\s+[\d.]+ (?:B|KB|MB|GB)\s+\d+\s+(.+?)\s*$"
    return {kind: float(n) * UNITS[unit] for n, unit, kind in re.findall(line, said, re.M)}


# What the heap is for, by the names in the way that led to a piece. The first that fits counts, so the narrow ones come first.
FOR = [("SQLite", r"sqlite3|rusqlite"), ("fonts and their letters", r"stencil_text|swash|skrifa|harfrust|rustybuzz|CTFont|TFont|FontSystem|glyph"),
       ("pictures and signs", r"stencil_image|stencil_svg|stencil_icons|\bpng|jpeg|ImageIO|CGImage|decode"),
       ("web pages", r"WebKit|WebCore|JavaScriptCore|nova_pages"),
       ("graphics", r"stencil_gfx|wgpu|naga|Metal|MTL|AGX|IOSurface|QuartzCore|CA::"),
       ("colours of code", r"stencil_highlight|syntect|tree_sitter"),
       ("style and layout", r"stencil_ui::(style|layout|css|text)|stencil_css|stencil_layout"),
       ("the interface", r"stencil_\w+"), ("the desk and the talk", r"nova_desk|nova_model|nova_link"),
       ("the engine", r"nova_host|nova_agents|nova_store|nova_brain|tokio"), ("Nova's window", r"nova_window|nova_\w+"),
       ("the system", r"AppKit|HIToolbox|CoreFoundation|Foundation|dyld|libobjc|libsystem|libdispatch|CoreText|SkyLight")]
# No places of their own: those that every piece goes through.
WAYS = r"alloc::|hashbrown|core::|std::|stencil_thread|.*(malloc|realloc|calloc|Malloc|Realloc|block_invoke)|__rust|start|main$|_dispatch|_pthread"


@functools.cache
def plain(name):
    """`_RNvNtCsdrv41u98YtQ_11stencil_gfx3gpu3new` is `stencil_gfx::gpu::new`."""
    at = name.find("_R")
    if at < 0: return name
    it, all_ = re.sub(r"(?<=[A-Za-z_])C?s[0-9A-Za-z]*_(?=\d)", "", name[at + 2:]), []
    while found := re.search(r"([1-9]\d*)_?", it):
        long = int(found[1]); word = it[found.end():found.end() + long]
        if len(word) == long and re.fullmatch(r"[A-Za-z_]\w*", word): all_.append(word); it = it[found.end() + long:]
        else: it = it[found.end():]
    return "::".join(all_) or name


def pieces(said):
    """(bytes, the way that led to them, from the outside in) of all that is alive in the heap. Room that was only reserved, as
    a web page does with 4 GB and each thread with its stack, is no piece: it does not end in the heap's own code."""
    line = r"^\s*\d+ calls? for (\d+) bytes:\s*(.+)$"
    all_ = [(int(n), way.split(" | ")) for n, way in re.findall(line, said, re.M)]
    return [(n, [plain(it.strip()) for it in way]) for n, way in all_ if "libsystem_malloc" in way[-1]]


def heap(all_):
    """By what it is for, and by the place in the code nearest to the piece, in MB."""
    for_, places = {}, {}
    for n, way in all_:
        whole = " | ".join(way)
        name = next((name for name, it in FOR if re.search(it, whole)), "nobody known")
        for_[name] = for_.get(name, 0) + n / 1048576
        own = next((it for it in reversed(way) if re.search(r"stencil_|nova_|sqlite3", it) and not re.match(WAYS, it)), way[-1])
        own = re.sub(r"::h[0-9a-f]{16}|\(in [^)]*\)|\+ \d+|0x[0-9a-f]+", "", own).strip()[:110]
        places[(name, own)] = places.get((name, own), 0) + n / 1048576
    return for_, places


def test():
    """A planted piece of each kind is found, and one that nobody knows is not given to somebody."""
    ways = {"SQLite": "start | nova_store::open | sqlite3_open_v2 | malloc", "fonts and their letters": "start | stencil_text::shape::run | malloc",
            "the interface": "start | stencil_kit::menu | malloc", "nobody known": "start | odd | malloc", "the engine": "start | nova_host::run | malloc"}
    for_, places = heap([(1048576, way.split(" | ")) for way in ways.values()])
    assert for_ == dict.fromkeys(ways, 1.0), for_
    assert plain("(nova-window) _RNvNtNtNtCsdrv41u98YtQ_11stencil_gfx3gpu5metal8pipeline10newest_msl") == "stencil_gfx::gpu::metal::pipeline::newest_msl"
    said = "1 call for 4294967296 bytes: start | (libsystem_kernel.dylib) mmap\n2 calls for 64 bytes: start | (libsystem_malloc.dylib) malloc\n"
    assert [n for n, _ in pieces(said)] == [64], pieces(said)
    assert ("the interface", "stencil_kit::menu") in places and ("nobody known", "malloc") in places, places


test()
held = []
seen, work = [], {"window": [], "engine": []}
with Nova(exe, **callers) as n:
    def tells(name):
        engine = says("pgrep", "-f", f"host.*{n.data}").split()
        for who, pid in [("window", n.run.pid), *(("engine", it) for it in engine)]:
            work[who].append((name, *worked(pid)))
            seen.append((name, who, parts(pid, f"{name}-{who}")))
        if "callers" in sys.argv:
            for who, pid in [("window", n.run.pid), *(("engine", it) for it in engine)]:
                said = says("malloc_history", str(pid), "-allBySize"); (to / f"{name}-{who}-pieces").write_text(said)
                held.append((name, who, said))
        (to / f"{name}-vmmap").write_text(says("vmmap", "--summary", str(n.run.pid)))
        print(name, file=sys.stderr, flush=True)

    def sends(words):
        n.do('click ".pane.on .talk .field"', "commit " + json.dumps(words), "key Enter", rest=0.05)

    time.sleep(15); tells("at rest")
    n.do('click "#new-tab"')
    for at in range(turns):
        words = f"Answer number {at}. " + "It goes on for some lines, with **bold** words and `code`. " * 12
        sends("say " + words + "\\n\\n\x60\x60\x60rust\\nfn main() {\\n    println!(\"" + str(at) + "\");\\n}\\n\x60\x60\x60")
        if not until(lambda: f"Answer number {at}." in n.text(".pane.on .answer"), 15): raise SystemExit(f"answer {at} did not come")
    time.sleep(8); tells("a long talk")
    sends("stream 25"); time.sleep(20); tells("an agent writes")
    time.sleep(25); tells("20 s after")
    (to / "log").write_text(n.log())

names = list(dict.fromkeys(name for name, _, _ in seen))
for who in ("window", "engine"):
    of = {name: next((it for at, w, it in seen if (at, w) == (name, who)), {}) for name in names}
    print(f"\n| {who}, MB | " + " | ".join(names) + " |\n|---|" + "---:|" * len(names))
    print("| **all** | " + " | ".join(f"{sum(v for k, v in it.items() if k != 'TOTAL'):.1f}" for it in of.values()) + " |")
    kinds = sorted({k for it in of.values() for k in it if k != "TOTAL"}, key=lambda k: -max(it.get(k, 0) for it in of.values()))
    for kind in kinds[:16]: print(f"| {kind} | " + " | ".join(f"{it.get(kind, 0):.1f}" for it in of.values()) + " |")
for who in ("window", "engine"):
    of = {name: heap(pieces(next((it for at, w, it in held if (at, w) == (name, who)), ""))) for name in names}
    if not any(it[0] for it in of.values()): continue
    for n, what, most in ((0, "what the heap is for", 20), (1, "who asked for it", 25)):
        kinds = sorted({k for it in of.values() for k in it[n]}, key=lambda k: -max(it[n].get(k, 0) for it in of.values()))
        print(f"\n| {who}, {what}, MB | " + " | ".join(names) + " |\n|---|" + "---:|" * len(names))
        if not n: print("| **all** | " + " | ".join(f"{sum(it[n].values()):.1f}" for it in of.values()) + " |")
        for kind in kinds[:most]: print(f"| {kind if not n else ': '.join(kind)} | " + " | ".join(f"{it[n].get(kind, 0):.2f}" for it in of.values()) + " |")
for who, all_ in work.items():
    print(f"\n{who}, millions of instructions and cycles until then: " + ", ".join(f"{name} {i:.0f} {c:.0f}" for name, i, c in all_))
print("\nkept in", to)
