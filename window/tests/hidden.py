"""The real window on a desktop that nobody sees: start it, press in it, and take a picture of it."""
import ctypes, json, os, pathlib, socket, subprocess, sys, time
from ctypes import wintypes as w
from PIL import Image

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2] / "tools/apart"))
import apart

user, kernel, gdi = (ctypes.WinDLL(n, use_last_error=True) for n in ("user32", "kernel32", "gdi32"))
for f, a, r in [
    (user.CreateDesktopW, [w.LPCWSTR, w.LPVOID, w.LPVOID, w.DWORD, w.DWORD, w.LPVOID], w.HANDLE),
    (user.SetThreadDesktop, [w.HANDLE], w.BOOL), (user.GetWindowRect, [w.HWND, w.LPVOID], w.BOOL),
    (user.GetClientRect, [w.HWND, w.LPVOID], w.BOOL), (user.GetWindowDC, [w.HWND], w.HDC), (user.GetDC, [w.HWND], w.HDC),
    (user.PrintWindow, [w.HWND, w.HDC, w.UINT], w.BOOL), (gdi.CreateCompatibleDC, [w.HDC], w.HDC),
    (gdi.CreateCompatibleBitmap, [w.HDC, ctypes.c_int, ctypes.c_int], w.HBITMAP), (gdi.SelectObject, [w.HDC, w.HANDLE], w.HANDLE),
    (gdi.GetDIBits, [w.HDC, w.HBITMAP, w.UINT, w.UINT, w.LPVOID, w.LPVOID, w.UINT], ctypes.c_int),
    (gdi.DeleteObject, [w.HANDLE], w.BOOL), (gdi.DeleteDC, [w.HDC], w.BOOL), (user.ReleaseDC, [w.HWND, w.HDC], ctypes.c_int),
    (user.PostMessageW, [w.HWND, w.UINT, w.WPARAM, w.LPARAM], w.BOOL), (user.GetDlgItem, [w.HWND, ctypes.c_int], w.HWND),
    (user.SendMessageW, [w.HWND, w.UINT, w.WPARAM, w.LPCWSTR], w.LPARAM), (user.FindWindowExW, [w.HWND, w.HWND, w.LPCWSTR, w.LPCWSTR], w.HWND),
    (user.SetWindowPos, [w.HWND, w.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, w.UINT], w.BOOL),
]:
    f.argtypes, f.restype = a, r

# With `NOVA_SEEN` it is the person's own desktop: only there the screen itself has a say (`smooth_windows.py`).
DESKTOP = "Default" if os.environ.get("NOVA_SEEN") else f"nova-hidden-{os.getpid()}"
if DESKTOP == "Default":
    user.GetThreadDesktop.argtypes, user.GetThreadDesktop.restype = [w.DWORD], w.HANDLE
    _desk = user.GetThreadDesktop(kernel.GetCurrentThreadId())
else:
    _desk = user.CreateDesktopW(DESKTOP, None, None, 0, 0x01FF | 0x000F0000, None)
    assert _desk, ctypes.get_last_error()
    assert user.SetThreadDesktop(_desk), ctypes.get_last_error()
# What is started here gets a log of its own, and not what this program writes to: an engine that stays would hold that open.
for _own in (0, 1, 2):
    try: os.set_inheritable(_own, False)
    except OSError: pass


class Window:
    def __init__(self, words, log, env=None):
        si = subprocess.STARTUPINFO()
        # subprocess has no field for the desktop, so the call is made by hand.
        class SI(ctypes.Structure):
            _fields_ = [("cb", w.DWORD), ("r", w.LPWSTR), ("desk", w.LPWSTR), ("title", w.LPWSTR)] + [(f"d{i}", w.DWORD) for i in range(8)] + \
                [("show", w.WORD), ("r2", w.WORD), ("r3", w.LPVOID), ("i", w.HANDLE), ("o", w.HANDLE), ("e", w.HANDLE)]
        class PI(ctypes.Structure):
            _fields_ = [("p", w.HANDLE), ("t", w.HANDLE), ("pid", w.DWORD), ("tid", w.DWORD)]
        import msvcrt
        self.log = open(log, "wb")
        h = msvcrt.get_osfhandle(self.log.fileno()); os.set_handle_inheritable(h, True)
        s, self.pi = SI(), PI()
        s.cb, s.desk, s.d7 = ctypes.sizeof(SI), DESKTOP, 0x100
        s.o = s.e = h
        for k, v in (env or {}).items(): os.environ[k] = v
        apart.check(words)
        line = ctypes.create_unicode_buffer(subprocess.list2cmdline(words))
        ok = kernel.CreateProcessW(None, line, None, None, True, 0x08000000, None, None, ctypes.byref(s), ctypes.byref(self.pi))
        assert ok, ctypes.get_last_error()
        self.pid, self.hwnd = self.pi.pid, None

    def all(self, unseen=False):
        """Each window that would be seen, or each at all: how large, which one, whose, and its class."""
        got = []
        def each(h, _):
            pid, r, name = w.DWORD(), w.RECT(), ctypes.create_unicode_buffer(99)
            user.GetWindowThreadProcessId(w.HWND(h), ctypes.byref(pid))
            if unseen or user.IsWindowVisible(w.HWND(h)):
                user.GetClientRect(h, ctypes.byref(r)); user.GetClassNameW(w.HWND(h), name, 99)
                got.append((r.right * r.bottom, h, pid.value, name.value))
            return True
        user.EnumDesktopWindows(w.HANDLE(_desk), ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)(each), 0)
        return sorted(got, reverse=True)

    def find(self, most=60):
        end = time.time() + most
        while time.time() < end:
            for size, self.hwnd, pid, _ in self.all():
                if pid == self.pid and size > 10000: return self
            time.sleep(0.02)
        raise SystemExit("no window")

    def shot(self, to=None, by_itself=False):
        """What Windows keeps of the window, which has what the graphics card drew. Of an old window that lacks what was drawn last,
        so that one is asked to draw itself."""
        r = w.RECT(); user.GetWindowRect(self.hwnd, ctypes.byref(r))
        wide, high = r.right - r.left, r.bottom - r.top
        dc = user.GetDC(None); mem = gdi.CreateCompatibleDC(dc); bmp = gdi.CreateCompatibleBitmap(dc, wide, high)
        old = gdi.SelectObject(mem, bmp)
        assert user.PrintWindow(self.hwnd, mem, 0 if by_itself else 2)
        head = (ctypes.c_uint32 * 10)(40, wide, (-high) & 0xFFFFFFFF, 1 | 32 << 16, 0, 0, 0, 0, 0, 0)
        bits = ctypes.create_string_buffer(wide * high * 4)
        gdi.SelectObject(mem, old)
        gdi.GetDIBits(mem, bmp, 0, high, bits, head, 0)
        gdi.DeleteObject(bmp); gdi.DeleteDC(mem); user.ReleaseDC(None, dc)
        im = Image.frombuffer("RGB", (wide, high), bits, "raw", "BGRX", 0, 1).copy()
        if to: im.save(to)
        return im

    def post(self, message, wp, x, y):
        user.PostMessageW(self.hwnd, message, wp, (y << 16) | (x & 0xFFFF))

    def press(self, x, y):
        for m, held in ((0x200, 0), (0x201, 1), (0x202, 0)):
            self.post(m, held, x, y); time.sleep(0.05)

    def wheel(self, x, y, by):
        """Below nothing it goes down. This message has its place on the screen."""
        self.post(0x200, 0, x, y); time.sleep(0.05)
        at = w.POINT(x, y); user.ClientToScreen(self.hwnd, ctypes.byref(at))
        self.post(0x20A, (by & 0xFFFF) << 16, at.x, at.y)

    def end(self):
        """Closes it as a person does, and says with which code it ended: 0 when all was well."""
        user.PostMessageW(self.hwnd, 0x10, 0, 0)
        if kernel.WaitForSingleObject(w.HANDLE(self.pi.p), 8000): kernel.TerminateProcess(w.HANDLE(self.pi.p), 1)
        code = w.DWORD(); kernel.GetExitCodeProcess(w.HANDLE(self.pi.p), ctypes.byref(code))
        return code.value


class Control:
    def __init__(self, port, most=60):
        end = time.time() + most
        while True:
            try: self.s = socket.create_connection(("127.0.0.1", port), 30); break
            except OSError:
                if time.time() > end: raise
                time.sleep(0.05)
        self.f = self.s.makefile("rwb")

    def __call__(self, line):
        self.f.write((line + "\n").encode()); self.f.flush()
        return json.loads(self.f.readline())
