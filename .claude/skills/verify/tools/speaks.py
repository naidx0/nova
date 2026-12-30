#!/usr/bin/env python3
"""Speaks to a running Nova as its window does: a frame is four bytes of length, low first, and that much JSON.
   speaks.py <data folder> project <name> <folder>     what a person does with "Add a project"
   speaks.py <data folder> do '<JSON of an Act>'       any act of the window, as `Act` in crates/nova-model/src/act.rs has it
   speaks.py <data folder> watch [seconds]             each row and change, one line of JSON each
Ends with 0 when Nova did it, 1 with its reason when not."""
import json, os, socket, sys, time, uuid

def line(folder):
    s = socket.socket(socket.AF_UNIX); s.settimeout(10); s.connect(os.path.join(folder, "host.sock")); return s

def say(s, words):
    b = json.dumps(words).encode(); s.sendall(len(b).to_bytes(4, "little") + b)

def exactly(s, n):
    got = b""
    while len(got) < n:
        more = s.recv(n - len(got))
        if not more: sys.exit("Nova ended the line")
        got += more
    return got

def hears(s): return json.loads(exactly(s, int.from_bytes(exactly(s, 4), "little")))

def main(folder, what, *rest):
    s = line(folder)
    say(s, {"hello": {"protocol": 1, "window": "verify"}})
    if what == "watch":
        say(s, {"watch": {"since": None}}); end = time.time() + float((rest or ["3"])[0])
        try:
            while time.time() < end:
                s.settimeout(max(0.05, end - time.time())); print(json.dumps(hears(s)), flush=True)
        except TimeoutError: pass
        return 0
    act = json.loads(rest[0]) if what == "do" else {"make_workspace": {"id": str(uuid.uuid4()), "name": rest[0], "folder": rest[1]}}
    id = str(uuid.uuid4()); say(s, {"do": {"id": id, "act": act}})
    while True:
        it = hears(s)
        if id in json.dumps(it):
            print(json.dumps(it)); return 0 if "done" in json.dumps(it).lower() else 1

if __name__ == "__main__":
    if len(sys.argv) < 3 or sys.argv[2] not in ("project", "do", "watch"): sys.exit(__doc__)
    sys.exit(main(*sys.argv[1:]))
