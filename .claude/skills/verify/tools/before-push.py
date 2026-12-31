#!/usr/bin/env python3
"""The check before a push: what GitHub's machines would turn red and this one can know already, cheapest first.
   before-push.py             all that fits the change. Ends with 0 and keeps that for this commit, or stops with one line
   before-push.py --quick     only what needs no build, in seconds
   before-push.py --base X    against X, not against the newest that the server has of it
A push without it is refused (`tools/cloud/hooks/pre-push`, `.claude/settings.json`). One whose last commit asks GitHub for no test
only keeps work safe, and needs no more than the quick part. Red on purpose: a commit that begins with `test(` may push the red of
tests that are new or changed in it. In a hurry: a line `Unchecked: <why>` in the last commit."""
import glob, json, os, re, shlex, shutil, subprocess, sys, tempfile, time

HERE = os.path.dirname(os.path.abspath(__file__))
START = time.time()
ROOT = os.path.abspath(os.path.join(HERE, *[os.pardir] * 4))
# To its hooks git names the folder it was called for, and then it takes any folder for the top.
for it in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX"): os.environ.pop(it, None)
sys.dont_write_bytecode = True
sys.path.insert(0, os.path.join(ROOT, "tools", "cloud"))
import asks, there

SYSTEM = {"linux": "linux", "darwin": "mac"}.get(sys.platform, "windows")
CARGO = shutil.which("cargo") or os.path.join(os.path.expanduser("~"), ".cargo", "bin", "cargo")
NOT_ON_LINUX = re.findall(r"--exclude (\S+)", asks.NO_LINUX)
# At most so many tests of the parts that were touched. All of them are for GitHub.
MOST = {"engine": 100, "window": 30}
left_out = []


class Red(Exception):
    pass


def git(*words, ok=True):
    done = subprocess.run(["git", *words], capture_output=True, text=True, encoding="utf8", errors="replace")
    if done.returncode and ok: raise Red(f"git {words[0]}: {done.stderr.strip()[:300]}")
    return done.stdout.strip("\n")


def says(words):
    print(f"{time.time() - START:5.0f} s  {words}", flush=True)


class Change:
    """What a push of this commit brings to the server."""

    def __init__(self, commit, base=None):
        self.commit = git("rev-parse", "--verify", f"{commit}^{{commit}}")
        self.tree = git("rev-parse", f"{self.commit}^{{tree}}")
        self.message = git("log", "-1", "--format=%B", self.commit)
        self.subject = self.message.splitlines()[0] if self.message else ""
        # The newest branch of the server that is wholly in this commit; else where it left `next`.
        tips = git("for-each-ref", "--merged", self.commit, "--sort=-committerdate", "--count=1", "--format=%(objectname)", "refs/remotes/origin", ok=False)
        self.base = git("rev-parse", "--verify", f"{base}^{{commit}}") if base else tips or git("merge-base", self.commit, "origin/next", ok=False)
        if not self.base: raise Red("no branch of the server is known here, so what is new cannot be told. `git fetch origin next`, or --base <commit>")
        self.files = [it for it in git("diff", "--no-renames", "--name-only", "--diff-filter=d", self.base, self.commit).splitlines()]
        self.gone = git("diff", "--no-renames", "--name-only", "--diff-filter=D", self.base, self.commit).splitlines()
        self.on_purpose, self.red = self.subject.startswith("test("), False

    def added(self):
        """Each new line as (file, number, words)."""
        return self.lines(git("diff", "-U0", "--no-color", "--no-ext-diff", self.base, self.commit))

    def last(self):
        """The new lines of the last commit alone."""
        return self.lines(git("show", "-U0", "--no-color", "--no-ext-diff", "--first-parent", "--format=", self.commit))

    def on_the_way(self):
        """The same for each commit that the server does not have, with its message: what is taken out again later goes up too."""
        return self.lines(git("log", "-p", "--cc", "-U0", "--no-color", "--no-ext-diff", "--format=+++ b/the message of %h%n@@ +1 @@%n%w(0,1,1)%B%w(0,0,0)", self.commit, f"^{self.base}", "--not", "--remotes=origin"))

    def lines(self, text):
        file, no = "", 0
        for line in text.splitlines():
            if line.startswith("+++ "): file = line[6:]
            elif line.startswith("@@"): no = int(re.search(r"\+(\d+)", line)[1])
            elif line.startswith(("+", " ")):
                yield file, no, line[1:]
                no += 1

    def engine(self): return [it for it in self.files + self.gone if it.startswith(("crates/", "Cargo.", "rust-toolchain"))]
    def window(self): return [it for it in self.files + self.gone if it.startswith("window/") and not it.startswith("window/tests/")]
    def builds(self): return [it for it in self.engine() + self.window() if not it.endswith((".md", ".txt", ".py"))]


# What needs no build.

def the_message(change):
    """The `Test:` and `Look:` lines, as cloud.yml will read them."""
    try: jobs = asks.jobs(change.message)
    except SystemExit as why: raise Red(f"{why}\n  In a filter stands no \\ ' \" ` $. The systems are linux, windows, mac; the parts engine, window, kit.")
    known = {}
    for job in jobs:
        on, part = job["name"].split()[:2]
        if part == "start":
            for one in re.findall(r"(?:^|\.\.|--git )([0-9a-f]{7,40})\b", job["only"]):
                if not git("rev-parse", "-q", "--verify", one + "^{commit}", ok=False).strip():
                    raise Red(f"There is no commit {one} here, and GitHub would build it. Copy it from `git rev-parse`, or fetch it first.")
        if part not in ("engine", "window"): continue
        if (on, part) not in known: known[on, part] = there.tests(ROOT, part, on)
        said = re.sub(r"^\((.*)\) - test\(/\(.*\)\$/\)$", r"\1", job["only"])
        try: found = there.chosen(job["only"], known[on, part], there.programs(ROOT, part))
        except there.Wrong as why: raise Red(f"The filter of `{on}:{part}:{said}` cannot be read: {why}")
        runs = [it for it in found if job.get("look") or not it.ignored]
        if runs: continue
        if found: raise Red(f"`Test: {on}:{part}:{said}` names only tests that run when they are asked for ({found[0].name}). Make it a `Look:` line.")
        elsewhere = [it for it in ("linux", "windows", "mac") if it != on and there.chosen(said, there.tests(ROOT, part, it))]
        raise Red(f"`{on}:{part}:{said}` names no test, and that run would be red. " + (f"They are there on {' and '.join(elsewhere)}." if elsewhere else
                  f"See what there is: python3 tools/cloud/there.py '{on}:{part}:<filter>'"))
    if not jobs:
        if change.builds(): left_out.append("the last commit has no `Test:` line, so GitHub runs nothing for it")
        return
    asked = {tuple(job["name"].split()[:2]) for job in jobs}
    for part, touched in (("engine", change.engine()), ("window", change.window())):
        if touched and not any(it[1] == part for it in asked): left_out.append(f"the {part} was changed and no `Test:` line asks for it")
        ours = [it for it in touched if it.endswith(".rs")]
        for on, sign in (("windows", r"(^|/)win(dows)?[/._]|windows/"), ("mac", r"(^|/)mac[/._]")):
            if any(re.search(sign, it.replace("nova-windows", "")) for it in ours) and (on, part) not in asked:
                left_out.append(f"files that only {on} builds were changed and no `Test: {on}:{part}:` asks for them")


KEYS = re.compile(r"-----BEGIN [A-Z ]*PRIVATE KEY-----|\bgh[pousr]_[A-Za-z0-9]{36}\b|\bgithub_pat_\w{60,}|\bsk-(?:ant-|proj-)?[A-Za-z0-9_-]{32,}|\bAKIA[0-9A-Z]{16}\b|\bxox[abprs]-\d[\w-]{20,}|\bAIza[\w-]{35}\b")
# The folder of a person. Names that stand for anybody are none.
HOME = re.compile(r"(?:/Users/|/home/|[A-Za-z]:[\\/]+Users[\\/]+)([A-Za-z0-9][\w.-]*)")
ANYBODY = re.compile(r"(?i)^(me|you|user|username|name|someone|somebody|person|runner\w*|public|shared|default|max|ann?a?|ada|bob|kim|sam|jo|alice|x+|a|b|u|p|test\w*|example|nobody|linuxbrew)$")


def the_words(change):
    """What nobody may push: a key, a folder of a person, what git left of a clash, a long dash or a middle dot."""
    for file, no, it in [*change.added(), *change.on_the_way()]:
        if file.startswith("window/vendor/"): continue
        who = file.startswith("the message") and HOME.search(it)
        if who and not ANYBODY.match(who[1]): raise Red(f"{file}, line {no}, names the folder of a person: {who[0]}. This repository is public.")
        if KEYS.search(it) and not re.search(r"(?i)pretend|fake|example|0{8}|x{8}|1234", it): raise Red(f"{file}:{no} looks like a key. Take it out of every commit that has it, and make a new one where it was real.")
    lines = [("the message", n + 1, it) for n, it in enumerate(change.message.splitlines())]
    for file, no, it in [*lines, *change.added()]:
        if file.startswith("window/vendor/"): continue
        if re.match(r"(<{7}|>{7}) \S", it): raise Red(f"{file}:{no} still has what git left of a clash.")
        if file == "the message" and re.search("[\u2014\u00b7]", it): raise Red(f"{file}, line {no}, has a long dash or a middle dot. Write a comma, a colon or two sentences.")


def the_clash(change):
    """Whether it still goes into `next`. No run is red for it, whoever joins it has the work."""
    if not git("rev-parse", "--verify", "-q", "origin/next", ok=False): return
    done = subprocess.run(["git", "merge-tree", "--write-tree", "--name-only", "--no-messages", change.commit, "origin/next"], capture_output=True, text=True)
    # An older git knows no such words and ends with more than 1.
    if done.returncode == 1: left_out.append(f"it clashes with `next` in {', '.join(done.stdout.split()[1:4])}")


def the_format(change):
    """How a file is set out turns no run red, so it is only said."""
    rustfmt = os.path.join(os.path.dirname(CARGO), "rustfmt")
    if not os.path.exists(rustfmt) or git("rev-parse", "HEAD") != change.commit: return
    for at, start in ((".", "crates/"), ("window", "window/")):
        ours = [os.path.join(ROOT, it) for it in change.files if it.startswith(start) and it.endswith(".rs") and "/vendor/" not in it]
        if not ours: continue
        done = subprocess.run([rustfmt, "--edition", "2024", "--check", "-l", *ours], capture_output=True, text=True, cwd=os.path.join(ROOT, at))
        # It goes on into the files that those name. Theirs are not ours.
        wrong = [it for it in done.stdout.splitlines() if os.path.realpath(it) in {os.path.realpath(one) for one in ours}]
        if wrong: left_out.append(f"{len(wrong)} changed files are not set out as cargo fmt does it, {os.path.relpath(wrong[0], ROOT)} is one: cargo fmt{'' if at == '.' else ' in window'}")


# What needs a build. The same words for cargo each time, so that nothing is built twice.

def cargo(words, at, limit=None, env=None):
    """(exit code, all it said). None as the code: the time was over."""
    with tempfile.TemporaryFile() as out:
        run = subprocess.Popen(words, cwd=os.path.join(ROOT, at), stdout=out, stderr=subprocess.STDOUT, env={**os.environ, "CARGO_TERM_COLOR": "never", **(env or {})})
        try: done = run.wait(limit)
        except subprocess.TimeoutExpired:
            run.terminate()
            run.wait()
            done = None
        out.seek(0)
        return done, out.read().decode("utf8", "replace").replace("\r\n", "\n")


def not_for_linux(file):
    """An example that uses a crate which Linux does not have. GitHub builds no examples there."""
    if SYSTEM != "linux" or "/examples/" not in file: return False
    with open(os.path.join(ROOT, file), encoding="utf8", errors="replace") as text: return bool(re.search("|".join(NOT_ON_LINUX).replace("-", "_"), text.read()))


def compiles(what, words, at, mend):
    begun = time.time()
    done, said = cargo(words, at)
    faults = re.findall(r"^(\S+?):\d+:\d+: error.*$", said, re.M)
    if done and faults and all(map(not_for_linux, faults)): left_out.append(f"{', '.join(sorted(set(faults)))}: it does not build on Linux")
    elif done:
        why = next((it for it in re.finditer(r"^(\S+?):\d+:\d+: error.*$", said, re.M) if not not_for_linux(it[1])), None) or re.search(r"^error.*(?:\n.*){0,3}", said, re.M)
        raise Red(f"{what} does not compile: {why[0].strip() if why else said[-400:]}\n  {mend}\n  Was it so before you began? Then nothing can be tested here: a line `Unchecked: <why>` in the last commit.")
    says(f"{what} compiles ({time.time() - begun:.0f} s)")
    return said


def the_types(change):
    """All that uses what was changed, tests and examples too: what broke at GitHub was nearly always a user of it elsewhere."""
    own = [f"--exclude={it}" for it in NOT_ON_LINUX] if SYSTEM == "linux" else []
    if any(not it.endswith((".md", ".txt")) for it in change.engine()):
        words = [CARGO, "check", "--locked", "--workspace", *own, "--lib", "--bins", "--tests", "--examples", "--keep-going", "--message-format=short"]
        said = compiles("the engine", words, ".", " ".join(["cargo", *words[1:-1]]))
        ours = {it for it in re.findall(r"^(\S+?):\d+:\d+: warning", said, re.M) if it.replace("\\", "/") in change.files}
        if ours: left_out.append(f"warnings in what you changed: {', '.join(sorted(ours)[:4])}")
        if own and any(re.match(r"crates/(%s)/" % "|".join(NOT_ON_LINUX), it) for it in change.files): left_out.append(f"{', '.join(NOT_ON_LINUX)}: they do not build on Linux")
    if SYSTEM == "linux":
        for system, name in (("win", "Windows"), ("mac", "a Mac")):
            compiles(f"the window for {name}", ["bash", os.path.join(HERE, "window-types.sh"), system], "window", f".claude/skills/verify/tools/window-types.sh {system}")
    else: left_out.append(f"the types for other systems than this one ({SYSTEM})")


FN = re.compile(r"^( *)(?:pub(?:\([^)\n]*\))? )?(?:async |const |unsafe )*fn (\w+)", re.M)
READS = re.compile(r"CARGO_MANIFEST_DIR|include_str!\(")
OWN_CALLS = re.compile(r"(?<![\w.:])(\w+)\(")
CALLS = re.compile(r"\b(\w+)::(\w+)\(")
OPENS = re.compile(r"Screen::|opened\(|World::|\.frame\(|set_viewport\(|Command::new\((?!\"git\"|\"\)|\\)|tempdir\(|Builder::new\(")


def functions(text):
    """Each function: (name, its text, its first line)."""
    line, seen = 1, 0
    for it in FN.finditer(text):
        line, seen = line + text.count("\n", seen, it.start()), it.start()
        line_end = text.find("\n", it.start())
        end = line_end if text[it.start():line_end].rstrip().endswith("}") else text.find("\n" + it[1] + "}", it.start())
        yield it[2], text[it.start():end if end > 0 else len(text)], line


def guards(part, all_tests):
    """The tests that read files of this repository and start nothing: no window, no engine, no program, no folder of their own. Found by what they do, so a new one is in it."""
    texts, readers = {}, {}
    for base in ("window/src", "crates"):
        for folder, _, names in os.walk(os.path.join(ROOT, base)):
            for name in names:
                if not name.endswith(".rs"): continue
                path = os.path.join(folder, name)
                with open(path, encoding="utf8", errors="replace") as file: text = file.read()
                texts[os.path.relpath(path, ROOT).replace(os.sep, "/")] = text
                if READS.search(text):
                    module = os.path.basename(folder) if name == "mod.rs" else name[:-3]
                    readers.setdefault(module, set()).update(fn for fn, body, _ in functions(text) if READS.search(body))
    by_file, out = {}, []
    for test in all_tests:
        if not test.ignored: by_file.setdefault(test.file, {})[test.line] = test
    from_elsewhere = lambda words: any(name in readers.get(module, ()) for module, name in CALLS.findall(words))
    for file, tests in by_file.items():
        text = texts.get(file, "")
        if not READS.search(text) and not from_elsewhere(text): continue
        ours = {name: (body, line) for name, body, line in functions(text)}
        calls = {name: set(OWN_CALLS.findall(body)) for name, (body, _) in ours.items()}
        # Who calls one that reads does so too, and who calls one that opens a window opens it.
        def with_callers(those):
            more = those
            while more:
                more = {name for name in ours if name not in those and calls[name] & more}
                those |= more
            return those
        reads = with_callers({name for name, (body, _) in ours.items() if READS.search(body) or from_elsewhere(body)})
        opens = with_callers({name for name, (body, _) in ours.items() if OPENS.search(body)})
        out += [tests[line] for name, (body, line) in ours.items() if line in tests and name in reads - opens and "async fn" not in body[:80]]
    return out


def touched(change, part, all_tests):
    """The tests that the last commit made or changed, and all that lie near to the change, nearest first: new or changed ones, those
    in changed files, those of the same module."""
    lines, last = {}, {}
    for file, no, _ in change.added(): lines.setdefault(file, []).append(no)
    for file, no, _ in change.last(): last.setdefault(file, []).append(no)
    by_file = {}
    for test in all_tests:
        if not test.ignored: by_file.setdefault(test.file, []).append(test)
    new, newest, near, module = [], [], [], []
    for file, tests in by_file.items():
        tests.sort(key=lambda it: it.line)
        for n, test in enumerate(tests):
            end = tests[n + 1].line if n + 1 < len(tests) else 1 << 30
            for those, which in ((lines, new), (last, newest)):
                if any(test.line - 3 <= no < end - 3 for no in those.get(file, [])): which.append(test)
        if file in lines: near += tests
    for file in change.files + change.gone:
        if not file.endswith((".rs", ".css")): continue
        parts = file.split("/")
        inside, crate = (parts[2:], "nova-window") if parts[0] == "window" else (parts[3:], parts[1])
        if (crate == "nova-window") != (part == "window") or not inside: continue
        path = [it for it in re.sub(r"\.\w+$", "", "/".join(inside)).split("/") if it not in ("mod", "lib", "main", "tests")]
        for depth in range(len(path), 0, -1):
            start = "::".join(path[:depth]) + "::"
            module += [(len(path) - depth, it) for it in all_tests if not it.ignored and it.package == crate and it.name.startswith(start)]
    ordered = list(dict.fromkeys([*new, *near, *(it for _, it in sorted(module, key=lambda it: it[0]))]))
    return newest, ordered


def the_tests(change):
    """All guards, and of the rest what lies nearest to the change."""
    with open(os.path.join(HERE, "known-reds.txt"), encoding="utf8") as file: known = [it.strip() for it in file if it.strip() and it[0] != "#"]
    never = re.compile(rf"({asks.NOT_ON_LINUX}|{asks.WINDOW_NOT_ON_LINUX})$") if SYSTEM == "linux" else None
    for part, at in (("engine", "."), ("window", "window")):
        all_tests = there.tests(ROOT, part, SYSTEM)
        watch = guards(part, all_tests)
        new, near = touched(change, part, all_tests)
        if near and part == "window" and SYSTEM == "linux" and not glob.glob("/usr/share/vulkan/icd.d/lvp*"):
            left_out.append("tests that draw the window: apt-get install mesa-vulkan-drivers libvulkan1")
            near = []
        near = [it for it in near if it not in watch and not (never and never.search(it.name))]
        if len(near) > MOST[part]:
            left_out.append(f"{len(near) - MOST[part]} of {len(near)} tests of the touched parts of the {part}")
            near = near[:MOST[part]]
        crates = sorted({it.package for it in watch + near})
        if not crates: continue
        words = [CARGO, "nextest", "run", "--locked", "--tests", *(f"-p={it}" for it in crates if part == "engine")]
        compiles(f"the tests of the {part}", [*words, "--no-run"], at, f"cd {at} && cargo nextest run --locked --tests --no-run")
        for what, those in (("guards", watch), ("near tests", near)):
            if those: green(change, part, at, what, those, words, known, {it.name for it in new})


# TMT and TERM are how nextest says it of a second try. What we end when the time is over is no fault of a test.
HUNG = ("TIMEOUT", "TMT", "SIGTERM", "TERM", "SIGKILL", "KILL")


def how_they_ended(said):
    """Each test that was not green: the last word of nextest on it, which is `TRY 2 FAIL` when it was tried again."""
    ends = {it[1]: it[0] for it in re.findall(r"^\s+(?:TRY \d+ )?([A-Z][A-Z+-]*)(?: SIG)?(?: \d+(?:/\d+)?)?(?: \+ LEAK)? \[.*?\] +(?:\(.*?\) +)?(\S+ \S+)$", said, re.M)}
    return {it: how for it, how in ends.items() if how not in ("PASS", "FLAKY", "LEAK", "SLOW", "TERMINATING")}


def came_with_the_base(change, said, test):
    """A guard that names files, and none of them was changed, nor the guard, nor anything beside it that reads files for a guard:
    whoever wrote that has to mend it, not who stands on it."""
    text = re.search(rf"thread '{re.escape(test.name)}'.*?panicked at .*\n((?:.*\n)*?) *(?:note: run with|stack backtrace:)", said)
    names = {it.lstrip("./") for it in re.findall(r"[\w./-]*\w\.(?:rs|css|html|js|json|toml|svg)\b", text[1])} if text else set()
    ours = change.files + change.gone
    helps = lambda one: one.endswith(".rs") and os.path.dirname(one) == os.path.dirname(test.file) and (not os.path.exists(os.path.join(ROOT, one)) or READS.search(open(os.path.join(ROOT, one), encoding="utf8").read()))
    return bool(names) and test.file not in ours and not any(map(helps, ours)) and not any(f"/{one}".endswith(f"/{it}") or it.endswith(f"/{one}") for it in names for one in ours)


def green(change, part, at, what, those, words, known, new):
    """Runs them, and says which red is a fault."""
    begun = time.time()
    crates = {}
    for it in those: crates.setdefault(it.package, []).append(it.name)
    only = " + ".join(f"(package({crate}) & test(/^({'|'.join(sorted(names))})$/))" for crate, names in crates.items())
    how = [f"--tool-config-file=nova:{os.path.join(HERE, 'before-push.toml')}", "--profile=before-push", *(["--retries=0"] if what == "guards" else [])]
    done, said = cargo([*words, *how, "-E", only], at, LIMIT, as_nobody())
    ended = how_they_ended(said)
    if done and not ended: raise Red(f"the {what} of the {part} did not run: {said.strip()[-400:]}")
    if done is None: left_out.append(f"some {what} of the {part}: they were not through after {LIMIT} s")
    hung = [it for it, how in ended.items() if how in HUNG]
    if hung: left_out.append(f"{len(hung)} that did not come to an end here, {hung[0]} is one")
    name = lambda it: it.split(" ", 1)[1]
    mine = [it for it, how in ended.items() if how not in HUNG and not any(old in it for old in known)]
    meant = [it for it in mine if change.on_purpose and name(it) in new]
    inherited = {it.name for it in those if what == "guards" and came_with_the_base(change, said, it)}
    before = [it for it in mine if it not in meant and name(it) in inherited]
    bad = [it for it in mine if it not in meant and it not in before]
    if before: left_out.append(f"RED on the commit you began with, by files that you did not change: {', '.join(map(name, before))}. GitHub is red too where it is asked")
    if meant:
        change.red = True
        left_out.append(f"red on purpose: {', '.join(map(name, meant))}")
    if bad:
        why = re.search(rf"thread '{re.escape(name(bad[0]))}'.*?panicked at (.*\n.*)", said)
        crate = "" if part == "window" else f"-p {bad[0].split(' ')[0].split(':')[0]} "
        raise Red(f"{len(bad)} of the {what} of the {part} {'is' if len(bad) == 1 else 'are'} red: {', '.join(map(name, bad[:4]))}\n  {why[1][:900] if why else ''}\n"
                  f"  {'cd window && ' if part == 'window' else ''}cargo nextest run --locked {crate}-E 'test(={name(bad[0])})'")
    says(f"{len(those)} {what} of the {part} are green ({time.time() - begun:.0f} s)")


# Seconds for each of the four runs of tests.
LIMIT = 40


def as_nobody():
    """Nova does not run as root, and to root no file is forbidden."""
    if SYSTEM == "windows" or os.getuid() != 0: return {}
    host = re.search(r"host: (\S+)", subprocess.run([os.path.join(os.path.dirname(CARGO), "rustc"), "-vV"], capture_output=True, text=True).stdout)[1]
    may = subprocess.run(["setpriv", "--reuid", "nobody", "--regid", "nogroup", "--clear-groups", "ls", os.path.join(ROOT, "window")], capture_output=True)
    if may.returncode:
        left_out.append("the tests ran as root, because nobody else may read this folder")
        return {}
    # Some tests make their folder in there. What was built stays root's.
    for it in ("target", "window/target"):
        if os.path.isdir(os.path.join(ROOT, it)): os.chmod(os.path.join(ROOT, it), 0o1777)
    home = "/tmp/before-push-home"
    os.makedirs(home, exist_ok=True)
    shutil.chown(home, "nobody", "nogroup")
    return {f"CARGO_TARGET_{host.upper().replace('-', '_')}_RUNNER": f"setpriv --reuid nobody --regid nogroup --clear-groups env HOME={home}"}


# What is kept, and who asks for it.

def receipts():
    return os.path.abspath(os.path.join(ROOT, subprocess.run(["git", "rev-parse", "--git-common-dir"], capture_output=True, text=True, cwd=ROOT).stdout.strip(), "before-push.txt"))


def keep(change, how, words):
    with open(receipts(), "a", encoding="utf8") as file: file.write(f"{change.tree} {how} {change.base} {time.strftime('%Y-%m-%d %H:%M')} {change.commit[:10]} {words}\n")


def was_green(change):
    """For exactly these files, and since a commit that is not newer than what the push begins with. With a red on purpose only as long
    as the last commit says so, and what does not lie here only with the message that was read then."""
    if not os.path.exists(receipts()): return False
    with open(receipts(), encoding="utf8") as file: kept = re.findall(rf"^{change.tree} (green|red-on-purpose) (\w+) \S+ \S+ (\w+)", file.read(), re.M)
    here = change.tree == git("rev-parse", "HEAD^{tree}")
    kept = [base for how, base, commit in kept if (how == "green" or change.on_purpose) and (here or change.commit.startswith(commit))]
    return any(subprocess.run(["git", "merge-base", "--is-ancestor", base, change.base], capture_output=True).returncode == 0 for base in set(kept))


def unchecked(change):
    said = re.search(r"^Unchecked:[ \t]*(.*)$", change.message, re.M)
    if said and len(said[1].strip()) < 10: raise Red("`Unchecked:` needs its reason in the same line.")
    return said and said[1].strip()


def quick(change):
    # The filters are looked up in the files that lie here.
    if change.tree == git("rev-parse", "HEAD^{tree}"): the_message(change)
    the_words(change)
    the_clash(change)
    the_format(change)


def for_hook(commit):
    """What the hooks ask: the quick part anew, and a green result for exactly this tree where GitHub is to build it."""
    if not git("rev-list", "--max-count=1", commit, "--not", "--remotes=origin"): return
    change = Change(commit)
    why = unchecked(change)
    if why:
        keep(change, "unchecked", why)
        print(f"before-push: {change.commit[:10]} goes UNCHECKED: {why}", file=sys.stderr)
        return
    quick(change)
    if not change.builds() or not re.search("^(Test|Look):", change.message, re.M): return
    if not was_green(change):
        raise Red(f"no green check for {change.commit[:10]} yet. Run .claude/skills/verify/tools/before-push.py, then push. Only to keep it at the server: a last commit without `Test:` lines.")


# `git push` where a command can begin, whatever stands before it and between the two words.
PUSH = re.compile(r"(?:^|[\n;&|({]|\b(?:then|do|else)\s)\s*(?:(?:\w+=\S*|env|command|exec|time|nohup|nice(?:\s+-n\s*\d+)?|timeout\s+\S+)\s+)*git((?:\s+(?:-[cC]\s+\S+|--?[\w-]+(?:=\S+)?))*)\s+push\b([^\n;&|)}]*)")


def pushed(words):
    """What `git push <words>` sends: the names before the colon, or HEAD."""
    try: words = shlex.split(words)
    except ValueError: words = words.split()
    names = [it for at, it in enumerate(words) if not it.startswith("-") and not re.match(r"\d?>", it) and words[at - 1:at] not in (["-o"], ["--push-option"], ["--repo"])]
    if not any(it.split("=")[0] == "--repo" for it in words): names = names[1:]
    if any(it in ("--all", "--branches", "--mirror") for it in words): raise Red("push one branch by its name, so that each can be looked at.")
    if not names: return [] if "--tags" in words else ["HEAD"]
    return [it for it in (name.lstrip("+").split(":")[0] for name in names) if it]


def for_claude():
    """The words that an agent wants to run come as JSON. Ends with 2 when they push what was not checked."""
    said = sys.stdin.read()
    asked = json.loads(said)
    words = asked.get("tool_input", {}).get("command", "")
    for push in PUSH.finditer(words):
        if re.search(r"\s(--delete|-d|--dry-run|-n)\b", push[2]): continue
        if "--no-verify" in push[2]: raise Red("not with --no-verify. In a hurry: a line `Unchecked: <why>` in the last commit.")
        if re.search(r"\bgit\b[^\n;&|]*\s(commit|merge|rebase|cherry-pick|am)\b", words[:push.start() + 1]): raise Red("commit first, then run .claude/skills/verify/tools/before-push.py, then push, each by itself.")
        folder = re.search(r"-C\s+(\S+)", push[1])
        ways = [it.strip("'\"") for it in re.findall(r"(?:^|[\n;&|({])\s*cd\s+(\"[^\"]*\"|'[^']*'|[^\s;&|)]+)", words[:push.start() + 1])]
        at = os.path.join(asked.get("cwd") or ".", *(os.path.expanduser(os.path.expandvars(it)) for it in ways + ([folder[1].strip("'\"")] if folder else [])))
        if not os.path.isdir(at): raise Red(f"which folder is {at}? Say it in full: git -C <folder> push")
        os.chdir(at)
        top = os.path.realpath(git("rev-parse", "--show-toplevel", ok=False) or "/")
        if top != os.path.realpath(ROOT):
            # Another worktree has its own files and its own check.
            its = os.path.join(top, os.path.relpath(os.path.abspath(__file__), ROOT))
            if os.path.exists(its) and os.path.realpath(git("rev-parse", "--git-common-dir")) == os.path.dirname(os.path.realpath(receipts())):
                done = subprocess.run([sys.executable, its, "--claude"], input=json.dumps({"cwd": top, "tool_input": {"command": "git push" + push[2]}}), text=True)
                if done.returncode == 2: sys.exit(2)
            continue
        os.chdir(ROOT)
        for name in pushed(push[2]):
            full = git("rev-parse", "--symbolic-full-name", name, ok=False)
            if not full.startswith("refs/tags/"): for_hook(name if git("rev-parse", "-q", "--verify", f"{name}^{{commit}}", ok=False) else "HEAD")


def lies_here():
    """The files that are here and how often another commit was taken out: both the same after the check as before it."""
    if git("status", "--porcelain", "--untracked-files=no") or git("status", "--porcelain", "--", "crates", "window", "tools", ".cargo", "assets"):
        raise Red("there is something that is not in the commit. Commit it, or take it away: what is tested has to be what is pushed.")
    return git("rev-parse", "HEAD^{tree}"), git("rev-list", "--walk-reflogs", "--count", "HEAD", ok=False)


def main():
    words = sys.argv[1:]
    if words[:1] == ["--claude"]: return for_claude()
    os.chdir(ROOT)
    if words[:1] == ["--hook"]:
        # As git tells it to pre-push: <local ref> <local commit> <remote ref> <remote commit>
        for line in sys.stdin:
            _, commit, ref, _ = line.split()
            if ref.startswith("refs/heads/") and commit.strip("0"): for_hook(commit)
        return
    base = words[words.index("--base") + 1] if "--base" in words else None
    change = Change("HEAD", base)
    only_quick = "--quick" in words
    before = only_quick or lies_here()
    says(f"{change.commit[:10]} {change.subject[:60]}: {len(change.files) + len(change.gone)} files since {change.base[:10]}")
    why = unchecked(change)
    if why: return print(f"UNCHECKED: {why}")
    quick(change)
    says("the message, the words and the filters are right")
    if not only_quick and change.builds():
        if not os.path.exists(CARGO): raise Red("there is no cargo here, so nothing was built. Where that stays so: a line `Unchecked: no cargo on this machine` in the last commit.")
        the_types(change)
        the_tests(change)
    if not only_quick:
        if lies_here() != before: raise Red("the files were changed while they were checked. Once more, please.")
        keep(change, "red-on-purpose" if change.red else "green", f"{time.time() - START:.0f} s")
    for it in left_out: print(f"  NOT checked: {it}")
    if not only_quick: print(f"  NOT checked: what only {'Windows and a Mac do' if SYSTEM == 'linux' else 'the other systems do'}, all other tests, and whether it is what a person wants")
    says("green" if not only_quick else "green, as far as one sees without a build")


if __name__ == "__main__":
    try: main()
    except Red as why:
        print(f"before-push: {why}", file=sys.stderr)
        sys.exit(2 if sys.argv[1:2] == ["--claude"] else 1)
