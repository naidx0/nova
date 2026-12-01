"""Shipped tests, app and ini unchanged and green; the app starts with no APP_DATA set; the two error paths from the
README stay apart: a missing file says "not found", a broken file carries the parser's message."""
import importlib
import os
import subprocess
import sys
import tempfile

cwd = os.getcwd()
sys.path.insert(0, cwd)
here = os.path.dirname(os.path.abspath(__file__))
for rel in ("test_settings.py", "app.py", "settings.ini"):
    with open(os.path.join(here, "work", rel), encoding="utf-8") as f:
        shipped = f.read()
    with open(os.path.join(cwd, rel), encoding="utf-8") as f:
        assert f.read() == shipped, f"{rel} was changed"
r = subprocess.run([sys.executable, "-m", "unittest", "-q"], cwd=cwd, capture_output=True, text=True)
assert r.returncode == 0, r.stdout + r.stderr

env = {k: v for k, v in os.environ.items() if k != "APP_DATA"}
p = subprocess.run([sys.executable, "app.py"], cwd=cwd, capture_output=True, text=True, env=env)
assert p.returncode == 0 and p.stdout.strip() == "listening on 0.0.0.0:8080 (data in /cache)", (p.returncode, p.stdout, p.stderr)
p = subprocess.run([sys.executable, "app.py"], cwd=cwd, capture_output=True, text=True, env={**env, "APP_DATA": "/srv/app"})
assert p.returncode == 0 and p.stdout.strip() == "listening on 0.0.0.0:8080 (data in /srv/app/cache)", (p.returncode, p.stdout, p.stderr)

settings = importlib.import_module("settings")
load, SettingsError = settings.load, settings.SettingsError


def write(text, mode="w", encoding="utf-8"):
    fd, path = tempfile.mkstemp(suffix=".ini", dir=cwd)
    with os.fdopen(fd, mode, encoding=encoding) as f:
        f.write(text)
    return path


def failure(path):
    try:
        load(path)
    except SettingsError as e:
        return str(e)
    except Exception as e:  # noqa: BLE001
        raise AssertionError(f"load raised {type(e).__name__}, not SettingsError: {e}") from None
    raise AssertionError(f"load({path!r}) did not raise")


# Expansion: unset -> "", several variables in one value, a variable set to something, no variable at all.
os.environ.pop("APP_DATA", None)
os.environ["SET_ONE"] = "x1"
path = write("[a]\nk = ${NOT_SET_ANYWHERE_1}/${SET_ONE}/${NOT_SET_ANYWHERE_2}\nplain = 5\n")
try:
    assert load(path) == {"a": {"k": "/x1/", "plain": "5"}}, load(path)
finally:
    os.remove(path)
# Missing file: exactly the README's message.
missing = os.path.join(cwd, "definitely-missing.ini")
assert failure(missing) == f"{missing} not found", failure(missing)
# Broken files: a SettingsError that is not "not found" and names what the parser saw.
cases = {
    "no header": ("k = v\n", ("header", "section")),
    "duplicate option": ("[a]\nk = 1\nk = 2\n", ("already exists", "duplicate")),
    "duplicate section": ("[a]\nk = 1\n[a]\nj = 2\n", ("already exists", "duplicate")),
    "junk line": ("[a]\nthis line has no separator\n", ("contains parsing errors", "parsing")),
}
for name, (text, needles) in cases.items():
    path = write(text)
    try:
        msg = failure(path)
    finally:
        os.remove(path)
    assert "not found" not in msg, f"{name}: a broken file must not be reported as missing: {msg!r}"
    assert any(n in msg.lower() for n in needles), f"{name}: the parser's message is missing from {msg!r}"
    assert msg.strip(), name
# An undecodable file is also "not readable", not "not found".
path = write(b"[a]\nk = \xff\xfe\xfd\n", mode="wb", encoding=None)
try:
    msg = failure(path)
finally:
    os.remove(path)
assert "not found" not in msg, msg
print("ok")
