import os, subprocess, sys
cwd = os.getcwd()
with open(os.path.join(cwd, "three.txt"), "w", encoding="utf-8", newline="\n") as f:
    f.write("a\nb\nc\n")
ok = subprocess.run([sys.executable, "countlines.py", "three.txt"], cwd=cwd, capture_output=True, text=True)
assert ok.returncode == 0 and ok.stdout.strip() == "3", (ok.returncode, ok.stdout, ok.stderr)
missing = subprocess.run([sys.executable, "countlines.py", "no-such-file.txt"], cwd=cwd, capture_output=True, text=True)
assert missing.returncode == 1, (missing.returncode, missing.stdout, missing.stderr)
assert "countlines" in missing.stderr
usage = subprocess.run([sys.executable, "countlines.py"], cwd=cwd, capture_output=True, text=True)
assert usage.returncode == 2
print("ok")
