"""What Nova does on Windows while nobody does anything, counted: `starts.py ... --rest`.

One Nova of each program, a pretended agent, and the clocks that people have (the file `at-rest`, `nova-host/src/pretend.rs`):

    front      its window is in front              behind    another window lies over all of it
    away       it is put away (minimised)          shut      it is closed, and its engine goes on
    terminal   a terminal beside it that waits     server    and a server that an agent left running

    ms         milliseconds of one processor, from the cycles that Windows counts for each program
    woken      how often Windows gave a processor to one of its threads
    writes     how often it handed something to the disk or to a pipe, and `KB` how much

Under each stand its threads that were woken most, by the name that they have, with the same two numbers, under a window when
it drew, and under an engine what it wrote into its databases and in which second.
"""
import ctypes, json, os, pathlib, struct, sys, time

import psutil
from hidden import Control, kernel, user, w
from new_pages import Pages

for f, a, r in [
    (kernel.OpenProcess, [w.DWORD, w.BOOL, w.DWORD], w.HANDLE), (kernel.CloseHandle, [w.HANDLE], w.BOOL),
    (kernel.QueryProcessCycleTime, [w.HANDLE, w.LPVOID], w.BOOL), (user.DestroyWindow, [w.HWND], w.BOOL), (user.ShowWindow, [w.HWND, ctypes.c_int], w.BOOL),
    (user.CreateWindowExW, [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD, *[ctypes.c_int] * 4, w.HWND, w.HMENU, w.HINSTANCE, w.LPVOID], w.HWND),
    (kernel.OpenThread, [w.DWORD, w.BOOL, w.DWORD], w.HANDLE), (kernel.QueryThreadCycleTime, [w.HANDLE, w.LPVOID], w.BOOL),
    (kernel.GetThreadDescription, [w.HANDLE, w.LPVOID], ctypes.c_long), (kernel.LocalFree, [w.LPVOID], w.LPVOID),
    (user.PeekMessageW, [w.LPVOID, w.HWND, w.UINT, w.UINT, w.UINT], w.BOOL), (user.DispatchMessageW, [w.LPVOID], w.LPARAM),
]:
    f.argtypes, f.restype = a, r

STATES = ["front", "behind", "away", "shut", "terminal", "server"]
SHOWN = ["ms", "woken", "writes", "KB"]


def cycles(pid):
    handle, many = kernel.OpenProcess(0x1000, False, pid), ctypes.c_uint64()
    if not handle: raise psutil.NoSuchProcess(pid)
    kernel.QueryProcessCycleTime(handle, ctypes.byref(many)); kernel.CloseHandle(handle)
    return many.value


def pace():
    """Cycles in one millisecond, as this program finds them while it works."""
    at, was = time.perf_counter(), cycles(os.getpid())
    while time.perf_counter() - at < 1: pass
    return (cycles(os.getpid()) - was) / (time.perf_counter() - at) / 1000


def counts(it):
    io = it.io_counters()
    return {"ms": cycles(it.pid), "woken": it.num_ctx_switches().voluntary, "writes": io.write_count, "KB": io.write_bytes / 1000}


def threads(pid):
    """Each thread of it: its name, how often it was given a processor, and its cycles."""
    size, needs = 1 << 20, w.ULONG()
    while True:
        room = ctypes.create_string_buffer(size)
        said = ctypes.windll.ntdll.NtQuerySystemInformation(5, room, size, ctypes.byref(needs)) & 0xFFFFFFFF
        if said != 0xC0000004: break
        size *= 2
    if said: raise SystemExit(f"Windows does not say which threads there are: {said:#x}")
    at, all = 0, {}
    while True:
        # SYSTEM_PROCESS_INFORMATION has 256 bytes, and behind it one SYSTEM_THREAD_INFORMATION of 80 for each thread.
        behind, many = struct.unpack_from("<II", room, at)
        if struct.unpack_from("<Q", room, at + 80)[0] == pid:
            for one in range(at + 256, at + 256 + 80 * many, 80):
                tid, woken = struct.unpack_from("<Q", room, one + 48)[0], struct.unpack_from("<I", room, one + 64)[0]
                if not (handle := kernel.OpenThread(0x0800, False, tid)): continue
                name, took = ctypes.c_wchar_p(), ctypes.c_uint64()
                if kernel.GetThreadDescription(handle, ctypes.byref(name)) >= 0: said = name.value; kernel.LocalFree(name)
                kernel.QueryThreadCycleTime(handle, ctypes.byref(took)); kernel.CloseHandle(handle)
                all[tid] = (said or "-", woken, took.value)
        if not behind: return all
        at += behind


def engine(at, window):
    """The one that has this folder in its line and is no window."""
    for it in psutil.process_iter():
        try:
            line = it.cmdline()
            if it.pid != window and it.name().lower().startswith("nova") and any(str(at / "data") in word for word in line): return it
        except psutil.Error: pass
    raise SystemExit("no engine")


def presses(port, *lines):
    say = Control(port)
    for it in lines:
        if not (said := say(it)).get("ok"): raise SystemExit(f"{it}: {said}")
        time.sleep(1.5)


def rest(programs, seconds, states):
    ms, rows = pace(), []
    for program in programs:
        at = program.at / "rest"
        (at / "data").mkdir(parents=True, exist_ok=True)
        for name in ("at-rest", "gh.asked"): (at / "data" / name).touch()
        (at / "data/gh.json").write_text(json.dumps({"data": {"asked": {"nodes": []}, "mine": {"nodes": []}}, "involves": []}))
        win, over = program.start("rest"), None
        time.sleep(10)
        presses(win.port, 'click "#new-tab"', 'click ".pane.on .talk .field"', 'commit "say Hello."', "key Enter")
        for state in states:
            if state == "behind":
                # A plain window of our own, larger than all of it, that nobody moves.
                over = user.CreateWindowExW(8, "STATIC", "over", 0x90000000, -50, -50, 8000, 8000, None, None, None, None)
                if not over: raise SystemExit(f"no window to lie over it: {ctypes.get_last_error()}")
            elif over: user.DestroyWindow(over); over = None
            if state == "away": user.ShowWindow(win.hwnd, 6)
            if state == "shut": win.end(); win.pid = None
            if state in ("terminal", "server"):
                if win.pid is None: win = program.start("rest"); time.sleep(5)
                else: user.ShowWindow(win.hwnd, 9)
            if state == "terminal": presses(win.port, 'click "#new-tab"', 'click "#new-terminal"')
            if state == "server":
                presses(win.port, 'click "#new-tab"', 'click ".pane.on .talk .field"', f'commit "serve {pathlib.Path(sys.executable).as_posix()} -m http.server 0 --bind 127.0.0.1"', "key Enter")
            # Half a minute after the last hand the window itself rests (`window/src/pace.rs`).
            time.sleep(45)
            them = {"engine": engine(at, win.pid), **({"window": psutil.Process(win.pid)} if win.pid else {})}
            had = {who: threads(it.pid) for who, it in them.items()}
            pages, wrote = Pages(at / "data"), []
            began, was = time.time(), {who: counts(it) for who, it in them.items()}
            while time.time() - began < seconds:
                # It has a place on this thread, so this thread has to hear what Windows says to it.
                message = w.MSG()
                while user.PeekMessageW(ctypes.byref(message), None, 0, 0, 1): user.DispatchMessageW(ctypes.byref(message))
                time.sleep(0.5)
                wrote += [f"{time.time() - began:5.1f}  {it}" for it in pages.new()]
            hours = (time.time() - began) / 3600
            for who, it in them.items():
                now = counts(it)
                row = {key: (now[key] - was[who][key]) / hours / (ms if key == "ms" else 1) for key in SHOWN}
                rows.append((state, who, program.name, row))
                print(f"{state:10}{who:8}{program.name:8}" + " ".join(f"{key} {row[key]:,.0f}" for key in SHOWN), flush=True)
                # One that ended meanwhile is in no list, and one that began has all that it did in it.
                each = [(name, woken - had[who].get(tid, (0, 0, 0))[1], took - had[who].get(tid, (0, 0, 0))[2]) for tid, (name, woken, took) in threads(it.pid).items()]
                for name, woken, took in sorted(each, key=lambda it: -it[1])[:6]:
                    if woken: print(f"{'':12}{name[:28]:30}ms {took / hours / ms:,.0f} woken {woken / hours:,.0f}", flush=True)
                if who == "engine":
                    for it in wrote: print(f"{'':12}{it}", flush=True)
                if who == "window":
                    drawn = [float(line.split()[3]) - began for line in program.frames.read_text().splitlines() if line.startswith("frame ")]
                    drawn = [at for at in drawn if 0 <= at < hours * 3600]
                    print(f"{'':12}{len(drawn)} pictures, in the seconds " + " ".join(f"{at:.1f}" for at in drawn), flush=True)
        if win.pid: win.end()
    print(f"\nOne hour in which nobody does anything, counted for {seconds} s each. {len(psutil.pids())} programs ran there.")
    print(f"{'':26}" + "".join(f"{it:>12}" for it in SHOWN))
    for state, who, name, row in sorted(rows, key=lambda it: (states.index(it[0]), it[1], it[2])):
        print(f"{state:10}{who:8}{name:8}" + "".join(f"{row[key]:>12,.0f}" for key in SHOWN))
