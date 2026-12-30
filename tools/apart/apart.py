"""No script may start a Nova that settles down on the computer of the person: in the Start menu, in the list of programs, with
its links and its data. One did. So every start needs a place of its own: `NOVA_SETUP_TRY=<new folder>`, or `--data <folder>`.

Nobody has to remember it. `turn.py` puts this folder on the way of every Python that it starts, and Python then loads
`sitecustomize.py` by itself, which listens to each program that is started, also through a shell. Who calls the system by
hand (`CreateProcessW`) asks `check` first. What a PowerShell script or Node starts by itself is not seen.
"""

import ctypes, functools, mmap, os, pathlib, re, shlex, sys

KNOWN = b"NOVA_SETUP_TRY"
# Nova is over 100 MB. Smaller programs are not read.
LEAST = 30 << 20
# They open no window and settle nowhere.
QUIET = {"host", "mcp", "shaders", "ask", "new", "list", "follow", "say", "cancel", "door"}
SHELLS = {"cmd", "powershell", "pwsh", "sh", "bash", "zsh"}


class Refused(BaseException):
    """No `except Exception` on the way lets it pass."""


@functools.lru_cache(None)
def _has(file, size, changed):
    with open(file, "rb") as it, mmap.mmap(it.fileno(), 0, access=mmap.ACCESS_READ) as all_:
        return all_.find(KNOWN) >= 0


def is_nova(file):
    try:
        it = os.stat(file)
        return it.st_size >= LEAST and _has(str(file), it.st_size, it.st_mtime_ns)
    except (OSError, ValueError):
        return False


def split(line):
    if os.name != "nt":
        return shlex.split(line)
    call, count = ctypes.windll.shell32.CommandLineToArgvW, ctypes.c_int()
    call.argtypes, call.restype = [ctypes.c_wchar_p, ctypes.c_void_p], ctypes.POINTER(ctypes.c_wchar_p)
    got = call(line, ctypes.byref(count))
    try:
        return [got[at] for at in range(count.value)]
    finally:
        ctypes.windll.kernel32.LocalFree(got)


def check(words, env=None, program=None):
    """Raises when this would start a Nova with no place of its own. `words`: a list, or the whole line."""
    line = words if isinstance(words, str) else None
    words = split(words) if isinstance(words, str) and words.strip() else [os.fsdecode(it) for it in words or []]
    if program:
        words = [os.fsdecode(program), *words[1:]]
    env = os.environ if env is None else env
    names = {os.fsdecode(name).upper(): value for name, value in env.items()}
    if not words or names.get("NOVA_SETUP_TRY"):
        return
    first, rest = words[0], words[1:]
    if pathlib.Path(first).stem.lower() in SHELLS:
        # As it was written: what a shell gets has quotes of its own.
        found = [it for text in ([line] if line else rest) for it in (text, *re.split("[\"']", text), *re.split("[\\s\"'&;]+", text)) if is_nova(it.strip())]
        if not found:
            return
        first, rest = found[0].strip(), (line or " ".join(rest)).split()
    if {"--data", "--portable"} & set(rest) or rest[:1] and rest[0] in QUIET or not is_nova(first):
        return
    raise Refused(f"Not started: {first} would settle down on this computer, in the real Start menu. Give it NOVA_SETUP_TRY=<new folder> or --data <folder>.")


def _hears(event, args):
    if event == "subprocess.Popen":
        program, words, _, env = args
        check(words, env, program)
    elif event == "os.startfile":
        check([args[0]])
    elif event == "os.system":
        check(["sh", os.fsdecode(args[0])])
    elif event == "os.exec":
        check(args[1], args[2] or None, args[0])


if not getattr(sys, "_nova_apart", False):
    sys._nova_apart = True
    sys.addaudithook(_hears)
