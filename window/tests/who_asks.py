"""Who asks the system for memory in one program, by the stacks that Windows writes down (`xperf`, which has to be on the computer).

What a program has reserved grows when somebody in it commits memory. Windows says for each time how much, where and from which place in
which file. A piece counts for the first file in the way that is not one of those that everybody goes through to get memory.
"""
import collections, os, pathlib, re, shutil, subprocess, time

MB = 1e6
THROUGH = ("ntoskrnl", "ntkrnl", "ntdll", "kernelbase", "kernel32", "ucrtbase", "msvcrt", "vcruntime", "?", "unknown")
XPERF = shutil.which("xperf") or next((str(it) for it in pathlib.Path(r"C:\Program Files (x86)\Windows Kits\10\Windows Performance Toolkit").glob("xperf.exe")), None)


class Trace:
    def __init__(self, at):
        self.at, self.marks, self.on = pathlib.Path(at) / "asks.etl", [], False
        if not XPERF: print("NOT MEASURED: who asks for memory, for there is no xperf on this computer"); return
        words = [XPERF, "-on", "PROC_THREAD+LOADER+VIRT_ALLOC", "-stackwalk", "VirtualAlloc+VirtualFree", "-BufferSize", "1024", "-MinBuffers", "128", "-MaxBuffers", "512", "-f", str(self.at)]
        run = subprocess.run(words, capture_output=True, text=True)
        self.on, self.began = run.returncode == 0, time.time()
        if not self.on: print(f"NOT MEASURED: who asks for memory, xperf said {(run.stdout + run.stderr)[-400:]}")

    def mark(self, name):
        self.marks.append((time.time() - self.began if self.on else 0, name))

    def tells(self, pid, exe):
        if not self.on: return
        out = self.at.with_name("asks-all.etl")
        run = subprocess.run([XPERF, "-d", str(out)], capture_output=True, text=True)
        self.on = False
        text = self.at.with_suffix(".txt")
        env = {**os.environ, "_NT_SYMBOL_PATH": str(pathlib.Path(exe).resolve().parent), "_NT_SYMCACHE_PATH": str(self.at.parent / "symbols")}
        run = subprocess.run([XPERF, "-i", str(out), "-o", str(text), "-symbols", "-a", "dumper"], capture_output=True, text=True, env=env)
        if not text.exists(): print(f"NOT MEASURED: who asks for memory, xperf said {(run.stdout + run.stderr)[-400:]}"); return
        self.reads(text, pid)

    def reads(self, text, pid):
        """Each piece that is there at a mark counts for who asked for it."""
        heads, asked, stacks, seen = {}, [], collections.defaultdict(lambda: collections.defaultdict(list)), collections.Counter()
        with open(text, encoding="utf-8", errors="replace") as all_:
            for line in all_:
                it = [word.strip() for word in line.rstrip().split(",")]
                seen[it[0]] += 1
                if it[0] in ("VirtualAlloc", "VirtualFree", "Stack") and it[0] not in heads: heads[it[0]] = it; continue
                if it[0] in ("VirtualAlloc", "VirtualFree"):
                    if re.search(rf"\(\s*{pid}\)", it[2]): asked.append(it)
                elif it[0] == "Stack": stacks[it[1]][it[2]].append(it[-1])
        print("\nWHO heads", heads, "\nWHO first", asked[:2], len(asked), "asked,", len(stacks), "stacks", seen.most_common(6))
        if not asked: return
        head = [it.lower() for it in heads["VirtualAlloc"]]
        def at(*names): return next(n for n, it in enumerate(head) if any(name in it for name in names))
        base, end, flags = at("base"), at("end"), at("flags")
        there, marks, was = {}, list(self.marks), {}
        def says(name):
            by, whole = collections.Counter(), collections.Counter()
            for size, who, way in there.values(): by[who] += size; whole[who, way] += size
            grew = by - collections.Counter(was)
            print(f"\nWHO {name}: {sum(by.values()) / MB:.1f} there, {(sum(by.values()) - sum(was.values())) / MB:+.1f}")
            for who, size in grew.most_common(12):
                if size < 100_000: break
                print(f"    {size / MB:+7.2f} {who}")
                for (one, way), much in whole.most_common(400):
                    if one == who and much > 150_000 and size > 500_000: print(f"            {much / MB:6.2f} there by {way[:300]}")
            was.clear(); was.update(by)
        for it in asked:
            now = int(it[1]) / 1e6
            while marks and marks[0][0] < now: says(marks.pop(0)[1])
            try: first, last = int(it[base], 16), int(it[end], 16)
            except ValueError: continue
            what = it[flags].upper()
            if it[0] == "VirtualAlloc" and "COMMIT" in what:
                # The line itself does not name its thread. Two that ask within the same millionth of a second are rare.
                way = next((them for them in stacks[it[1]].values() if any("alloc" in word.lower() for word in them)), next(iter(stacks[it[1]].values()), []))
                theirs = [word for word in way if not word.lower().startswith(THROUGH)]
                who = theirs[0].split("!")[0] if theirs else "nobody that was written down"
                there[first] = (last - first, who, " < ".join(theirs[:7]))
            elif it[0] == "VirtualFree":
                for one in [one for one in there if first <= one < last]: del there[one]
        for _, name in marks: says(name)
