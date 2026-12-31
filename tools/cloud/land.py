#!/usr/bin/env python3
"""Lands what is ready: joins all of it on the base, has that tree tested once, and moves the base to exactly that commit.

   land.py join --ready 668            what it would join. Reads the newest READY: line of each branch from that issue, or from a file, or `-`
   land.py join --ready 668 --push     does it: a new branch naid/land-<n>, which asks for all tests
   land.py look <n>                    how it stands. With --push it asks the red tests of each piece alone, and of the base
   land.py join --ready 668 --again <n> --without <branch> --push      the pieces of a landing once more, by their newest lines
   land.py move <n> --move-the-base    the base goes forward to the commit that was green. Without the word it only says so

   READY: naid/a-branch 1234567 nobody sees it
   READY: naid/a-branch 1234567 seen, approved: entry 13

A piece of which its line does not say whether a person sees something new is left out, and so is one that is seen without a yes. In an
issue only what the owner of the repository wrote counts, and a yes only where the comment begins with LEAD:.
Clashes that the preview branch solved are solved the same way, and it says which. Its last line is always what to do next."""
import argparse, collections, datetime, json, os, pathlib, re, shlex, subprocess, sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import asks, tells

WHOLE = ["linux:engine", "linux:window", "windows:engine", "windows:window"]
# Who changes one of these shows something, whatever the line says.
SHOWS = (".css", ".svg", ".wgsl")
Ready = collections.namedtuple("Ready", "branch head seen yes")


def out(*a, ok=False, at=None):
    done = subprocess.run(a, capture_output=True, text=True, errors="replace", cwd=at, env={**os.environ, "LC_ALL": "C", "GIT_EDITOR": "true"})
    if done.returncode and not ok: sys.exit(f"{' '.join(a[:6])}: {(done.stderr or done.stdout).strip()}\nNEXT: mend that and say the same again")
    return done
def git(*a, **k): return out("git", *a, **k).stdout.strip()
def yes(*a, **k): return out("git", *a, ok=True, **k).returncode == 0
def heads(): return {l.split("\trefs/heads/")[1]: l.split("\t")[0] for l in git("ls-remote", "--heads", "origin").splitlines()}
def fetch():
    git("fetch", "-q", "origin", "+refs/heads/*:refs/remotes/origin/*", *(["--unshallow"] if git("rev-parse", "--is-shallow-repository") == "true" else []))
def repo(): return "/".join(re.split(r"[/:]", re.sub(r"(\.git)?/?$", "", git("remote", "get-url", "origin")))[-2:])
def github(path, *more, ok=False): return out("gh", "api", f"repos/{repo()}/{path}", *more, ok=ok).stdout
def next_is(what): print(f"NEXT: {what}")
ME = "python3 tools/cloud/land.py"


def said_ready(comments, owner="naidx0"):
    """The newest READY: line of each branch. Comments: who wrote it, and what."""
    got = {}
    for who, body in comments:
        if who != owner: continue
        for line in re.findall(r"^\W*READY(?: again)?:.*$", body, re.M):
            branch = re.search(r"\b(?:naid|claude|work)/[\w./-]*\w", line)
            if not branch: continue
            # Also a line that lacks something takes the one before it back.
            rest = line[branch.end():]; head = re.search(r"\b[0-9a-f]{7,40}\b", rest); word = re.search(r"\bapproved:\s*(.*\w)", rest)
            seen = False if "nobody sees it" in rest else True if word or re.search(r"\bseen\b", rest) else None
            got[branch[0]] = Ready(branch[0], head and head[0], seen, word[1] if word and body.lstrip("*_ \n").startswith("LEAD:") else None)
    return list(got.values())


def read_ready(where):
    if where.isdigit():
        said = [json.loads(l) for l in github(f"issues/{where}/comments?per_page=100", "--paginate", "--jq", ".[] | [.user.login, .body] | @json").split("\n") if l]
        return said_ready(said, repo().split("/")[0])
    # Who gives a file by hand is the lead.
    return said_ready([("", "LEAD:\n" + (sys.stdin.read() if where == "-" else pathlib.Path(where).read_text()))], "")


def why_not(it, base, there):
    """Why a piece is not joined, or None."""
    if it.branch not in there: return "there is no such branch"
    if not it.head: return "its newest line names no commit"
    if not yes("merge-base", "--is-ancestor", it.head, there[it.branch]): return f"{it.head[:9]} is not on that branch"
    shows = [f for f in git("diff", "--name-only", "-z", f"{base}...{it.head}").split("\0") if f.endswith(SHOWS)]
    if it.seen is None: return 'its line does not say whether a person sees something new: "nobody sees it", or "seen, approved: ..."'
    if it.seen and not it.yes: return "a person sees something new, and no yes is named by a lead"
    if shows and not it.yes: return f"it says that nobody sees it, and changes {', '.join(shows[:3])}: look, and name the yes"


class Tree:
    """A small clone within .git for joining. The checkout of who runs this stays as it is, and so do the clashes that they solved for
    themselves: here git knows only those of one preview."""
    def __init__(self, preview=None):
        self.at = os.path.join(git("rev-parse", "--path-format=absolute", "--git-common-dir"), "land", re.sub(r"\W", "-", preview or "none")); self.preview = preview
        if not os.path.exists(os.path.join(self.at, ".git")): git("clone", "-q", "--shared", "--no-checkout", git("rev-parse", "--path-format=absolute", "--git-common-dir"), self.at)
        for k in ("user.name", "user.email"): git("config", k, git("config", k), at=self.at)
    def on(self, commit): out("git", "merge", "--abort", ok=True, at=self.at); git("checkout", "-qf", "--detach", commit, at=self.at)
    def up(self, *names):
        """What was joined here goes up from the repository itself, with its remote and its hooks. All of it or nothing."""
        for commit, _ in names: git("fetch", "-q", self.at, commit)
        git("push", "-q", "--atomic", "origin", *(f"{commit}:refs/heads/{name}" for commit, name in names))
    def merge(self, commit, words):
        """What clashes, and what was solved as before."""
        done = out("git", "-c", "rerere.enabled=true", "-c", "rerere.autoupdate=true", "merge", "-q", "--no-ff", "-m", words, commit, ok=True, at=self.at)
        if not done.returncode: return [], []
        left = git("diff", "--name-only", "--diff-filter=U", at=self.at).splitlines()
        solved = re.findall(r"(?:Resolved|Staged) '(.*)' using previous resolution", done.stdout + done.stderr)
        if left or not solved:
            out("git", "merge", "--abort", ok=True, at=self.at)
            return left or [(done.stderr or done.stdout).strip()[:200]], []
        git("commit", "-q", "--no-edit", at=self.at)
        return [], sorted(set(solved))
    def learn(self, base, preview):
        """How the merges of the preview solved their clashes, kept by git's rerere. Each is looked at once."""
        known = pathlib.Path(self.at, ".git/learnt"); have = set(known.read_text().split()) if known.exists() else set()
        for line in git("log", "--merges", "--reverse", "--format=%H %P", f"{base}..{preview}").splitlines():
            it, *parents = line.split()
            if it in have or len(parents) != 2: continue
            if out("git", "merge-tree", "--write-tree", *parents, ok=True).returncode == 1:
                same = ("-c", "rerere.enabled=true")
                self.on(parents[0]); out("git", *same, "merge", "-q", "--no-commit", parents[1], ok=True, at=self.at)
                for name in git("diff", "--name-only", "--diff-filter=U", at=self.at).splitlines(): out("git", "checkout", "-q", it, "--", name, ok=True, at=self.at)
                out("git", *same, "rerere", ok=True, at=self.at); git("reset", "-q", "--hard", at=self.at)
            with open(known, "a") as f: f.write(it + "\n")


Landing = collections.namedtuple("Landing", "name head base onto pieces said tests")
def landing(n, there):
    """What a landing says of itself."""
    name = f"naid/land-{n}"
    if name not in there: sys.exit(f"there is no {name}\nNEXT: {ME} join --ready <issue>")
    said = git("log", "-1", "--format=%B", there[name]); onto = re.search(r"^Onto: (\S+) (\S+)$", said, re.M)
    if not onto: sys.exit(f"{name} is no landing\nNEXT: {ME} join --ready <issue>")
    pieces = [Ready(b, h, not rest.startswith("nobody"), rest.partition("approved: ")[2] or None) for b, h, rest in re.findall(r"^Piece: (\S+) (\S+) (.*)$", said, re.M)]
    return Landing(name, there[name], *onto.groups(), pieces, said, re.findall(r"^Test: (.*)$", said, re.M))
def carried(it, held, onto, there):
    """(branch, commit) of what a piece has in common with those that are left out, but for what is in the base and what is all its own."""
    for x in held:
        for tip in {x.head, there.get(x.branch)} - {None}:
            for m in git("merge-base", "--all", tip, it.head).splitlines():
                if m != git("rev-parse", it.head) and not yes("merge-base", "--is-ancestor", m, onto): yield x.branch, m
def shown(it): return f"approved: {it.yes}" if it.yes else "nobody sees it"
def again(it, n, without=()):
    """The command that joins the pieces of a landing once more. Where their lines were read stands there only when it is an issue."""
    where = re.search(r"^Ready: (\d+)$", it.said, re.M)
    return f"{ME} join --ready {where[1] if where else '<file>'} --again {n}{''.join(f' --without {b}' for b in without)} --push"


def join(a):
    fetch(); there = heads(); said = read_ready(a.ready); wanted = said; base, tests, issue = a.base, a.test, a.issue
    if a.again:
        old = landing(a.again, there); base = old.base; was = [it.branch for it in old.pieces]; wanted = sorted((it for it in said if it.branch in was), key=lambda it: was.index(it.branch))
        tests = [*(it for it in old.tests if it not in WHOLE), *tests]; before = re.search(r"^Issue: #(\d+)$", old.said, re.M); issue = issue or before and before[1]
        for b in was:
            if b not in {it.branch for it in said}: print(f"left out {b}: it has no READY: line any more")
    if base not in there: sys.exit(f"there is no {base}\nNEXT: name the base with --base")
    onto = there[base]; joined = []; here = lambda it: it.branch in there and it.head and yes("merge-base", "--is-ancestor", it.head, onto)
    # Who is left out does not come in with somebody who began on it, so all lines are judged before the first is joined.
    no = {it.branch: "you left it out" if it.branch in a.without else why_not(it, onto, there) for it in said if not here(it)}
    held = [it._replace(head=it.head if it.head and yes("cat-file", "-e", it.head + "^{commit}") else None) for it in said if no.get(it.branch)]
    # A lead who says yes to more than the piece names it: "approved: entry 3 with naid/another".
    has = {it.branch: [(b, m) for b, m in carried(it, held, onto, there) if b in a.without or b not in (it.yes or "").split()] for it in wanted if it.branch in no and not no[it.branch]}; fine = []
    while more := [it for it in wanted if it.branch in has and it not in fine and all(any(yes("merge-base", "--is-ancestor", m, f.head) for f in fine) for _, m in has[it.branch])]: fine += more
    for it in wanted:
        if it.branch in has and it not in fine: no[it.branch] = f"it has work of {has[it.branch][0][0]} in it, which is left out"
    try: asks.jobs("\n".join(f"Test: {it}" for it in WHOLE + tests))
    except SystemExit as why: sys.exit(f"{why}\nNEXT: mend that line and say the same again")
    preview = a.learn or max((b for b in there if re.match(r"naid/candidate-", b)), key=lambda b: int(git("log", "-1", "--format=%ct", there[b])), default=None)
    tree = Tree(preview)
    if preview in there: tree.learn(onto, there[preview])
    tree.on(onto)
    for it in wanted:
        if here(it): print(f"in the base already: {it.branch}"); continue
        why = no[it.branch]
        if why: print(f"left out {it.branch}: {why}"); continue
        it = it._replace(head=git("rev-parse", it.head)); clash, solved = tree.merge(it.head, f"Join {it.branch} at {it.head[:9]}")
        if clash: print(f"left out {it.branch}: it clashes in {', '.join(clash[:6])}. Its builder merges {base} and what goes before it"); continue
        joined.append(it); print(f"{'joins' if a.push else 'would join'} {it.branch} at {it.head[:9]}, {shown(it)}" + (f", solved as in {preview}: {', '.join(solved)}" if solved else ""))
    if not joined: print("nothing to land"); next_is("wait for a READY: line that says who sees it"); sys.exit(1)
    if not a.push: return next_is(f"{ME} {shlex.join(sys.argv[1:])} --push")
    n = 1 + max((int(m[1]) for m in (re.fullmatch(r"naid/land-(\d+)(-\d+)?", b) for b in there) if m), default=0); name = f"naid/land-{n}"
    words = [f"Land {n} on {base}: {len(joined)} {'piece' if len(joined) == 1 else 'pieces'}", "", f"Land: {name}", f"Onto: {base} {onto}", *(f"Piece: {it.branch} {it.head} {shown(it)}" for it in joined)]
    words += [f"Ready: {a.ready}"] * a.ready.isdigit() + [f"Issue: #{issue}"] * bool(issue) + [f"Test: {it}" for it in WHOLE + tests]
    git("commit", "-q", "--allow-empty", "-m", "\n".join(words), at=tree.at); tree.up((git("rev-parse", "HEAD", at=tree.at), name))
    print(f"{name} is up at {git('rev-parse', '--short=9', 'HEAD', at=tree.at)}"); next_is(f"{ME} look {n}, in some 25 minutes")


def log_of(job):
    """Empty where there is none, as of a job that never got a machine."""
    text = re.sub(r"\x1b\[[0-9;]*m", "", github(f"actions/jobs/{job['id']}/logs", ok=True)) if job else ""
    return re.sub(r"(?m)^\ufeff?\d{4}-\d\d-\d\dT\S+Z ", "", text)


State = collections.namedtuple("State", "how bad jobs more run tries")
def too_long(job):
    """Whether it met the 90 minutes of cloud.yml. GitHub calls that cancelled too, though nobody stopped it.
    One that never got a machine has no steps, and its time is that of the waiting."""
    begin, end = ((job or {}).get(it) for it in ("started_at", "completed_at")); at = lambda it: datetime.datetime.strptime(it, "%Y-%m-%dT%H:%M:%SZ")
    return bool(begin and end and job.get("steps")) and (at(end) - at(begin)).total_seconds() >= 89 * 60


def state(branch, head):
    """How the tests of a commit stand: "green" only when every job it asks for ran and was green."""
    runs = [r for r in json.loads(github(f"actions/workflows/cloud.yml/runs?head_sha={head}&per_page=20"))["workflow_runs"] if r["head_branch"] == branch and r["head_sha"] == head]
    if not runs: return State("not begun", {}, {}, "", None, 0)
    run = max(runs, key=lambda r: r["id"]); asked = [it["name"] for it in asks.jobs(git("log", "-1", "--format=%B", head))]
    jobs = {j["name"]: j for j in json.loads(github(f"actions/runs/{run['id']}/jobs?per_page=100"))["jobs"]}; jobs = {it: jobs.get(it) for it in asked}
    if run["status"] != "completed": return State("still running", {}, jobs, f"{sum(bool(j) and j['status'] == 'completed' for j in jobs.values())} of {len(asked)} jobs are done, {run['html_url']}", run["id"], 1)
    bad = {it: j for it, j in jobs.items() if not j or j["conclusion"] != "success"}
    how = "stopped" if run["conclusion"] == "cancelled" and not any(map(too_long, jobs.values())) else "red" if bad or not asked else "green" if run["conclusion"] == "success" else "green in all its tests, only its last step, the comment, failed"
    return State(how, bad, jobs, run["html_url"], run["id"], run.get("run_attempt", 1))


BUILD = "does not build"
def reds(bad, alone=False):
    """(part, test) of each red, or (part, BUILD), and the names of the jobs that broke off before they said anything of the code."""
    got = set(); broke = []
    for name, job in bad.items():
        part = ":".join(name.split()[:2]); log = log_of(job); names = tells.reds(log) if "Summary [" in log else ()
        if names: got |= {(part, it.split()[-1]) for it in names}
        elif re.search(r"^error: could not compile", log, re.M): got.add((part, BUILD))
        # A test that a piece brought is not there without it, and nextest ends red where there is none.
        elif alone and re.search(r"^error: no tests to run", log, re.M): continue
        else: broke.append(name)
    return got, broke


# What these do hangs on files of the piece: its toolchain, its lock files, its code.
OF_THE_PIECE = ("tools", "fetch", "build and test", "build both and measure their starts")
def off(name, jobs):
    """Where it broke off stands in its steps. It is the machine only where the piece cannot be at fault."""
    at = next((s["name"] for s in (jobs[name] or {}).get("steps", ()) if s["conclusion"] not in (None, "success", "skipped")), None)
    return f"{name} broke off" + (", and nobody knows where" if not at else f" in `{at}`" if at in OF_THE_PIECE else ": the machine, not the piece")


def went(jobs):
    for name, job in jobs.items():
        for it in tells.went(log_of(job)): print(f"  came and went: {name} {it}")


STOPPED = "ask who stopped it and why, then "
def look(a):
    fetch(); there = heads(); it = landing(a.n, there); name = it.name; now = state(name, it.head); print(f"{name} at {it.head[:9]} is {now.how}. {now.more}")
    if now.how == "green": went(now.jobs); return next_is(f"{ME} move {a.n} --move-the-base")
    rerun = lambda run: f"gh run rerun {run} -R {repo()} --failed"
    if now.how.startswith("green"): return next_is(rerun(now.run))
    if now.how == "stopped": return next_is(STOPPED + rerun(now.run))
    if now.how != "red": return next_is(f"{ME} look {a.n}, a little later")
    went(now.jobs); (red, broke) = reds(now.bad); parts = collections.defaultdict(list)
    for part, test in sorted(red): print(f"  {part} {test}"); parts[part] += [test] if test != BUILD else []
    for job in broke: print(f"  {off(job, now.jobs)}")
    if broke: return next_is(rerun(now.run) if now.tries < 2 else f"read the log of {broke[0]}, this was try {now.tries}: {now.more}")
    ask = [f"{part}:" + (" + ".join(f"test(={t})" for t in tests) or "none()") for part, tests in parts.items()]
    if f"{name}-0" not in there:
        if not a.push: return next_is(f"{ME} look {a.n} --push asks these of each piece alone and of the base")
        refs = []; tree = Tree()
        for k, piece in enumerate([None, *it.pieces]):
            tree.on(it.onto)
            if piece and tree.merge(piece.head, f"Join {piece.branch} at {piece.head[:9]}")[0]: continue
            one = f"{name}-{k}"; git("commit", "-q", "--allow-empty", "-m", "\n".join([f"{piece.branch if piece else it.base} alone, for the reds of {name}", "", f"Land: {one}", *(f"Test: {t}" for t in ask)]), at=tree.at)
            refs.append((git("rev-parse", "HEAD", at=tree.at), one))
        tree.up(*refs); print(f"{len(refs)} are asked"); return next_is(f"{ME} look {a.n}, in some 15 minutes")
    if set(ask) - set(re.findall(r"^Test: (.*)$", git("log", "-1", "--format=%B", there[f"{name}-0"]), re.M)): print("other tests are red now than those that were asked alone"); return next_is(again(it, a.n))
    alone = {}
    for k in range(len(it.pieces) + 1):
        one = f"{name}-{k}"
        if one not in there: continue
        then = state(one, there[one])
        if then.how == "stopped": print(f"{one} is stopped. {then.more}"); return next_is(STOPPED + rerun(then.run))
        if then.how not in ("green", "red"): print(f"{one} is {then.how}. {then.more}"); return next_is(f"{ME} look {a.n}, a little later")
        alone[k], broke = reds(then.bad, alone=True)
        if broke: print(f"{one}: {', '.join(off(job, then.jobs) for job in broke)}"); return next_is(rerun(then.run) if then.tries < 2 else f"read its log, this was try {then.tries}: {then.more}")
    old = alone[0]; guilty = [p for k, p in enumerate(it.pieces, 1) if alone.get(k, set()) - old]; unasked = [p for k, p in enumerate(it.pieces, 1) if k not in alone]
    for part, test in sorted(old): print(f"  red on the base as well: {part} {test}")
    for p in guilty: print(f"{p.branch} is red alone: {', '.join(f'{part} {test}' for part, test in sorted(alone[it.pieces.index(p) + 1] - old))}")
    for p in unasked: print(f"{p.branch} was not asked alone: it does not join the base by itself")
    if guilty: return next_is(again(it, a.n, [p.branch for p in guilty]) + ", and tell its builder")
    if red <= old: return next_is(f"mend these on a branch of its own from {it.base}, it goes first: no piece is at fault")
    if unasked: return next_is(again(it, a.n, [p.branch for p in unasked]))
    print("none is red alone: two of them do not fit together, or it came and went"); next_is(again(it, a.n, [p.branch for p in it.pieces[(len(it.pieces) + 1) // 2:]]))


def move(a):
    fetch(); there = heads(); it = landing(a.n, there); now = state(it.name, it.head); print(f"{it.name} at {it.head[:9]} is {now.how}. {now.more}")
    if now.how != "green": next_is(f"{ME} look {a.n}"); sys.exit(1)
    # The commit says itself what it asked for, so that is looked at too.
    if it.tests[:len(WHOLE)] != WHOLE or not re.search(rf"^Land: {it.name}$", it.said, re.M): print("it did not ask for all tests, so it proves too little"); next_is(again(it, a.n)); sys.exit(1)
    went(now.jobs)
    if not yes("merge-base", "--is-ancestor", there[it.base], it.head): print(f"{it.base} went on to {there[it.base][:9]} since"); next_is(again(it, a.n)); sys.exit(1)
    if not a.move_the_base: print(f"would move {it.base} from {there[it.base][:9]} to {it.head[:9]}"); return next_is(f"{ME} move {a.n} --move-the-base")
    # Without force: when somebody was quicker, GitHub says no.
    git("push", "-q", "origin", f"{it.head}:refs/heads/{it.base}"); print(f"{it.base} is {it.head[:9]} now, with {', '.join(p.branch for p in it.pieces)}"); next_is(f"{ME} join --ready <issue>")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter); s = p.add_subparsers(required=True, metavar="join | look | move")
    j = s.add_parser("join", allow_abbrev=False); j.set_defaults(do=join); j.add_argument("--ready", required=True, help="an issue, a file, or -"); j.add_argument("--again", type=int, help="only the pieces of this landing, on its base and with its tests")
    j.add_argument("--base", default="naid/light-and-fast"); j.add_argument("--without", action="append", default=[]); j.add_argument("--push", action="store_true"); j.add_argument("--learn", help="the branch whose solved clashes are used, else the newest naid/candidate-")
    j.add_argument("--test", action="append", default=[], help="one more Test: line, as mac:window:test(name)"); j.add_argument("--issue", type=int, help="where the result is written as a comment")
    l = s.add_parser("look", allow_abbrev=False); l.set_defaults(do=look); l.add_argument("n", type=int); l.add_argument("--push", action="store_true")
    m = s.add_parser("move", allow_abbrev=False); m.set_defaults(do=move); m.add_argument("n", type=int); m.add_argument("--move-the-base", action="store_true")
    a = p.parse_args(); a.do(a)
