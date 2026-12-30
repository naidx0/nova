"""What the program with Nova's tools holds, that each agent gets beside its own: one of them and ten, at rest.

    python window/tests/tools_weigh.py <nova-window> [another program that knows `mcp`, or nova-mcp itself] ...

Each speaks as an agent does (`initialize`, `tools/list`, one call), then nobody says anything for a while. On Windows `own` is what
is given to this program alone and counts against the computer's memory (`private`), and `there` is what of it lies in memory now
(`uss`), without what all of them share. `start` is from its first moment to its list of tools, and `cpu` what it took of a processor
for that. The engine pretends, and everything lies in a folder of its own.
"""
import json, pathlib, shutil, subprocess, sys, tempfile, time

import psutil

ASKS = [{"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "weigh", "version": "1"}}},
        {"jsonrpc": "2.0", "method": "notifications/initialized"}, {"jsonrpc": "2.0", "id": 1, "method": "tools/list"},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "find", "arguments": {}}}]
MB = 1 << 20


def started(words):
    at = time.perf_counter()
    run = subprocess.Popen(words, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    for ask in ASKS[:3]: run.stdin.write(json.dumps(ask).encode() + b"\n")
    run.stdin.flush()
    said = [json.loads(run.stdout.readline()) for _ in range(2)]
    if not said[1]["result"]["tools"]: raise SystemExit(f"no tools: {words}")
    took = time.perf_counter() - at
    it = psutil.Process(run.pid)
    cpu = sum(it.cpu_times()[:2])
    run.stdin.write(json.dumps(ASKS[3]).encode() + b"\n"); run.stdin.flush(); run.stdout.readline()
    return run, it, took * 1000, cpu * 1000


def holds(it):
    all_ = it.memory_full_info()
    own = getattr(all_, "private", None)
    # Linux has no such number: what it wrote itself.
    if own is None: own = sum(each.private_dirty for each in it.memory_maps())
    return own / MB, all_.uss / MB, all_.rss / MB


def middle(them): return sorted(them)[len(them) // 2]


def main(exes, rests=30):
    room = pathlib.Path(tempfile.mkdtemp(prefix="weigh-"))
    data = room / "data"
    engine = subprocess.Popen([str(exes[0]), *(["host"] if exes[0].stem != "nova-host" else []), str(data), "--pretend"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(5)
    print("| program | on the disk | how many | own MB each | there MB each | with shared MB | all of them, own | start ms | cpu ms | threads |\n|---|---|---|---|---|---|---|---|---|---|")
    try:
        for exe in exes:
            words = [str(exe), *(["mcp"] if "nova-mcp" not in exe.name else []), str(data)]
            started(words)[0].kill()
            for many in (1, 10):
                all_ = [started(words) for _ in range(many)]
                time.sleep(rests)
                held = [holds(it) for _, it, *_ in all_]
                own, there, whole = (middle([h[n] for h in held]) for n in range(3))
                took, cpu = (middle([one[n] for one in all_]) for n in (2, 3))
                print(f"| {exe.name} | {exe.stat().st_size / MB:.0f} MB | {many} | {own:.1f} | {there:.1f} | {whole:.1f} | {sum(h[0] for h in held):.0f} | {took:.0f} | {cpu:.0f} | {all_[0][1].num_threads()} |", flush=True)
                for run, *_ in all_: run.kill()
        own, there, whole = holds(psutil.Process(engine.pid))
        # What a person sees of the same with the command that they can run themselves.
        tools = pathlib.Path(__file__).resolve().parents[2] / "tools"
        shows = ["powershell", "-ExecutionPolicy", "Bypass", "-File", str(tools / "started.ps1")] if sys.platform == "win32" else ["sh", str(tools / "started.sh")]
        run = started([str(exes[0]), "mcp", str(data)])[0]
        said = subprocess.run(shows, capture_output=True, text=True, timeout=120)
        run.kill()
        print(f"\n```\n{said.stdout.strip()}\n{said.stderr.strip()}\n```")
        assert "its engine" in said.stdout and "tools of an agent" in said.stdout, "the command does not show them"
        print(f"\nThe engine itself: {own:.1f} MB own, {there:.1f} MB there, {whole:.1f} MB with what is shared")
    finally:
        engine.kill(); engine.wait()
        shutil.rmtree(room, ignore_errors=True)


if __name__ == "__main__": main([pathlib.Path(it).resolve() for it in sys.argv[1:]])
