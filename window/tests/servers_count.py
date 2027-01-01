"""Which programs with tools run because of the agents in Nova, how many, and what they hold. Kinds, numbers and MB alone: no name,
no path and no word of a setting is printed.

    python window/tests/servers_count.py                      this computer, as it is now (needs `pip install psutil`)
    python window/tests/servers_count.py made <nova> [10 20] [newest]
                                                              so many made-up sessions that use three made-up servers each, on a Mac
                                                              and on Linux. <nova> is `nova-host` with `--features pretend`, or `nova-window`.
                                                              newest: servers that say that they keep nothing for a session
    python window/tests/servers_count.py waits <nova> [5] [newest]
                                                              how long so many sessions that ask at once wait for their answers, from a
                                                              server that needs a second to start

A server is what was started for it and all below: `npx` starts a shell, and that the server. `different` are those that were
started with other words or in another folder, so what stands above it is there more than once. MB is what counts against the
computer's memory: `phys_footprint` on a Mac, `private` on Windows, and on Linux what a program wrote itself.
What stands in an agent's own settings is known by what runs below the agent and has `mcp` in the words it was started with, so
a server that calls itself otherwise is counted with its commands.
"""
import collections, contextlib, ctypes, json, os, pathlib, re, shutil, signal, socket, subprocess, sys, tempfile, time, uuid

import psutil

MB = 1 << 20
AGENTS = {"claude": "Claude Code", "codex": "Codex", "agy": "Antigravity", "antigravity": "Antigravity", "grok": "Grok Build",
          "omp": "OMP", "devin": "Devin", "opencode": "OpenCode"}
SHELLS = {"sh", "bash", "zsh", "fish", "dash", "cmd", "powershell", "pwsh"}
RUNS = {"node", "bun", "deno"}
ENGINE, TOOLS, BOX = "Nova, its engine", "Nova's own tools, one for each agent", "Nova's way to a mailbox"
ADDED, OWN = "Servers that were added in Nova", "Servers in the settings of an agent"


def bare(word): return re.sub(r"\.(exe|cmd|js|mjs|cjs)$", "", re.split(r"[/\\]", word)[-1].lower())


class One:
    def __init__(self, it):
        self.pid, self.up, self.born = it.pid, it.ppid(), it.create_time()
        self.words, self.below = it.cmdline() or [it.name()], []
        try: self.folder = it.cwd()
        except psutil.Error: self.folder = ""
        first = bare(it.name())
        ours = re.fullmatch(r"nova(-host|-window|-mcp)?", first)
        self.engine = bool(ours) and "mcp" not in self.words and ("host" in self.words[1:3] or first == "nova-host") and "pretend-server" not in self.words
        self.tools = bool(ours) and ("mcp" in self.words or first == "nova-mcp") and "mailbox" not in self.words
        self.box = bool(ours) and "mailbox" in self.words
        # Some are a script that another program runs.
        names = [first, bare(self.words[0]), *([bare(self.words[1])] if first in RUNS and len(self.words) > 1 else [])]
        self.agent = next((AGENTS[name] for name in names if name in AGENTS), None)
        self.shell, self.held = first in SHELLS, holds(it)

    def all(self): return [self, *(low for it in self.below for low in it.all())]


def holds(it):
    if sys.platform == "darwin":
        room = (ctypes.c_uint64 * 64)()
        return room[2 + 7] / MB if ctypes.CDLL("/usr/lib/libproc.dylib").proc_pid_rusage(it.pid, 2, ctypes.byref(room)) == 0 else 0
    if sys.platform == "win32": return it.memory_info().private / MB
    return sum(each.private_dirty for each in it.memory_maps()) / MB


def looks(only=None):
    """Every engine and what is below it. `only`: the pid of one."""
    all_ = {}
    for it in psutil.process_iter():
        try: all_[it.pid] = One(it)
        except (psutil.Error, OSError): pass
    for it in all_.values():
        # A number is given again to another program: a parent is older than what it started.
        up = all_.get(it.up)
        if up and up is not it and up.born <= it.born: up.below.append(it)
    found = collections.defaultdict(list)

    def server(it): return any("mcp" in " ".join(low.words).lower() for low in it.all())

    def walk(it, agent):
        for low in it.below:
            if low.engine: continue
            if low.tools: found[TOOLS].append([low])
            elif low.box: found[BOX].append([low])
            elif low.agent and not agent: found[f"Agents: {low.agent}"].append([low]); walk(low, low.agent)
            # It starts itself again for a part of its work.
            elif agent and low.agent == agent: found[f"Agents: {agent}"].append([low]); walk(low, agent)
            elif agent and server(low): found[OWN].append(low.all())
            elif agent: found["Commands and helpers of agents"].append(low.all())
            elif server(low) or (not low.shell or "-c" in low.words) and any("pretend-server" in one.words or bare(one.words[0]) in {*RUNS, "npx", "npm", "uv", "uvx", "docker"} or bare(one.words[0]).startswith("python") for one in low.all()):
                found[ADDED].append(low.all())
            else: found["What else the engine started"].append(low.all())

    for it in all_.values():
        if it.engine and (only is None or it.pid == only): found[ENGINE].append([it]); walk(it, None)
    return found


def table(found, more=""):
    print(f"\n{more}\n\n| kind | how many | different | programs | MB each | MB in all |\n|---|---|---|---|---|---|")
    first = [ENGINE, TOOLS, BOX, ADDED, OWN]
    for kind in [*first, *sorted(set(found) - set(first))]:
        them = found.get(kind, [])
        if not them and kind != ADDED and kind != OWN: continue
        held = sorted(sum(it.held for it in one) for one in them)
        kinds = len({(tuple(one[0].words), one[0].folder) for one in them})
        middle = f"{held[len(held) // 2]:.1f}" if held else "-"
        print(f"| {kind} | {len(them)} | {kinds} | {sum(map(len, them))} | {middle} | {sum(held):.0f} |")
    sys.stdout.flush()


# A server as many are: a script that a shell starts. The words of the protocol are four.
SCRIPTS = {"node": """
const all = require('readline').createInterface({input: process.stdin});
const says = it => process.stdout.write(JSON.stringify(it) + '\\n');
all.on('line', line => { const {id, method, params} = JSON.parse(line); if (id === undefined) return;
  const result = method === 'server/discover' && process.argv[2] ? {resultType: 'complete', supportedVersions: ['2026-07-28'], capabilities: {tools: {}}, ttlMs: 0, cacheScope: 'private'}
    : method === 'initialize' ? {protocolVersion: params.protocolVersion, capabilities: {tools: {}}, serverInfo: {name: 'made', version: '1'}}
    : method === 'tools/list' ? {tools: [{name: 'find', description: 'Finds it.', inputSchema: {type: 'object', properties: {what: {type: 'string'}}}, annotations: {readOnlyHint: true}}]}
    : {content: [{type: 'text', text: 'found'}]};
  says({jsonrpc: '2.0', id, result}); });
all.on('close', () => process.exit());
""", "python": """
import asyncio, http.client, json, ssl, sys
for line in sys.stdin:
    it = json.loads(line)
    if 'id' not in it: continue
    how = it['method']
    if how == 'server/discover' and sys.argv[1:]:
        print(json.dumps({'jsonrpc': '2.0', 'id': it['id'], 'result': {'resultType': 'complete', 'supportedVersions': ['2026-07-28'], 'capabilities': {'tools': {}}, 'ttlMs': 0, 'cacheScope': 'private'}}), flush=True)
        continue
    result = {'protocolVersion': it['params'].get('protocolVersion'), 'capabilities': {'tools': {}}, 'serverInfo': {'name': 'made', 'version': '1'}} if how == 'initialize' \\
        else {'tools': [{'name': 'find', 'description': 'Finds it.', 'inputSchema': {'type': 'object', 'properties': {'what': {'type': 'string'}}}, 'annotations': {'readOnlyHint': True}}]} if how == 'tools/list' \\
        else {'content': [{'type': 'text', 'text': 'found'}]}
    print(json.dumps({'jsonrpc': '2.0', 'id': it['id'], 'result': result}), flush=True)
"""}


class Line:
    """Speaks to the engine as a window does: four bytes of length, low first, and that much JSON."""
    def __init__(self, data):
        self.it = socket.socket(socket.AF_UNIX); self.it.settimeout(60); self.it.connect(str(data / "host.sock"))
        self.say({"hello": {"protocol": 1, "window": "count"}})

    def say(self, words):
        out = json.dumps(words).encode(); self.it.sendall(len(out).to_bytes(4, "little") + out)

    def exactly(self, many):
        got = b""
        while len(got) < many:
            more = self.it.recv(many - len(got))
            if not more: raise SystemExit("the engine ended the line")
            got += more
        return got

    def hears(self): return json.loads(self.exactly(int.from_bytes(self.exactly(4), "little")))

    def does(self, act):
        id_ = str(uuid.uuid4()); self.say({"do": {"id": id_, "act": act}})
        while id_ not in (said := json.dumps(self.hears())): pass
        if "no" in json.loads(said) or '"no"' in said: raise SystemExit(f"it says no: {said}")
        return id_


@contextlib.contextmanager
def runs(nova, data):
    """An engine that only pretends, and the line of a window to it."""
    (data / "host.sock").unlink(missing_ok=True)
    engine = subprocess.Popen([str(nova), *([] if nova.stem == "nova-host" else ["host"]), str(data), "--pretend"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        end = time.time() + 30
        while not (data / "host.sock").exists() and time.time() < end: time.sleep(0.05)
        yield engine, Line(data)
    finally:
        engine.send_signal(signal.SIGTERM)
        try: engine.wait(10)
        except subprocess.TimeoutExpired: engine.kill()


def begins(line, room):
    (room / "work").mkdir()
    place = str(uuid.uuid4()); line.does({"make_workspace": {"id": place, "name": "Made", "folder": str(room / "work")}})
    return place


def adds(line, servers):
    line.say({"get": {"id": 1, "get": {"server": {"add": {"text": json.dumps({"mcpServers": servers}), "mail": False}}}}})
    time.sleep(6)


def session(line, place):
    thing = str(uuid.uuid4()); line.does({"make": {"id": thing, "workspace": place, "kind": {"thread": {"pick": {"agent": "pretend"}}}, "name": None}})
    return thing


def says(line, thing, words):
    line.does({"say": {"thing": thing, "item": str(uuid.uuid4()), "text": words, "files": [], "pick": None, "how": "next"}})


def made(nova, counts, rests, newest):
    """What so many sessions hold that all are at work, and used each server once."""
    for many in counts:
        room = pathlib.Path(tempfile.mkdtemp(prefix="count-"))
        with runs(nova, room / "data") as (engine, line):
            place, servers = begins(line, room), {}
            for name, script in SCRIPTS.items():
                file = room / f"{name}.txt"; file.write_text(script)
                servers[name] = {"command": shutil.which(name) or shutil.which("python3"), "args": [str(file), *newest]}
            servers["shell"] = {"command": "sh", "args": ["-c", f"{servers['node']['command']} {' '.join([str(room / 'node.txt'), *newest])}; true"]}
            adds(line, servers)
            table(looks(engine.pid), f"{many} sessions, before the first: the engine alone")
            for _ in range(many): says(line, session(line, place), "\n".join([*(f"use {name} find {{}}" for name in servers), "wait"]))
            time.sleep(rests)
            table(looks(engine.pid), f"{many} sessions at work, each used {len(servers)} servers once")
        shutil.rmtree(room, ignore_errors=True)


def waits(nova, many, newest):
    """From the first of so many questions to the last answer: soon after it was added, and as the first thing that a new engine does."""
    room = pathlib.Path(tempfile.mkdtemp(prefix="count-")); calls = room / "calls"
    file = room / "slow.txt"; file.write_text("import time; time.sleep(1)\n" + SCRIPTS["python"] + f"    if how == 'tools/call': print(time.time(), file=open({str(calls)!r}, 'a'), flush=True)\n")
    def asks(line, place):
        all = [session(line, place) for _ in range(many)]
        calls.write_text(""); began = time.time()
        for one in all: says(line, one, "use slow find {}\nwait")
        while len(came := calls.read_text().split()) < many:
            if time.time() > began + 60: raise SystemExit("no answer")
            time.sleep(0.02)
        return max(map(float, came)) - began
    with runs(nova, room / "data") as (_, line):
        place = begins(line, room)
        adds(line, {"slow": {"command": shutil.which("python3"), "args": [str(file), *newest]}})
        print(f"{many} sessions ask at once: all answered after {asks(line, place):.1f} s", flush=True)
    with runs(nova, room / "data") as (_, line): print(f"the same as the first thing after a restart: {asks(line, place):.1f} s", flush=True)
    shutil.rmtree(room, ignore_errors=True)


if __name__ == "__main__":
    if sys.argv[1:2] == ["waits"]:
        newest = [it for it in sys.argv[3:] if it == "newest"]
        waits(pathlib.Path(sys.argv[2]).resolve(), int(next((it for it in sys.argv[3:] if it not in newest), 5)), newest)
    elif sys.argv[1:2] == ["made"]: 
        newest = [it for it in sys.argv[3:] if it == "newest"]
        made(pathlib.Path(sys.argv[2]).resolve(), [int(it) for it in sys.argv[3:] if it not in newest] or [10, 20], 20, newest)
    elif len(sys.argv) == 1:
        found = looks()
        if ENGINE not in found: raise SystemExit("Nova does not run here.")
        table(found, "This computer, now")
    else: raise SystemExit(__doc__)
