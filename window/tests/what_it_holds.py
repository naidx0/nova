"""Where the memory of the real window and its engine goes: at rest, with a long talk open, while an agent writes, and after.

    python3 window/tests/what_it_holds.py <nova-window> [turns=60] [size=1280x800] [store=large] [pictures=24] [callers] [beside=<dylib>] [env:NAME=value]

With `store=large` on what some weeks of work leave behind (`large_store.py`), its longest talk open. `pictures`: so many of a
whole screen stand in a talk before, and another tab is in front. The goals for "at rest" count with that store.

"Just opened" is after 15 s. "At rest" is the average of a minute, after nobody touched the window for 40 s, and beside it stands the
most that it was in it: once a minute it draws, and has more for a moment. Lines that begin with HOLDS say both with the store.

By what the system calls it (`footprint`), in MB that count against the program. `callers` starts it so that it remembers who
asked for each piece, which makes the numbers larger, and says what of the heap is for fonts, pictures, SQLite and so on
(`FOR`), and which places in the code ask for most. So it takes two runs: one without it for how much, one with it for what. Nobody sees the window: a
real screen has one more picture of it, and glass over other windows is not there. The agent pretends.
"""
import atexit, ctypes, functools, json, os, pathlib, re, shutil, struct, subprocess, sys, time

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import unseen
from unseen import Nova, until

unseen.measures()
exe = pathlib.Path(sys.argv[1]).resolve()
turns = next((int(it[6:]) for it in sys.argv if it.startswith("turns=")), 60)
size = tuple(map(int, next((it[5:] for it in sys.argv if it.startswith("size=")), "1280x800").split("x")))
large = "store=large" in sys.argv
pictures = next((int(it[9:]) for it in sys.argv if it.startswith("pictures=")), 0)
if pictures and not large: raise SystemExit("the pictures are those of the large store")
# More answers than three are not all in sight, and what is far out of sight is not in the tree to be counted.
if not 0 <= pictures <= 24: raise SystemExit("pictures: 0 to 24")
callers = {"MallocStackLogging": "lite"} if "callers" in sys.argv else {}
# A library of one's own beside ours, for a trial before anything is built.
for it in sys.argv:
    if it.startswith("env:"): callers |= [it[4:].split("=", 1)]
    if it.startswith("beside="): callers["DYLD_INSERT_LIBRARIES"] = f"{unseen.helper()}:{it[7:]}"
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
    of, said = unseen.kinds(pid); (to / name).write_text(said)
    return of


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
data, store = to / "store", "an empty store"
atexit.register(shutil.rmtree, data, ignore_errors=True)
if large:
    import large_store
    store = large_store.make(exe, data); print(store, file=sys.stderr, flush=True)
# The pretend engine looks for mail ten times a second, and a real one every two minutes. With this it does as the real one.
data.mkdir(exist_ok=True); (data / "seldom").touch()
with Nova(exe, size, data=data, **{**unseen.INSTALLED, **callers}) as n:
    def engine():
        lines = [it.split(None, 1) for it in says("ps", "-axww", "-o", "pid=,command=").splitlines()]
        found = [pid for pid, line in lines if line.removesuffix(" --pretend").endswith(f" host {n.data}") and int(pid) != n.run.pid]
        if len(found) != 1: raise SystemExit(f"NOT MEASURED: {len(found)} engines where there is one")
        return found[0]

    def tells(name):
        both = [("window", n.run.pid), ("engine", engine())]
        for who, pid in both:
            work[who].append((name, *worked(pid)))
            seen.append((name, who, parts(pid, f"{name}-{who}")))
        if "callers" in sys.argv:
            for who, pid in both:
                said = says("malloc_history", str(pid), "-allBySize"); (to / f"{name}-{who}-pieces").write_text(said)
                held.append((name, who, said))
        (to / f"{name}-vmmap").write_text(says("vmmap", "--summary", str(n.run.pid)))
        print(name, file=sys.stderr, flush=True)

    def sends(words):
        n.do('click ".pane.on .talk .field"', "commit " + json.dumps(words), "key Enter", rest=0.05)

    def rests():
        """Nobody touches it, and nobody asks it anything, for that is a touch too. A whole minute, so that the picture that it
        draws in each is in every run."""
        time.sleep(40); looks, until_, first = [], time.time() + 60, engine()
        whole = lambda pid: (lambda it: (sum(mb for kind, mb in it.items() if kind != "TOTAL"), it))(unseen.kinds(pid)[0])
        while time.time() < until_: looks.append((whole(n.run.pid), whole(first))); time.sleep(0.2)
        if engine() != first: raise SystemExit("NOT MEASURED: the engine began anew")
        (to / "minute.json").write_text(json.dumps(looks))
        tells("at rest")
        average = lambda all_: {kind: sum(it.get(kind, 0) for it in all_) / len(all_) for kind in set().union(*all_)}
        # What `tells` saw of these is one look, and that a moment later.
        seen[:] = [it for it in seen if it[0] != "at rest"]
        for at, who in enumerate(("window", "engine")): seen.append(("at rest", who, average([look[at][1] for look in looks])))
        window, host = [[look[at][0] for look in looks] for at in (0, 1)]
        a, b = sum(window) / len(window), sum(host) / len(host)
        # Said at once: what goes wrong later takes nothing from it.
        print(f"HOLDS at rest: window {a:.1f}, at most {max(window):.1f}, engine {b:.1f}, together {a + b:.1f} MB; {size[0]}x{size[1]}, {store}" + f", {pictures} pictures shown" * bool(pictures), flush=True)

    # A store that this Nova does not take leaves another page in front.
    if large and not until(lambda: n.has(".pane.on .answer"), 30): raise SystemExit("NOT MEASURED: the long talk of the store is not in front")
    time.sleep(15); tells("just opened")
    if pictures:
        # Those with the most dots, eight in an answer. Their names go up in the order in which they were made.
        dots = lambda it: (struct.unpack(">II", it.open("rb").read(24)[16:]), it.name)
        all_ = sorted((data / "seen").iterdir(), key=dots)[-pictures:]
        n.do('click "#new-tab"')
        with n.draws("pictures"):
            for at in range(0, pictures, 8):
                sends("say " + "\x60" * 3 + "pictures\\n" + "\\n".join(f"{it} | Page" for it in all_[at:at + 8]) + "\\n" + "\x60" * 3)
                # One that can be pressed was read. One that is gone never can.
                there = lambda: len(n.all(".pane.on .part-open")) - len(n.all(".pane.on .part-open[disabled]"))
                if not until(lambda: there() == min(at + 8, pictures), 20): raise SystemExit(f"NOT MEASURED: {there()} pictures of {min(at + 8, pictures)} came")
                time.sleep(2)
        n.do('click "#new-tab"')
    rests()
    n.do('click "#new-tab"')
    for at in range(turns):
        words = f"Answer number {at}. " + "It goes on for some lines, with **bold** words and `code`. " * 12
        sends("say " + words + "\\n\\n\x60\x60\x60rust\\nfn main() {\\n    println!(\"" + str(at) + "\");\\n}\\n\x60\x60\x60")
        if not until(lambda: f"Answer number {at}." in n.text(".pane.on .answer"), 15): raise SystemExit(f"answer {at} did not come")
    time.sleep(8); tells("a long talk")
    with n.draws("an agent writes"): sends("stream 25"); time.sleep(20)
    tells("an agent writes")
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
print("kept in", to)
