#!/usr/bin/env python3
"""Local deterministic commands for seqd brief settlement tests."""
import sys
import time

mode = sys.argv[1]
if mode == "pass":
    print("fixture passed")
elif mode == "fail":
    print("fixture failed")
    raise SystemExit(7)
elif mode == "timeout":
    time.sleep(3)
elif mode == "output-limit":
    print("x" * 100_000)
else:
    raise SystemExit(2)
