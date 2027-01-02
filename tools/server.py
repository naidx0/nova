"""Two computers without a window, from the first start to the last trace: `python3 tools/server.py`. It needs Docker.

One container is the server, one is the person's own computer, and one is the relay between them. The agent pretends and
the list of versions is of this try, so nothing reaches an account or a service of the world. The programs are built when
`--programs <folder>` does not say where they are. It ends with 0 when all of it is as it should be.
"""
import argparse, hashlib, json, os, queue, re, shutil, struct, subprocess, sys, tempfile, threading, time, uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROGRAMS = ["nova", "pretend-relay", "pretend-window", "pretend-sign"]
IMAGE, WEB = "buildpack-deps:stable-curl", "python:3-alpine"
MINE = f"nova-try-{os.getpid()}"
HOUR = 3_600_000
# By how much the clock that only goes forward is ahead, see `tools/ahead.c`.
AHEAD = "/home/nova/ahead"
ARM = os.uname().machine in ("aarch64", "arm64")
PUBLISHED = "nova-linux-aarch64" if ARM else "nova-linux-x86_64"
# The server lies in one folder, with a list of versions of its own. The other one lies where Nova lies with people.
TRY = "/home/nova/try"
# At rest: after so many seconds, and at most so many MB without a session and with 200. The programs of a try are not made
# small, and take some times of what the published one takes.
REST, MOST = 5, (20, 40)
WORK = {"server": f"{TRY}/app.trysequence.nova", "own": "/home/nova/.local/share/app.trysequence.nova"}
DOOR = {"server": f"{TRY}/Programs/Nova/nova", "own": "/home/nova/.local/bin/nova"}


class Wrong(Exception):
    pass


def run(*words, ok=True, stdin=None, seconds=60):
    done = subprocess.run([str(w) for w in words], input=stdin, capture_output=True, timeout=seconds)
    if ok and done.returncode:
        raise Wrong(f"{' '.join(map(str, words))[:300]}: {done.returncode}\n{(done.stdout + done.stderr).decode(errors='replace')[-3000:]}")
    return done


def docker(*words, **how):
    return run("docker", *words, **how)


def box(which):
    return f"{MINE}-{which}"


def within(which, *words, user="nova", **how):
    """A program in that container, as the ordinary user."""
    say = ["-e", f"NOVA_RELAY=http://{box('relay')}:3340", "-e", "HOME=/home/nova"]
    if MOVES:
        say += ["-e", "LD_PRELOAD=/try/ahead.so", "-e", f"NOVA_AHEAD={AHEAD}"]
    if which == "server":
        say += ["-e", f"NOVA_SETUP_TRY={TRY}", "-e", "NOVA_SETUP_SHOWS=20000", "-e", "SSL_CERT_FILE=/try/ca.pem"]
    return ["exec", "-i", "-u", user, *say, box(which), *words]


def nova(which, *words, program=None, ok=True, **how):
    done = docker(*within(which, program or DOOR[which], *words), ok=False, **how)
    said = (done.stdout + done.stderr).decode(errors="replace")
    if ok and done.returncode:
        log = docker(*within(which, "cat", f"{WORK[which]}/engine.log"), ok=False).stdout.decode(errors="replace")
        raise Wrong(f"nova {' '.join(words)} on {which}: {done.returncode}\n{said}\nIts log:\n{log[-2000:]}")
    return (done.returncode, said) if not ok else said


def shell(which, line, **how):
    return docker(*within(which, "sh", "-c", line), **how).stdout.decode(errors="replace")


def until(what, there, seconds=20):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if it := there():
            return it
        time.sleep(0.1)
    raise Wrong(f"this did not come: {what}")


def step(words):
    print(f"{time.monotonic() - BEGAN:6.1f}  {words}", flush=True)


def is_so(it, words):
    if not it:
        raise Wrong(f"not so: {words}")


class Window:
    """Nova on the person's own computer, without its picture: what it sends and what it is shown."""

    last = None

    def __init__(self):
        Window.last = self
        self.n, self.replies, self.items, self.byes, self.done, self.got = 0, queue.Queue(), {}, [], {}, {}
        self.welcomes, self.decisions = 0, {}
        self.program = subprocess.Popen(
            ["docker", *within("own", "/try/pretend-window", WORK["own"])],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        threading.Thread(target=self.hears, daemon=True).start()

    def hears(self):
        for line in self.program.stdout:
            what, *rest = json.loads(line)
            if what in ("reply", "no"):
                self.replies.put((what, *rest))
            elif what == "w":
                self.takes(rest[1])

    def takes(self, down):
        kind, it = next(iter(down.items()))
        if kind == "welcome":
            self.welcomes += 1
        elif kind == "items":
            for one in it["items"]:
                self.items[one["id"]] = one
        elif kind == "grow":
            one = self.items.get(it["item"])
            if one and "words" in one["body"]:
                text = one["body"]["words"]["text"].encode()
                is_new = len(text) == it["at"]
                one["body"]["words"]["text"] = (text + it["text"].encode()).decode() if is_new else text.decode()
        elif kind == "rows":
            for row in it["rows"]:
                if one := row.get("decision"):
                    self.decisions[one["id"]] = one
        elif kind == "done":
            self.done[it["id"]] = it["outcome"]
        elif kind == "got":
            self.got[it["id"]] = it["got"]
        elif kind == "bye":
            self.byes.append(it["words"])

    def asks(self, *words, seconds=60):
        self.n += 1
        self.writes([self.n, *words])
        what, n, it = self.replies.get(timeout=seconds)
        is_so(n == self.n, f"the answer to {words[0]}")
        return what == "reply", it

    def writes(self, words):
        self.program.stdin.write(json.dumps(words) + "\n")
        self.program.stdin.flush()

    def opens(self, there, thread=None):
        self.n += 1
        self.writes([self.n, "open", "w", there])
        self.up({"watch": {"since": None}})
        if thread:
            self.up({"open": {"thing": thread, "since": None, "last": 200}})

    def up(self, *ups):
        self.n += 1
        self.writes([self.n, "up", "w", *ups])

    def acts(self, act, id=None):
        id = id or str(uuid.uuid4())
        self.up({"do": {"id": id, "act": act}})
        return id

    def does(self, act):
        id = self.acts(act)
        until(f"an answer to {act}", lambda: id in self.done)
        is_so(self.done[id] == "ok", f"{act}: {self.done[id]}")

    def words(self):
        """What the agent said, in its order, and whole."""
        all = sorted(list(self.items.values()), key=lambda it: it["n"])
        return [it["body"]["words"]["text"] for it in all if "words" in it["body"] and it["body"]["words"]["done"]]

    def sees(self, words):
        """Also while it is still being said."""
        return any(it["body"].get("words", {}).get("text") == words for it in list(self.items.values()))

    def questions(self):
        return [it["body"]["ask"] for it in self.items.values() if "ask" in it["body"]]

    def ends(self):
        return sum("ended" in it["body"] for it in self.items.values())

    def closes(self):
        self.program.kill()
        self.program.wait()


def says(thread, text):
    return {"say": {"thing": thread, "item": str(uuid.uuid4()), "text": text, "files": [], "pick": None, "how": "next"}}


def told(words):
    """How often the agent on the server was told this."""
    return shell("server", f"grep -cF -- '{words}' {WORK['server']}/pretend.log || true").strip()


def clock(which, ahead):
    """The clock on the wall, which a person can set wrong too."""
    shell(which, f"echo {ahead} > {WORK[which]}/clock")


def passes(which, hours):
    """So much time goes by there, by both clocks. The one that only goes forward counts for what waits and gives up."""
    clock(which, hours * HOUR)
    if MOVES:
        # Written over and never cut short: the programs look at this file all the time.
        shell(which, f"cat 1<> {AHEAD}", stdin=struct.pack("=q", hours * HOUR * 1_000_000))


def listens(which):
    """Every port on which something waits for others, but Docker's own way to find names."""
    found = []
    for of in ("tcp", "tcp6", "udp", "udp6"):
        for line in shell(which, f"cat /proc/net/{of} 2>/dev/null || true").splitlines()[1:]:
            at, state = line.split()[1], line.split()[3]
            waits = state == "0A" if of.startswith("tcp") else line.split()[2].endswith(":0000")
            if waits and not at.startswith("0B00007F"):
                found.append(f"{of} {at}")
    return found


def all_that_run(which):
    """Every Nova that runs there, with its words. One of them starts the engine again, as no service manager is in here."""
    line = "for it in /proc/[0-9]*; do readlink $it/exe 2>/dev/null | grep -q /nova && echo ${it#/proc/} $(tr '\\0' ' ' < $it/cmdline); done; true"
    return [it for it in shell(which, line).splitlines() if it.strip()]


def engines(which):
    return [it.split()[0] for it in all_that_run(which) if not it.endswith(" --keeps")]


def takes(which, most):
    """The memory that the engine has for itself, and how much of that is no part of the program file. That is what grows with
    the work, so it has a most."""
    said = shell(which, f"cat /proc/{engines(which)[0]}/smaps_rollup")
    clean, dirty = (int(re.search(rf"Private_{it}:\s+(\d+)", said)[1]) / 1024 for it in ("Clean", "Dirty"))
    is_so(dirty <= most, f"at rest it takes {dirty:.0f} MB without the program file, and {most} is the most")
    return f"{clean + dirty:.0f} MB of memory, {dirty:.0f} without the program file"


def trial(folder, says):
    """A version of a try: the program with a note at its end."""
    program = folder / f"nova-{says.replace(' ', '-')}"
    shutil.copy(folder / "nova", program)
    with program.open("ab") as it:
        it.write(f"\nNOVA-TRIAL {says}".ljust(128).encode())
    return program


def offers(folder, version, says):
    program = trial(folder, says)
    entry = {"system": PUBLISHED.removeprefix("nova-"), "name": program.name, "size": program.stat().st_size,
             "sha256": hashlib.sha256(program.read_bytes()).hexdigest()}
    listed = json.dumps({"version": version, "made": int(time.time()), "files": [entry]}).encode()
    signed = subprocess.run([folder / "pretend-sign"], input=listed, capture_output=True, check=True,
                            env={"NOVA_SIGN": KEY}).stdout
    (folder / "latest.txt").write_bytes(signed)


def certificates(folder):
    """One that signs, for this try alone, and one for the place that programs are fetched from."""
    new = ["openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256", "-nodes", "-days", "3650"]
    run(*new, "-subj", "/CN=Nova try", "-keyout", folder / "ca.key", "-out", folder / "ca.pem")
    run(*new, "-subj", "/CN=127.0.0.1", "-keyout", folder / "web.key", "-out", folder / "web.pem",
        "-CA", folder / "ca.pem", "-CAkey", folder / "ca.key", "-addext", "subjectAltName=IP:127.0.0.1",
        "-addext", "basicConstraints=critical,CA:FALSE")
    (folder / "web.key").chmod(0o644)


def all_of_it(folder):
    step("three computers: a server, a person's own, and a relay between them")
    docker("network", "create", MINE)
    docker("run", "-d", "--init", "--name", box("relay"), "--network", MINE, "-v", f"{folder}:/try:ro", IMAGE, "/try/pretend-relay", "3340")
    for which in ("server", "own"):
        docker("run", "-d", "--init", "--name", box(which), "--hostname", which, "--network", MINE, "-v", f"{folder}:/try:ro", IMAGE, "sleep", "infinity")
        docker("exec", box(which), "useradd", "-m", "nova")
        # As with people: agents ask. Without this file an engine that pretends begins with all rights.
        shell(which, f"mkdir -p {WORK[which]} && chmod 700 {WORK[which]} && touch {WORK[which]}/first-start && head -c 8 /dev/zero > {AHEAD}")
    docker("run", "-d", "--name", box("web"), "--network", f"container:{box('server')}", "-v", f"{folder}:/try:ro", WEB,
           "python3", "-m", "http.server", "--bind", "127.0.0.1", "--directory", "/try",
           "--tls-cert", "/try/web.pem", "--tls-key", "/try/web.key", "8000")
    public = subprocess.run([folder / "pretend-sign", "public"], capture_output=True, check=True, env={"NOVA_SIGN": KEY}).stdout.decode()
    shell("server", f"mkdir -p {TRY} && printf 'https://127.0.0.1:8000/\\n{public}' > {TRY}/source")

    step("root is refused, and an ordinary user starts it with one line")
    refused = docker("exec", box("server"), "/try/nova", "start", ok=False)
    is_so(refused.returncode == 1 and b"can't run as root" in refused.stderr, "root is refused")
    first = trial(folder, "0.1.0").rename(folder / PUBLISHED)
    (folder / "SHA256SUMS").write_text(f"{'0' * 64}  {PUBLISHED}\n")
    line = "curl -fsS https://127.0.0.1:8000/install-server.sh | NOVA_FROM=https://127.0.0.1:8000 sh 2>&1"
    said = until("the place it is fetched from", lambda: shell("server", line, ok=False))
    is_so("doesn't match the published one. Nothing was installed." in said, said)
    is_so(shell("server", f"ls -d {TRY}/Programs ~/.nova-install* 2>/dev/null", ok=False) == "", "nothing is there")
    (folder / "SHA256SUMS").write_text(f"{hashlib.sha256(first.read_bytes()).hexdigest()}  {PUBLISHED}\n")
    said = shell("server", line)
    # From here on there is no encryption but the one in the program: many servers have none, and one that is whole in itself
    # cannot load it.
    docker("exec", box("server"), "sh", "-c", "rm /usr/lib/*/libssl.so*")
    is_so("Nova 0.1 is running." in said and "This user has no credential store" in said, said)
    nova("own", "start", program="/try/nova")
    is_so(nova("server", "status").startswith("Nova 0.1 is running."), "its state")
    is_so("is already running" in nova("server", "start"), "a second start changes nothing")
    is_so((len(engines("server")), len(all_that_run("server"))) == (1, 2), f"one engine and what starts it again: {all_that_run('server')}")

    time.sleep(REST)
    step(f"without a session and at rest it takes {takes('server', MOST[0])}")

    step("a code in the terminal connects the two, once")
    pairs = subprocess.Popen(["docker", *within("server", DOOR["server"], "pair")], stdout=subprocess.PIPE, text=True)
    said = ""
    while "Ctrl C" not in said:
        line = pairs.stdout.readline()
        is_so(line, f"a code: {said}")
        said += line
    link, digits = re.search(r"nova://\S+", said)[0], re.search(r"\b\d{6}\b", said)[0]
    window = Window()
    good, server = window.asks("pair", link, digits)
    is_so(good, f"they are connected: {server}")
    is_so(pairs.wait(20) == 0 and "Connected." in pairs.stdout.read(), "the terminal says so")
    is_so(not window.asks("pair", link, digits)[0], "the code is good only once")
    log = shell("server", f"cat {WORK['server']}/engine.log")
    is_so(digits not in log and link[-20:] not in log, "the code stands in no log")
    keys = shell("server", f"stat -c '%a %U' {WORK['server']}/road/road.keys {WORK['server']}").split("\n")
    is_so(keys[:2] == ["600 nova", "700 nova"], f"only this user can read the keys: {keys}")
    is_so(f"{WORK['server']}/road/road.keys" in nova("server", "status"), "it says where the keys lie")
    is_so(not listens("server") or listens("server") == ["tcp 0100007F:1F40"], f"no port waits for the world: {listens('server')}")

    step("a session there, live")
    place, thread = str(uuid.uuid4()), str(uuid.uuid4())
    window.opens(server)
    window.does({"make_workspace": {"id": place, "name": "Work", "folder": None}})
    pick = {"agent": "pretend", "model": "fine", "effort": None}
    window.does({"make": {"id": thread, "workspace": place, "kind": {"thread": {"pick": pick}}, "name": None}})
    window.up({"open": {"thing": thread, "since": None, "last": 200}})
    window.acts(says(thread, "say hello"))
    until("its first words", lambda: window.words() == ["hello"])

    step("a question waits while the own computer sleeps, and nobody else says yes")
    window.acts(says(thread, "ask make release\nsay went on"))
    ask = until("the question", window.questions)[0]
    window.closes()
    docker("pause", box("own"))
    for hours in (1, 9):
        passes("server", hours)
        time.sleep(3)
    said = nova("server", "status")
    is_so("1 question is waiting for you" in said, said)
    docker("unpause", box("own"))
    window = Window()
    window.opens(server, thread)
    until("the question again", window.questions)
    is_so([it["state"] for it in window.questions()] == ["open"] and window.words() == ["hello"], "it still waits")
    window.acts({"answer": {"ask": ask["id"], "answer": "allow"}})
    until("what came after the answer", lambda: window.words() == ["hello", "Heard Allow", "went on"])
    is_so(told("ask make release") == "1", "it was asked once")

    step("work comes back as a file")
    window.acts(says(thread, "edit report.txt from the server\nsay written"))
    until("the file", lambda: "written" in window.words())
    window.up({"get": {"id": 7, "get": {"file": {"thing": thread, "name": "report.txt", "at": 0}}}})
    is_so("ok" in until("its words", lambda: {k.lower(): v for k, v in window.got.get(7, {}).items()}), f"the file came: {window.got}")

    step("the line breaks in the middle of work, for an hour")
    # The work ends while the line is cut, and far enough behind the moment of the cut for a slow computer.
    window.acts(says(thread, f"say before\nsleep {int((CUT - 1) * 1000)}\nsay after"))
    until("the first half", lambda: window.sees("before"))
    welcomes = window.welcomes
    docker("network", "disconnect", MINE, box("server"))
    kept = window.acts(says(thread, "say sent while it was away"))
    time.sleep(CUT)
    # Only now: an agent that says nothing for an hour is ended, and this one is done.
    is_so("none running" in nova("server", "status"), "the work ended while the line was cut")
    passes("server", 10), passes("own", 1)
    time.sleep(3)
    is_so(not window.sees("after"), "nothing comes over a line that is cut")
    is_so(kept not in window.done, "nobody says that it was sent")
    docker("network", "connect", MINE, box("server"))
    until("both answers", lambda: window.words()[-2:] == ["after", "sent while it was away"], 90)
    is_so(window.welcomes > welcomes, "the line was gone")
    is_so((told("say before"), told("say sent while it was away")) == ("1", "1"), "each was told once")

    step("both computers start anew in the middle of work, and one message is sent twice")
    window.acts(says(thread, "say last words\nsleep 60000\nsay never"))
    until("the first half", lambda: window.sees("last words"))
    act, id = says(thread, "say after the start"), str(uuid.uuid4())
    window.acts(act, id)
    until("it is written down", lambda: id in window.done)
    before = window.words()
    window.closes()
    docker("kill", box("server"), box("own"))
    docker("start", box("server"), box("own"))
    # Its network was that of the server before.
    docker("restart", "-t", "0", box("web"))
    is_so(nova("server", "status", ok=False)[0] == 3, "it says that it does not run")
    nova("server", "start"), nova("own", "start")
    window = Window()
    window.opens(server, thread)
    window.acts(act, id)
    # The work that was cut off goes on by itself, once. Behind it goes what was never sent, once as well. One of which nobody
    # knows whether it was read still asks the person: `handed_over_without_a_sign_it_is_not_sure_and_not_sent_again` in
    # `nova-host`.
    until("the answer", lambda: "after the start" in window.words(), 60)
    until("a word on the one that was sent twice", lambda: id in window.done)
    is_so(window.done[id] == "ok", f"it is the same one: {window.done[id]}")
    # Whoever would send it again does so at once.
    time.sleep(2)
    asks = [it["title"] for it in window.decisions.values() if it["state"] == "open"]
    is_so(asks == [], f"nobody has to press: {asks}")
    is_so(window.words()[: len(before)] == before, f"nothing is lost: {window.words()} after {before}")
    is_so(window.words()[-3:] == ["last words", "I went on", "after the start"], f"it stands in its order: {window.words()}")
    is_so(len(set(window.words())) == len(window.words()) and "never" not in window.words(), f"nothing is there twice: {window.words()}")
    is_so((told("say last words"), told("say after the start")) == ("1", "1"), "nothing is sent twice")
    is_so(told("say Nova ended in the middle of this, and it goes on.") == "1", "the work that was cut off goes on once")

    step("the clock of the server goes wrong by two days")
    clock("server", -48 * HOUR)
    window.acts(says(thread, "say on the wrong day"))
    until("the answer", lambda: window.words()[-1:] == ["on the wrong day"])
    clock("server", 0)

    step("a newer Nova waits for the work, and then it runs")
    offers(folder, "0.2.0", "0.2.0")
    # The work ends only after the update said that it waits, so it is no matter how fast this computer is.
    window.acts(says(thread, "say works\nask go on\nsay done with it"))
    ask = until("the first half", lambda: [it for it in window.questions() if it["state"] == "open"])[0]
    updates = subprocess.Popen(["docker", *within("server", DOOR["server"], "update")], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    said = ""
    while "because 1 session is running" not in said:
        line = updates.stdout.readline()
        is_so(line, f"it waits: {said}")
        said += line
    time.sleep(2)
    is_so(updates.poll() is None and "Nova 0.1 is running." in nova("server", "status"), "the one before runs as long as something works")
    window.acts({"answer": {"ask": ask["id"], "answer": "allow"}})
    said += updates.communicate(timeout=120)[0]
    is_so(updates.returncode == 0 and "Nova 0.2 is running." in said, said)
    until("the second half", lambda: "done with it" in window.words())
    window.acts(says(thread, "say in the newer one"))
    until("an answer of it", lambda: "in the newer one" in window.words())
    is_so(told("say works") == "1", "the work was not done again")

    step("one that does not run makes room for the one before")
    offers(folder, "0.3.0", "0.3.0 ends")
    code, said = nova("server", "update", ok=False, seconds=120)
    is_so(code == 1 and "Nova 0.3 didn't run here, so Nova went back to 0.2" in said, said)
    window.acts(says(thread, "say still here"))
    until("an answer", lambda: "still here" in window.words())
    is_so("Nova 0.2 is the latest version" in nova("server", "update"), "the bad one is not fetched again")
    is_so(not [it for it in listens("server") if it != "tcp 0100007F:1F40"], f"no port waits for the world: {listens('server')}")
    whole = window.words()

    step("a stop holds, and a start brings it all back")
    nova("server", "stop")
    until("the word of it", lambda: any("was closed on this computer" in it for it in window.byes))
    is_so(not all_that_run("server"), "nothing runs")
    nova("server", "start")

    step("taken off and brought back, the work is there")
    is_so("Your data is still in" in nova("server", "off", "--quiet"), "it says where the work is")
    is_so(not all_that_run("server"), "nothing runs")
    is_so(shell("server", f"find {TRY}/Programs {TRY}/Start ! -type d") == "", "no program is left")
    nova("server", "start", program="/try/nova-0.2.0")
    window.closes()
    window = Window()
    window.opens(server, thread)
    until("all of it", lambda: window.words() == whole, 90)
    kept = []
    for n in range(200):
        one, act = str(uuid.uuid4()), says("", f"say this is answer {n} " + "and it goes on like this " * 40)
        act["say"]["thing"] = one
        kept += [window.acts({"make": {"id": one, "workspace": place, "kind": {"thread": {"pick": pick}}, "name": None}}), window.acts(act)]
    until("a word to all of them", lambda: all(window.done.get(it) == "ok" for it in kept), 60)
    until("the end of all work", lambda: "none running" in nova("server", "status"), 90)
    welcomes = window.welcomes
    nova("server", "stop"), nova("server", "start")
    until("the own computer again", lambda: window.welcomes > welcomes, 90)
    time.sleep(REST)
    step(f"with 200 sessions, connected and at rest it takes {takes('server', MOST[1])}")

    step("a computer that was lost may not use it any more")
    lost = nova("server", "computers").split()[0]
    nova("server", "forget", lost)
    window.acts(says(thread, "say from the thief"))
    until("a no", lambda: any("refused the connection" in it for it in window.byes))
    window.closes()
    is_so(told("say from the thief") == "0", "nothing of it arrived")
    is_so("No computer has access yet" in nova("server", "computers"), "nobody is left")

    step("taken off with the work, nothing is left")
    nova("server", "off", "--work", "--quiet")
    is_so(not all_that_run("server"), "nothing runs")
    left = shell("server", f"find {TRY} /tmp -type f -o -type l | grep -v {TRY}/source; true")
    is_so(left == "", f"nothing is left: {left}")
    nova("own", "off", "--work", "--quiet")
    left = shell("own", "find /home/nova /tmp -newer /home/nova/.profile \\( -type f -o -type l \\) ! -path " + AHEAD + "; true")
    is_so(left == "", f"nothing is left there either: {left}")


def programs(at):
    if not at:
        run("cargo", "build", "--locked", "-p", "nova-server", "--features", "pretend", "--bins", seconds=3600)
        said = json.loads(run("cargo", "metadata", "--no-deps", "--format-version", "1").stdout)
        at = Path(said["target_directory"]) / "debug"
    return [Path(at) / it for it in PROGRAMS]


if __name__ == "__main__":
    ask = argparse.ArgumentParser(description=__doc__)
    ask.add_argument("--programs", help="the folder with the programs, built with the feature `pretend`")
    ask.add_argument("--cut", type=float, default=9, help="for how many seconds the line is gone")
    how = ask.parse_args()
    CUT, KEY, BEGAN, code = how.cut, os.urandom(32).hex(), time.monotonic(), 1
    os.chdir(ROOT)
    with tempfile.TemporaryDirectory(prefix="nova-try") as folder:
        folder = Path(folder)
        folder.chmod(0o755)
        try:
            for it in programs(how.programs):
                # Without what only a debugger reads they are a fifth of it.
                if not shutil.which("strip") or subprocess.run(["strip", "-o", folder / it.name, it]).returncode:
                    shutil.copy(it, folder / it.name)
                (folder / it.name).chmod(0o755)
            shutil.copy(ROOT / "install/install-server.sh", folder)
            certificates(folder)
            # A program that is whole in itself, as the published one is, takes nothing before it.
            MOVES = b"/ld-linux" in (folder / "nova").read_bytes()[:4096]
            if MOVES:
                run("cc", "-shared", "-fPIC", "-O2", "-o", folder / "ahead.so", "tools/ahead.c", "-ldl")
            print(f"Hours pass by {'both clocks' if MOVES else 'the clock on the wall alone'}.")
            all_of_it(folder)
            step("all of it is as it should be")
            code = 0
        except (Wrong, subprocess.SubprocessError, OSError, queue.Empty) as why:
            print(f"{type(why).__name__}: {why}", file=sys.stderr)
            if at := Window.last:
                last = sorted(at.items.values(), key=lambda it: it["n"])[-6:]
                print(f"The last that the window saw: {json.dumps([it['body'] for it in last])}\n{at.byes}", file=sys.stderr)
            for which in ("server", "own"):
                log = docker(*within(which, "sh", "-c", f"tail -20 {WORK[which]}/engine.log"), ok=False)
                print(f"The log of {which}:\n{log.stdout.decode(errors='replace')}", file=sys.stderr)
        finally:
            for which in ("web", "server", "own", "relay"):
                docker("rm", "-f", "-v", box(which), ok=False)
            docker("network", "rm", MINE, ok=False)
    sys.exit(code)
