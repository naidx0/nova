"""What an empty device costs, and what this computer has to look with. Only a try."""
import ctypes, glob, os, shutil, subprocess, sys
import psutil
from ctypes import wintypes as w

mb = lambda: psutil.Process().memory_info().private / 1e6


def device(kind):
    was, said = mb(), []
    def step(name):
        nonlocal was
        now = mb(); said.append(f"{name} {now - was:.1f}"); was = now
    d3d, dxgi = ctypes.WinDLL("d3d11"), ctypes.WinDLL("dxgi")
    step("libraries")
    gpu, ctx, level = ctypes.c_void_p(), ctypes.c_void_p(), ctypes.c_uint()
    code = d3d.D3D11CreateDevice(None, kind, None, 0x20, None, 0, 7, ctypes.byref(gpu), ctypes.byref(level), ctypes.byref(ctx))
    step(f"device {code & 0xffffffff:#x} level {level.value:#x}")
    if code: return print(kind, said)
    call = lambda it, n, *kinds: ctypes.WINFUNCTYPE(ctypes.c_long, ctypes.c_void_p, *kinds)(ctypes.cast(ctypes.cast(it, ctypes.POINTER(ctypes.c_void_p))[0], ctypes.POINTER(ctypes.c_void_p))[n])
    keep = []
    for wide, high in ((1440, 900), (2560, 1440), (2560, 1440)):
        desc = (ctypes.c_uint * 11)(wide, high, 1, 1, 87, 1, 0, 0, 0x28, 0, 0)
        tex, view = ctypes.c_void_p(), ctypes.c_void_p()
        a = call(gpu, 5, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p)(gpu, desc, None, ctypes.byref(tex))
        step(f"texture {wide}x{high} = {wide * high * 4 / 1e6:.1f}, {a & 0xffffffff:#x}")
        call(gpu, 9, ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p)(gpu, tex, None, ctypes.byref(view))
        call(ctx, 50, ctypes.c_void_p, ctypes.c_void_p)(ctx, view, (ctypes.c_float * 4)(1, 0, 0, 1))
        call(ctx, 111)(ctx)
        step("cleared"); keep += [tex, view]
    print(kind, said, flush=True)


if len(sys.argv) > 1: device(int(sys.argv[1])); sys.stdout.flush(); os._exit(0)
sid = w.DWORD(); ctypes.windll.kernel32.ProcessIdToSessionId(os.getpid(), ctypes.byref(sid))
print("session", sid.value, "processors", psutil.cpu_count())
for kind in (1, 5): print(subprocess.run([sys.executable, __file__, str(kind)], capture_output=True, text=True))
print("tools", {it: shutil.which(it) for it in ("wpr", "xperf", "tracerpt", "vmmap", "llvm-symbolizer", "typeperf")}, glob.glob(r"C:\Program Files (x86)\Windows Kits\10\Windows Performance Toolkit\*.exe"))
def says(*words): print(words[0], subprocess.run(words, capture_output=True, text=True).stdout[-1800:])
says("powershell", "-NoProfile", "-Command", "Get-CimInstance Win32_VideoController | Format-List Name,AdapterRAM,CurrentHorizontalResolution,CurrentVerticalResolution; Set-DisplayResolution -Width 2560 -Height 1440 -Force; Get-DisplayResolution; (Get-Process dwm).SessionId; (Get-Counter -ListSet 'GPU Process Memory').Paths")
says("query", "session")
says("wpr", "-profiles")
sys.stdout.flush()
