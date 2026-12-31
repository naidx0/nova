#!/usr/bin/env python3
"""Lands what is ready: joins all of it on the base, has that tree tested once, and moves the base to exactly that commit.

   land.py join --ready 668            what it would join. Reads the newest READY: line of each branch from that issue, or from a file, or `-`
   land.py join --ready 668 --push     does it: a new branch naid/land-<n>, which asks for all tests
   land.py look <n>                    how it stands. With --push it asks the red tests of each piece alone, and of the base
   land.py join --again <n> --without <branch> --push      the same pieces once more, without one of them
   land.py move <n> --move-the-base    the base goes forward to the commit that was green. Without the word it only says so

   READY: naid/a-branch 1234567 nobody sees it
   READY: naid/a-branch 1234567 seen, approved: entry 13

A piece of which its line does not say whether a person sees something new is left out, and so is one that is seen without a yes. In an
issue only what the owner of the repository wrote counts, and a yes only where the comment begins with LEAD:.
Clashes that the preview branch solved are solved the same way, and it says which. Its last line is always what to do next."""
import argparse, collections, json, os, pathlib, re, shutil, subprocess, sys, tempfile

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
def github(path, *more): return out("gh", "api", f"repos/{repo()}/{path}", *more).stdout
def next_is(what): print(f"NEXT: {what}")
ME = "python3 tools/cloud/land.py"


def said_ready(comments, owner="naidx0"):
    """The newest READY: line of each branch. Comments: who wrote it, and what."""
    got = {}
    for who, body in comments:
        if who != owner: continue
        for line in re.findall(r"^\W*READY(?: again)?:.*$", body, re.M):
            branch = re.search(r"\b(?:naid|claude|work)/[\w./-]*\w", line); head = branch and re.search(r"\b[0-9a-f]{7,40}\b", line[branch.end():])
            if not head: continue
            word = re.search(r"\bapproved:\s*(.*\w)", line); rest = line[branch.end():]
            seen = False if "nobody sees it" in rest else True if word or re.search(r"\bseen\b", rest) else None
            got[branch[0]] = Ready(branch[0], head[0], seen, word[1] if word and body.lstrip("*_ \n").startswith("LEAD:") else None)
    return list(got.values())


def read_ready(where):
    if where.isdigit():
        said = [json.loads(l) for l in github(f"issues/{where}/comments?per_page=100", "--paginate", "--jq", ".[] | [.user.login, .body] | @json").splitlines()]
        return said_ready(said, repo().split("/")[0])
    # Who gives a file by hand is the lead.
    return said_ready([("", "LEAD:\n" + (sys.stdin.read() if where == "-" else pathlib.Path(where).read_text()))], "")


def why_not(it, base, there):
    """Why a piece is not joined, or None."""
    if it.branch not in there: return "there is no such branch"
    if not yes("merge-base", "--is-ancestor", it.head, there[it.branch]): return f"{it.head[:9]} is not on that branch"
    shows = [f for f in git("diff", "--name-only", f"{base}...{it.head}").splitlines() if f.endswith(SHOWS)]
    if it.seen is None: return 'its line does not say whether a person sees something new: "nobody sees it", or "seen, approved: ..."'
    if it.seen and not it.yes: return "a person sees something new, and no yes is named by a lead"
    if shows and not it.yes: return f"it says that nobody sees it, and changes {', '.join(shows[:3])}: look, and name the yes"


class Tree:
    """A checkout of its own for joining, so that the one of who runs this stays as it is."""
    def __enter__(self):
        self.folder = tempfile.mkdtemp(prefix="land-"); self.at = os.path.join(self.folder, "t")
        return self
    def __exit__(self, *_):
        out("git", "worktree", "remove", "--force", self.at, ok=True); shutil.rmtree(self.folder, ignore_errors=True); out("git", "worktree", "prune", ok=True)
    def on(self, commit):
        if os.path.exists(self.at): git("checkout", "-qf", "--detach", commit, at=self.at)
        else: git("worktree", "add", "-q", "--detach", self.at, commit)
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
        known = pathlib.Path(git("rev-parse", "--path-format=absolute", "--git-common-dir"), "land-learnt"); have = set(known.read_text().split()) if known.exists() else set()
        for line in git("log", "--merges", "--reverse", "--format=%H %P", f"{base}..{preview}").splitlines():
            it, *parents = line.split()
            if it in have or len(parents) != 2: continue
            if out("git", "merge-tree", "--write-tree", *parents, ok=True).returncode == 1:
                same = ("-c", "rerere.enabled=true")
                self.on(parents[0]); out("git", *same, "merge", "-q", "--no-commit", parents[1], ok=True, at=self.at)
                for name in git("diff", "--name-only", "--diff-filter=U", at=self.at).splitlines(): out("git", "checkout", "-q", it, "--", name, ok=True, at=self.at)
                out("git", *same, "rerere", ok=True, at=self.at); git("reset", "-q", "--hard", at=self.at)
            with open(known, "a") as f: f.write(it + "\n")


def lines(commit):
    """What a landing says of itself: base, the commit it stands on, pieces."""
    said = git("log", "-1", "--format=%B", commit); onto = re.search(r"^Onto: (\S+) (\S+)$", said, re.M)
    pieces = [Ready(b, h, not rest.startswith("nobody"), rest.partition("approved: ")[2] or None) for b, h, rest in re.findall(r"^Piece: (\S+) (\S+) (.*)$", said, re.M)]
    return (*onto.groups(), pieces, said) if onto else sys.exit(f"{commit[:9]} is no landing\nNEXT: {ME} join --ready <issue>")
def shown(it): return f"approved: {it.yes}" if it.yes else "nobody sees it"


def join(a):
    fetch(); there = heads()
    if a.again:
        name = f"naid/land-{a.again}"
        if name not in there: sys.exit(f"there is no {name}\nNEXT: {ME} join --ready <issue>")
        base, _, pieces, _ = lines(there[name]); again = f"--again {a.again}"
    else: base, pieces, again = a.base, read_ready(a.ready), f"--ready {a.ready}"
    if base not in there: sys.exit(f"there is no {base}\nNEXT: name the base with --base")
    pieces = [it for it in pieces if it.branch not in a.without]; onto = there[base]; joined = []
    preview = a.learn or max((b for b in there if re.match(r"naid/candidate-", b)), key=lambda b: int(git("log", "-1", "--format=%ct", there[b])), default=None)
    with Tree() as tree:
        if preview in there: tree.learn(onto, there[preview])
        tree.on(onto)
        for it in pieces:
            if it.branch in there and yes("merge-base", "--is-ancestor", it.head, onto): print(f"in the base already: {it.branch}"); continue
            why = why_not(it, onto, there)
            if why: print(f"left out {it.branch}: {why}"); continue
            it = it._replace(head=git("rev-parse", it.head)); clash, solved = tree.merge(it.head, f"Join {it.branch} at {it.head[:9]}")
            if clash: print(f"left out {it.branch}: it clashes in {', '.join(clash[:6])}. Its builder merges {base} and what goes before it"); continue
            joined.append(it); print(f"{'joins' if a.push else 'would join'} {it.branch} at {it.head[:9]}, {shown(it)}" + (f", solved as in {preview}: {', '.join(solved)}" if solved else ""))
        if not joined: print("nothing to land"); next_is("wait for a READY: line that says who sees it"); sys.exit(1)
        without = "".join(f" --without {it}" for it in a.without)
        if not a.push: return next_is(f"{ME} join {again}{without}{'' if a.again else f' --base {base}'} --push")
        n = 1 + max((int(m[1]) for m in (re.fullmatch(r"naid/land-(\d+)(-\d+)?", b) for b in there) if m), default=0); name = f"naid/land-{n}"
        words = [f"Land {n} on {base}: {len(joined)} {'piece' if len(joined) == 1 else 'pieces'}", "", f"Land: {name}", f"Onto: {base} {onto}", *(f"Piece: {it.branch} {it.head} {shown(it)}" for it in joined)]
        words += [f"Issue: #{a.issue}"] * bool(a.issue) + [f"Test: {it}" for it in WHOLE + a.test]
        git("commit", "-q", "--allow-empty", "-m", "\n".join(words), at=tree.at); git("push", "-q", "origin", f"HEAD:refs/heads/{name}", at=tree.at)
        print(f"{name} is up at {git('rev-parse', '--short=9', 'HEAD', at=tree.at)}"); next_is(f"{ME} look {n}, in some 25 minutes")


def state(branch, head):
    """How the tests of a commit stand: "green" only when every job it asks for ran and was green. With the red jobs and their logs."""
    runs = [r for r in json.loads(github(f"actions/workflows/cloud.yml/runs?head_sha={head}&per_page=20"))["workflow_runs"] if r["head_branch"] == branch and r["head_sha"] == head]
    if not runs: return "not begun", {}, ""
    run = max(runs, key=lambda r: r["id"]); asked = {it["name"] for it in asks.jobs(git("log", "-1", "--format=%B", head))}
    jobs = {j["name"]: j for j in json.loads(github(f"actions/runs/{run['id']}/jobs?per_page=100"))["jobs"]}
    if run["status"] != "completed": return "still running", {}, f"{sum(jobs.get(it, {}).get('status') == 'completed' for it in asked)} of {len(asked)} jobs are done, {run['html_url']}"
    bad = {it: jobs.get(it) for it in asked if jobs.get(it, {}).get("conclusion") != "success"}
    if asked and not bad and run["conclusion"] == "success": return "green", {}, run["html_url"]
    return "red", bad, run["html_url"]


def reds(bad):
    """(part, test) of each red. A job that ended before its tests is (part, None)."""
    got = set()
    for name, job in bad.items():
        part = ":".join(name.split()[:2]); log = re.sub(r"\x1b\[[0-9;]*m", "", github(f"actions/jobs/{job['id']}/logs")) if job else ""
        log = re.sub(r"(?m)^\ufeff?\d{4}-\d\d-\d\dT\S+Z ", "", log); names = tells.reds(log) if "Summary [" in log else ()
        got |= {(part, it.split()[-1]) for it in names} or {(part, None)}
    return got


def look(a):
    fetch(); there = heads(); name = f"naid/land-{a.n}"
    if name not in there: sys.exit(f"there is no {name}\nNEXT: {ME} join --ready <issue>")
    head = there[name]; base, onto, pieces, _ = lines(head); how, bad, more = state(name, head); print(f"{name} at {head[:9]} is {how}. {more}")
    if how == "green": return next_is(f"{ME} move {a.n} --move-the-base")
    if how != "red": return next_is(f"{ME} look {a.n}, a little later")
    red = reds(bad); parts = collections.defaultdict(list)
    for part, test in sorted(red, key=str): print(f"  {part} {test or 'ended before its tests: read its log'}"); parts[part].append(test)
    if f"{name}-0" not in there:
        if not a.push: return next_is(f"{ME} look {a.n} --push asks these of each piece alone and of the base")
        lines_ = [f"Test: {part}:" + ("none()" if None in tests else " + ".join(f"test(={it})" for it in tests)) for part, tests in parts.items()]; refs = []
        with Tree() as tree:
            for k, it in enumerate([None, *pieces]):
                tree.on(onto)
                if it and tree.merge(it.head, f"Join {it.branch} at {it.head[:9]}")[0]: print(f"{it.branch} does not join the base alone, so it is not asked"); continue
                one = f"{name}-{k}"; git("commit", "-q", "--allow-empty", "-m", "\n".join([f"{it.branch if it else base} alone, for the reds of {name}", "", f"Land: {one}", *lines_]), at=tree.at)
                refs.append(f"{git('rev-parse', 'HEAD', at=tree.at)}:refs/heads/{one}")
            git("push", "-q", "origin", *refs, at=tree.at)
        print(f"{len(refs)} are asked"); return next_is(f"{ME} look {a.n}, in some 15 minutes")
    alone = {}
    for k in range(len(pieces) + 1):
        one = f"{name}-{k}"
        if one not in there: continue
        how, bad, more = state(one, there[one])
        if how not in ("green", "red"): print(f"{one} is {how}. {more}"); return next_is(f"{ME} look {a.n}, a little later")
        alone[k] = reds(bad)
    old = alone.get(0, set()); guilty = [it for k, it in enumerate(pieces, 1) if alone.get(k, set()) - old]
    for part, test in sorted(old, key=str): print(f"  red on the base as well: {part} {test or 'ended before its tests'}")
    for it in guilty: print(f"{it.branch} is red alone: {', '.join(sorted(t or p + ' does not build' for p, t in alone[pieces.index(it) + 1] - old))}")
    if guilty: leave = guilty
    elif red <= old: return next_is(f"mend these on a branch of its own from {base}, it goes first: no piece is at fault")
    else: print("none is red alone: two of them do not fit together, or it came and went"); leave = pieces[(len(pieces) + 1) // 2:]
    next_is(f"{ME} join --again {a.n}{''.join(f' --without {it.branch}' for it in leave)} --push" + (", and tell its builder" if guilty else ""))


def move(a):
    fetch(); there = heads(); name = f"naid/land-{a.n}"
    if name not in there: sys.exit(f"there is no {name}\nNEXT: {ME} join --ready <issue>")
    head = there[name]; base, _, pieces, _ = lines(head); how, _, more = state(name, head); print(f"{name} at {head[:9]} is {how}. {more}")
    if how != "green": next_is(f"{ME} look {a.n}"); sys.exit(1)
    if not yes("merge-base", "--is-ancestor", there[base], head): print(f"{base} went on to {there[base][:9]} since"); next_is(f"{ME} join --again {a.n} --push"); sys.exit(1)
    if not a.move_the_base: print(f"would move {base} from {there[base][:9]} to {head[:9]}"); return next_is(f"{ME} move {a.n} --move-the-base")
    # Without force: when somebody was quicker, GitHub says no.
    git("push", "-q", "origin", f"{head}:refs/heads/{base}"); print(f"{base} is {head[:9]} now, with {', '.join(it.branch for it in pieces)}"); next_is(f"{ME} join --ready <issue>")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter); s = p.add_subparsers(required=True, metavar="join | look | move")
    j = s.add_parser("join"); j.set_defaults(do=join); g = j.add_mutually_exclusive_group(required=True); g.add_argument("--ready"); g.add_argument("--again", type=int)
    j.add_argument("--base", default="naid/light-and-fast"); j.add_argument("--without", action="append", default=[]); j.add_argument("--push", action="store_true"); j.add_argument("--learn", help="the branch whose solved clashes are used, else the newest naid/candidate-")
    j.add_argument("--test", action="append", default=[], help="one more Test: line, as mac:window:test(name)"); j.add_argument("--issue", type=int, help="where the result is written as a comment")
    l = s.add_parser("look"); l.set_defaults(do=look); l.add_argument("n", type=int); l.add_argument("--push", action="store_true")
    m = s.add_parser("move"); m.set_defaults(do=move); m.add_argument("n", type=int); m.add_argument("--move-the-base", action="store_true")
    a = p.parse_args(); a.do(a)
