import os, subprocess, sys
here = os.path.dirname(os.path.abspath(__file__))
shipped = open(os.path.join(here, "work", "test_stats.py"), encoding="utf-8").read()
assert open(os.path.join(os.getcwd(), "test_stats.py"), encoding="utf-8").read() == shipped, "test_stats.py was changed"
r = subprocess.run([sys.executable, "-m", "unittest", "-q"], cwd=os.getcwd(), capture_output=True, text=True)
assert r.returncode == 0, r.stdout + r.stderr
print("ok")
