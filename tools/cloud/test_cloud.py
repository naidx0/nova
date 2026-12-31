"""Tests of the tools in this folder, without a network: `python3 tools/cloud/test_cloud.py`. git is real, in a folder of its own, and GitHub is a pretended `gh`."""
import concurrent.futures, json, os, pathlib, re, shutil, stat, subprocess, sys, tempfile, unittest

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import asks, tells

WHOLE = ["linux:engine", "linux:window", "windows:engine", "windows:window"]
CLOUD = (HERE.parents[1] / ".github/workflows/cloud.yml").read_text()
# A Mac has no `timeout`: this does as `timeout -s KILL <seconds>` does, to the whole group.
TIMEOUT = f"""#!{sys.executable}
import os, signal, subprocess, sys
it = subprocess.Popen(sys.argv[4:], start_new_session=True)
try: sys.exit(it.wait(int(sys.argv[3])))
except subprocess.TimeoutExpired: os.killpg(it.pid, signal.SIGKILL); it.wait(); sys.exit(137)
"""


class Asks(unittest.TestCase):
    def test_a_whole_part_is_cut_and_every_piece_is_asked_for_once(self):
        jobs = asks.jobs("x\n\n" + "\n".join(f"Test: {it}" for it in WHOLE))
        self.assertEqual([it["name"] for it in jobs][:3], ["linux engine 1", "linux engine 2", "linux window 3"])
        cuts = {}
        for it in jobs: cuts.setdefault(it["name"].rsplit(" ", 1)[0], []).append(it["cut"].split()[1])
        self.assertEqual(cuts, {"linux engine": ["slice:1/2", "slice:2/2"], "linux window": ["slice:1/2", "slice:2/2"],
                                "windows engine": [f"slice:{n}/4" for n in range(1, 5)], "windows window": [f"slice:{n}/4" for n in range(1, 5)]})
        self.assertTrue(all("--retries 1" in it["cut"] for it in jobs))

    def test_what_is_named_repeated_or_looked_at_stays_whole_and_is_asked_once(self):
        for said in ("Test: windows:engine:all()", "Test: linux:window:test(a)", "Times: 20\nTest: windows:window", "Look: linux:window:test(a)", "Test: mac:engine"):
            jobs = asks.jobs(said)
            self.assertEqual((len(jobs), jobs[0]["cut"]), (1, ""), said)

    def test_to_build_and_run_nothing_is_no_red(self):
        self.assertEqual(asks.jobs("Test: linux:engine:none()")[0]["cut"], "--no-tests pass")

    def test_a_landing_is_tested_on_its_own_branch_and_not_again_where_it_goes(self):
        said = "Land 3\n\nLand: naid/land-3\nTest: linux:engine"
        for branch, some in (("naid/land-3", True), ("naid/light-and-fast", False), ("naid/a-new-piece", False)):
            out = subprocess.run([sys.executable, HERE / "asks.py"], input=said, capture_output=True, text=True, env={**os.environ, "GITHUB_REF_NAME": branch}).stdout
            self.assertEqual(json.loads(out.split("jobs=")[1].split("\n")[0]) != [], some, branch)


LOG = """   TRY 1 FAIL [   0.010s] (1/3) nova-a::all real_red
   TRY 2 FAIL [   0.010s] (1/3) nova-a::all real_red
thread 'real_red' panicked at src/a.rs:1:1:
    no
     Summary [   1.0s] 3 tests run: 2 passed (1 flaky), 1 failed
   FLAKY 2/2 [   0.010s] (2/3) nova-a::all unsteady
   TRY 2 FAIL [   0.010s] (1/3) nova-a::all real_red
"""


class Tells(unittest.TestCase):
    def says(self, log, result="failure", what=""):
        with tempfile.TemporaryDirectory() as at:
            folder = pathlib.Path(at, "logs/log-0"); folder.mkdir(parents=True); (folder / "log.txt").write_text(log)
            env = {**os.environ, "GITHUB_REPOSITORY": "a/b", "GITHUB_RUN_ID": "1", "GITHUB_SHA": "0123456789", "GITHUB_REF_NAME": "x", "RESULT": result,
                   "JOBS": json.dumps([{"name": "linux engine 1", "what": what, "only": "all()"}])}
            return subprocess.run([sys.executable, HERE / "tells.py"], cwd=at, env=env, capture_output=True, text=True, check=True).stdout

    def test_a_red_after_two_tries_is_named_once_and_what_came_and_went_is_named_too(self):
        said = self.says(LOG)
        self.assertEqual(said.count("`nova-a::all real_red`"), 1)
        self.assertNotIn("times", said)
        self.assertIn("came and went: `nova-a::all unsteady`", said)

    def test_a_red_without_a_second_try_is_named_and_counted_as_before(self):
        one = "        FAIL [   0.010s] (1/3) nova-a::all real_red\n"
        self.assertIn("`nova-a::all real_red`: 2 times", self.says(one * 2 + "     Summary [   1.0s] 3 tests run: 1 failed\n" + one))


    def test_what_was_green_at_its_second_try_is_no_red(self):
        said = self.says("   TRY 1 FAIL [   0.010s] (2/3) nova-a::all unsteady\n" + LOG); self.assertEqual(said.count("nova-a::all unsteady`"), 1); self.assertIn("came and went: `nova-a::all unsteady`", said)

    def test_what_the_runner_is_told_never_stands_in_a_result(self):
        """`::add-mask::` hides a password in the log of GitHub, and the file of the log has it in clear."""
        told = "::add-mask::made-up-1\n  ::set-output name=x::made-up-2\n::group::made-up-3\n"
        panic = "thread 'x' panicked at src/a.rs:1:1:\n" + told + "    nova::talk::the reason stays\nerror: ::add-mask::made-up-4\nerror: ::set-output name=x::made-up-5\n"
        self.assertIn("nova::talk::the reason stays", self.says(panic)); self.assertNotIn("made-up", self.says(panic)); self.assertNotIn("::add-mask", self.says(panic))
        start = "middle, ms from the start\n" + told + "first picture 300\n"
        said = self.says(start, what="start"); self.assertIn("first picture 300", said); self.assertNotIn("made-up", said)


    def test_a_job_that_never_came_to_its_tests_says_the_machine_and_not_the_piece(self):
        """cloud.yml writes this line first, and what is built and tested writes over it."""
        first = re.search(r'echo "(.*?)" > "\$RUNNER_TEMP/log.txt"', CLOUD)[1]
        for what in ("", "start"): said = self.says(first + "\n", what=what); self.assertRegex(said, r"linux engine 1 `all\(\)`: \*\*the machine\*\*, not the piece.*gh run rerun 1 -R a/b --failed"); self.assertNotIn("no test ran", said)
        self.assertNotIn("the machine", self.says(LOG)); self.assertNotIn("the machine", self.says("error: could not compile `nova-a`\n")); self.assertIn("no test ran", self.says("error: could not compile `nova-a`\n"))

    def test_the_log_of_one_job_is_not_told_as_that_of_another(self):
        with tempfile.TemporaryDirectory() as at:
            folder = pathlib.Path(at, "logs"); folder.mkdir(); (folder / "log.txt").write_text(LOG)
            env = {**os.environ, "GITHUB_REPOSITORY": "a/b", "GITHUB_RUN_ID": "1", "GITHUB_SHA": "0123456789", "GITHUB_REF_NAME": "x", "RESULT": "failure"}; one = {"name": "linux engine 1", "what": "", "only": "all()"}
            says = lambda *jobs: subprocess.run([sys.executable, HERE / "tells.py"], cwd=at, env={**env, "JOBS": json.dumps(jobs)}, capture_output=True, text=True, check=True).stdout
            self.assertIn("real_red", says(one)); two = says(one, {**one, "name": "linux window 2"}); self.assertNotIn("real_red", two); self.assertEqual(two.count("its log did not come"), 2)


class Packages(unittest.TestCase):
    """The step of cloud.yml that installs, as it stands there, with a pretended apt-get and seconds for minutes."""
    def installs(self, *tries):
        """How it ends when apt-get does this at its first, second and third try, and how often it was asked."""
        step = re.search(r"- name: packages\n.*?run: \|\n(.*?)\n      - ", CLOUD, re.S)[1]
        self.assertRegex(step, r"timeout -s KILL 300 "); step = step.replace("KILL 300", "KILL 3").replace("sleep $((n * 10))", "sleep 0")
        with tempfile.TemporaryDirectory() as at:
            at = pathlib.Path(at); count = at / "count"; count.write_text("")
            does = "\n".join(f"  {n}) {it} ;;" for n, it in enumerate(tries, 1))
            for name, words in {"sudo": 'exec "$@"', "dpkg": "exit 0", "apt-get": f'[ "$1" = update ] || exit 0\necho >> "{count}"\ncase $(($(wc -l < "{count}"))) in\n{does}\nesac', **({} if shutil.which("timeout") else {"timeout": TIMEOUT})}.items():
                (at / name).write_text(f"#!/bin/bash\n{words}\n" if not words.startswith("#!") else words); (at / name).chmod(0o755)
            done = subprocess.run(["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", step], env={**os.environ, "PATH": f"{at}{os.pathsep}{os.environ['PATH']}"}, capture_output=True, text=True, timeout=30)
            return done.returncode, len(count.read_text())

    def step(self, name, lock=True, **programs):
        """What the log says after this step, with these programs pretended."""
        words = re.search(rf"- name: {name}\n.*?run: \|\n(.*?)\n      - ", CLOUD, re.S)[1].replace("${{ matrix.at }}", ".").replace("sleep $((n * 10))", "sleep 0")
        with tempfile.TemporaryDirectory() as at:
            at = pathlib.Path(at); (at / "bin").mkdir(); (at / "log.txt").write_text(tells.MACHINE + "\n"); lock and (at / "Cargo.lock").write_text("")
            for it, does in {"curl": "exit 0", "tar": "exit 0", "rustc": "exit 0", "cargo": "exit 0", **programs}.items(): (at / "bin" / it).write_text(f"#!/bin/bash\n{does}\n"); (at / "bin" / it).chmod(0o755)
            done = subprocess.run(["bash", "--noprofile", "--norc", "-eo", "pipefail", "-c", words], cwd=at, env={**os.environ, "HOME": str(at), "RUNNER_TEMP": str(at), "RUNNER_OS": "Linux", "PATH": f"{at}/bin{os.pathsep}{os.environ['PATH']}"}, capture_output=True, text=True, timeout=30)
            return done.returncode, (at / "log.txt").read_text()

    def test_a_lock_file_or_a_toolchain_that_does_not_fit_is_not_laid_on_the_machine(self):
        for name, programs in (("fetch", {"cargo": "echo 'error: the lock file needs to be updated' >&2; exit 101"}), ("tools", {"rustc": "echo 'error: the lock file needs to be updated' >&2; exit 1"})):
            code, log = self.step(name, **programs); self.assertNotEqual(code, 0); self.assertIn("error: the lock file needs to be updated", log); self.assertNotIn(tells.MACHINE, log)
            said = Tells().says(log); self.assertIn("error: the lock file needs to be updated", said); self.assertNotIn("the machine", said)
        code, log = self.step("fetch", lock=False); self.assertNotEqual(code, 0); self.assertIn("Cargo.lock", log); self.assertNotIn(tells.MACHINE, log)
        said = Tells().says("error: failed to parse manifest at `x`\n\nCaused by:\n  the reason itself\n"); self.assertIn("the reason itself", said); self.assertNotIn("the reason itself", Tells().says("the reason itself\nerror: could not compile `a`\n"))
        self.assertEqual(self.step("tools", curl="exit 6"), (6, tells.MACHINE + "\n"))
        for name in ("fetch", "tools"): self.assertEqual(self.step(name), (0, tells.MACHINE + "\n"))

    def test_a_mirror_that_stands_still_is_given_up_and_asked_again(self): self.assertEqual(self.installs("sleep 60", "exit 0"), (0, 2))
    def test_one_that_goes_well_is_asked_once(self): self.assertEqual(self.installs("exit 0"), (0, 1))
    def test_after_three_it_is_red(self): self.assertEqual(self.installs("sleep 60", "exit 100", "trap '' TERM; sleep 60"), (1, 3))


def git(at, *a, ok=True):
    done = subprocess.run(["git", "-C", str(at), *a], capture_output=True, text=True)
    if ok and done.returncode: raise AssertionError(f"git {a}: {done.stderr}")
    return done.stdout.strip()


GH = """#!%s
import json, os, sys
at = json.load(open(os.environ["PRETENDED"])); path = sys.argv[2]
for part, said in at.items():
    if part in path: print(said if isinstance(said, str) else json.dumps(said)); sys.exit()
sys.exit("nothing pretended for " + path)
"""


class Land(unittest.TestCase):
    BASE = "naid/base"

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(); at = pathlib.Path(self.tmp.name).resolve()
        self.far, self.at, self.said = at / "far.git", at / "here", at / "said.json"
        subprocess.run(["git", "init", "-q", "--bare", self.far], check=True); subprocess.run(["git", "init", "-q", "-b", "naid/base", self.at], check=True)
        for k, v in (("user.name", "t"), ("user.email", "t@example.invalid"), ("core.hooksPath", "/dev/null")): git(self.at, "config", k, v)
        git(self.at, "remote", "add", "origin", str(self.far))
        self.write({"a.txt": "1\n2\n3\n", "b.txt": "b\n", "window/look.css": "a{}\n"}); self.commit("begin"); git(self.at, "push", "-q", "origin", "naid/base")
        gh = at / "bin/gh"; gh.parent.mkdir(); gh.write_text(GH % sys.executable); gh.chmod(gh.stat().st_mode | stat.S_IEXEC)
        self.env = {**os.environ, "PATH": f"{gh.parent}{os.pathsep}{os.environ['PATH']}", "PRETENDED": str(self.said)}; self.pretend({})

    def tearDown(self): self.tmp.cleanup()
    def write(self, files):
        for name, words in files.items(): p = self.at / name; p.parent.mkdir(exist_ok=True); p.write_text(words)
    def commit(self, words): git(self.at, "add", "-A"); git(self.at, "commit", "-qm", words); return git(self.at, "rev-parse", "HEAD")
    def pretend(self, it): self.said.write_text(json.dumps(it))
    def piece(self, name, files, begin="origin/naid/base"):
        git(self.at, "checkout", "-q", "-B", name, begin); self.write(files); head = self.commit(name); git(self.at, "push", "-q", "origin", name); git(self.at, "checkout", "-q", "naid/base"); return head
    def far_head(self, name): return git(self.far, "rev-parse", "--verify", "-q", f"refs/heads/{name}", ok=False)
    def land(self, *a, ready=None):
        if ready is not None: (self.at.parent / "ready.txt").write_text(ready); a = (*a, "--ready", str(self.at.parent / "ready.txt"))
        done = subprocess.run([sys.executable, HERE / "land.py", a[0], *(["--base", self.BASE] if a[0] == "join" else []), *a[1:]], cwd=self.at, env=self.env, capture_output=True, text=True)
        return done.returncode, done.stdout + done.stderr
    def ran(self, branch, end="success", jobs=None, logs=None):
        """What GitHub would say of the newest run of a branch."""
        head = self.far_head(branch); asked = asks.jobs(git(self.far, "log", "-1", "--format=%B", head))
        names = {it["name"]: "success" if jobs else end for it in asked} | (jobs or {}); n = 1000 + sum(map(ord, branch))
        return {f"head_sha={head}": {"workflow_runs": [{"id": n, "head_sha": head, "head_branch": branch, "status": "completed", "conclusion": end, "html_url": f"run/{n}"}]},
                f"runs/{n}/jobs": {"jobs": [{"id": n * 100 + k, "name": name, "status": "completed", "conclusion": c} for k, (name, c) in enumerate([("asks", "success"), *names.items()])]},
                **{f"jobs/{n * 100 + k}/logs": (logs or {}).get(name, "") for k, name in enumerate(["asks", *names])}}

    def test_without_the_word_nothing_goes_up(self):
        a = self.piece("naid/a", {"a.txt": "1\n2\n4\n"})
        code, said = self.land("join", ready=f"READY: `naid/a` {a[:9]} nobody sees it")
        self.assertEqual(code, 0, said); self.assertIn("would join naid/a", said); self.assertRegex(said.splitlines()[-1], "^NEXT: .*--push")
        self.assertEqual(git(self.far, "for-each-ref", "--format=%(refname:short)").split(), ["naid/a", "naid/base"])

    def test_what_shows_something_new_needs_the_yes(self):
        a, b, c, d = (self.piece(f"naid/{k}", {f"{k}.txt": "x\n"}) for k in "wxyz"); css = self.piece("naid/css", {"window/look.css": "a{color:red}\n"})
        ready = "\n".join([f"READY: naid/w {a}", f"READY: naid/x {b} seen", f"READY: naid/y {c} seen, approved: entry 13", f"READY: naid/z {d} nobody sees it", f"READY: naid/css {css} nobody sees it"])
        code, said = self.land("join", "--push", ready=ready); self.assertEqual(code, 0, said)
        for name, why in (("naid/w", "does not say"), ("naid/x", "no yes"), ("naid/css", "window/look.css")): self.assertRegex(said, f"left out {name}: .*{why}")
        files = git(self.far, "ls-tree", "--name-only", "naid/land-1").split(); self.assertIn("y.txt", files); self.assertIn("z.txt", files); self.assertNotIn("w.txt", files); self.assertNotIn("x.txt", files)
        self.assertIn("approved: entry 13", git(self.far, "log", "-1", "--format=%B", "naid/land-1"))

    def test_only_a_commit_that_is_on_its_branch_is_joined(self):
        self.piece("naid/a", {"a.txt": "x\n"}); other = self.piece("naid/b", {"b.txt": "x\n"})
        code, said = self.land("join", ready=f"READY: naid/a {other} nobody sees it\nREADY: naid/none {other} nobody sees it")
        self.assertRegex(said, "left out naid/a: .*not on"); self.assertRegex(said, "left out naid/none: "); self.assertEqual(code, 1)

    def test_a_clash_is_left_out_and_the_rest_goes(self):
        a = self.piece("naid/a", {"a.txt": "1\nA\n3\n"}); b = self.piece("naid/b", {"a.txt": "1\nB\n3\n"}); c = self.piece("naid/c", {"b.txt": "c\n"})
        code, said = self.land("join", "--push", ready="\n".join(f"READY: naid/{k} {h} nobody sees it" for k, h in (("a", a), ("b", b), ("c", c))))
        self.assertEqual(code, 0, said); self.assertRegex(said, "left out naid/b: .*a.txt")
        self.assertEqual(git(self.far, "show", "naid/land-1:a.txt"), "1\nA\n3"); self.assertEqual(git(self.far, "show", "naid/land-1:b.txt"), "c")

    def test_a_clash_that_the_preview_solved_is_solved_the_same_way_and_said(self):
        a = self.piece("naid/a", {"a.txt": "1\nA\n3\n"}); b = self.piece("naid/b", {"a.txt": "1\nB\n3\n"})
        git(self.at, "checkout", "-q", "-B", "naid/preview", a); git(self.at, "merge", "-q", b, ok=False); self.write({"a.txt": "1\nA and B\n3\n"}); self.commit("Merge"); git(self.at, "push", "-q", "origin", "naid/preview"); git(self.at, "checkout", "-q", "naid/base")
        code, said = self.land("join", "--push", "--learn", "naid/preview", ready=f"READY: naid/a {a} nobody sees it\nREADY: naid/b {b} nobody sees it")
        self.assertEqual(code, 0, said); self.assertRegex(said, "naid/b.*solved as in naid/preview: a.txt"); self.assertEqual(git(self.far, "show", "naid/land-1:a.txt"), "1\nA and B\n3")

    def test_the_checkout_of_who_runs_it_stays_as_it_is(self):
        a = self.piece("naid/a", {"a.txt": "x\n"}); self.write({"b.txt": "mine\n"}); self.land("join", "--push", ready=f"READY: naid/a {a} nobody sees it")
        self.assertEqual(git(self.at, "status", "--porcelain"), "M b.txt"); self.assertEqual(git(self.at, "branch", "--show-current"), "naid/base"); self.assertEqual(len(git(self.at, "worktree", "list").splitlines()), 1)

    def up(self, *pieces):
        self.ready = "\n".join(f"READY: naid/{k} {self.piece(f'naid/{k}', files)} nobody sees it" for k, files in pieces); code, said = self.land("join", "--push", ready=self.ready); self.assertEqual(code, 0, said); return self.far_head("naid/land-1")

    def test_the_base_moves_only_with_the_word_and_to_the_commit_that_was_green(self):
        head = self.up(("a", {"a.txt": "x\n"})); before = self.far_head(self.BASE); self.pretend(self.ran("naid/land-1"))
        code, said = self.land("move", "1"); self.assertEqual((code, self.far_head(self.BASE)), (0, before), said); self.assertRegex(said.splitlines()[-1], "^NEXT: .*move 1 --move-the-base")
        code, said = self.land("move", "1", "--move-the-base"); self.assertEqual((code, self.far_head(self.BASE)), (0, head), said)

    def test_the_base_does_not_move_on_a_red_an_unfinished_or_an_empty_run(self):
        self.up(("a", {"a.txt": "x\n"})); before = self.far_head(self.BASE); good = self.ran("naid/land-1")
        run = next(k for k in good if k.startswith("head_sha")); jobs = next(k for k in good if k.endswith("/jobs"))
        cases = {"red": self.ran("naid/land-1", "failure"), "no run": {run: {"workflow_runs": []}},
                 "still goes": {**good, run: {"workflow_runs": [{**good[run]["workflow_runs"][0], "status": "in_progress", "conclusion": None}]}},
                 "green without its tests": {**good, jobs: {"jobs": good[jobs]["jobs"][:1]}},
                 "one job skipped": self.ran("naid/land-1", jobs={"linux engine 1": "skipped"})}
        for what, it in cases.items():
            self.pretend(it); code, said = self.land("move", "1", "--move-the-base"); self.assertEqual((code != 0, self.far_head(self.BASE)), (True, before), f"{what}: {said}"); self.assertIn("NEXT: ", said.splitlines()[-1])

    def test_the_base_does_not_move_when_it_went_on(self):
        self.up(("a", {"a.txt": "x\n"})); self.pretend(self.ran("naid/land-1")); self.write({"b.txt": "on\n"}); on = self.commit("on"); git(self.at, "push", "-q", "origin", self.BASE)
        code, said = self.land("move", "1", "--move-the-base"); self.assertNotEqual(code, 0); self.assertEqual(self.far_head(self.BASE), on); self.assertIn("went on", said); self.assertIn("join --ready <file> --again 1", said.splitlines()[-1])

    RED = "        TRY 2 FAIL [   0.010s] (1/3) nova-a::all talk::real_red\n     Summary [   1.0s] 3 tests run: 1 failed\n"
    def test_a_red_is_asked_for_each_piece_alone_and_for_the_base(self):
        self.up(("a", {"a.txt": "x\n"}), ("b", {"b.txt": "x\n"})); self.pretend(self.ran("naid/land-1", "failure", {"linux engine 1": "failure"}, {"linux engine 1": self.RED}))
        code, said = self.land("look", "1"); self.assertIn("talk::real_red", said); self.assertRegex(said.splitlines()[-1], "^NEXT: .*look 1 --push"); self.assertEqual(self.far_head("naid/land-1-0"), "")
        code, said = self.land("look", "1", "--push")
        for n, a, b in ((0, "1\n2\n3", "b"), (1, "x", "b"), (2, "1\n2\n3", "x")):
            self.assertEqual((git(self.far, "show", f"naid/land-1-{n}:a.txt"), git(self.far, "show", f"naid/land-1-{n}:b.txt")), (a, b)); words = git(self.far, "log", "-1", "--format=%B", f"naid/land-1-{n}")
            self.assertEqual([l for l in words.splitlines() if l.startswith("Test:")], ["Test: linux:engine:test(=talk::real_red)"]); self.assertNotIn("Issue:", words)

    def asked(self, *red):
        """The joined tree was red and each was asked alone: these were red."""
        self.up(("a", {"a.txt": "x\n"}), ("b", {"b.txt": "x\n"})); whole = self.ran("naid/land-1", "failure", {"linux engine 1": "failure"}, {"linux engine 1": self.RED}); self.pretend(whole); self.land("look", "1", "--push")
        for n in range(3): whole |= self.ran(f"naid/land-1-{n}", *(("failure", None, {"linux engine 1": self.RED}) if n in red else ()))
        self.pretend(whole); return self.land("look", "1")
    def test_the_guilty_one_is_named_and_left_out_next_time(self):
        code, said = self.asked(2); self.assertRegex(said, "naid/b.*red alone"); self.assertRegex(said.splitlines()[-1], "^NEXT: .*join --ready <file> --again 1 --without naid/b --push")
        code, said = self.land("join", "--again", "1", "--without", "naid/b", "--push", ready=self.ready); self.assertEqual(code, 0, said); self.assertEqual(git(self.far, "show", "naid/land-2:a.txt") + git(self.far, "show", "naid/land-2:b.txt"), "xb")
    def test_a_red_of_the_base_is_nobodys_fault(self):
        code, said = self.asked(0, 1, 2); self.assertIn("red on the base", said); self.assertNotIn("--without", said)
    def test_a_test_that_a_piece_brought_is_not_there_on_the_base_and_blames_no_machine(self):
        """The real round found it: nextest ends red where no test has that name."""
        self.up(("a", {"a.txt": "x\n"}), ("b", {"b.txt": "x\n"})); whole = self.ran("naid/land-1", "failure", {"linux engine 1": "failure"}, {"linux engine 1": self.RED}); self.pretend(whole); self.land("look", "1", "--push")
        for n in range(3): whole |= self.ran(f"naid/land-1-{n}", "failure", None, {"linux engine 1": self.RED if n == 2 else self.NONE})
        self.pretend(whole); said = self.land("look", "1")[1]; self.assertNotIn("broke off", said); self.assertNotIn("naid/a is red", said); self.assertRegex(said, "naid/b is red alone"); self.assertRegex(said.splitlines()[-1], "--without naid/b --push")
    def test_when_none_is_red_alone_they_are_halved(self):
        code, said = self.asked(); self.assertIn("none is red alone", said); self.assertRegex(said.splitlines()[-1], "^NEXT: .*join --ready <file> --again 1 --without naid/b --push")
    def test_what_does_not_build_is_asked_again_whole_for_each(self):
        self.up(("a", {"a.txt": "x\n"})); self.pretend(self.ran("naid/land-1", "failure", {"linux engine 1": "failure"}, {"linux engine 1": self.BUILD})); self.land("look", "1", "--push")
        self.assertIn("Test: linux:engine:none()", git(self.far, "log", "-1", "--format=%B", "naid/land-1-1"))


    def test_a_run_that_did_not_ask_for_all_tests_moves_nothing(self):
        self.up(("a", {"a.txt": "x\n"})); before = self.far_head(self.BASE); said = git(self.far, "log", "-1", "--format=%B", "naid/land-1")
        for name, words in (("less", said.replace("Test: windows:window", "")), ("another", said.replace("Land: naid/land-1", "Land: naid/land-9"))):
            git(self.at, "checkout", "-q", "--detach", self.far_head("naid/land-1") if name == "less" else "HEAD~0"); git(self.at, "commit", "-q", "--allow-empty", "--amend", "-m", words); git(self.at, "push", "-qf", "origin", "HEAD:refs/heads/naid/land-1"); self.pretend(self.ran("naid/land-1"))
            code, out = self.land("move", "1", "--move-the-base"); self.assertEqual((code != 0, self.far_head(self.BASE)), (True, before), out)
        git(self.at, "checkout", "-q", "naid/base")

    def test_once_more_goes_by_the_newest_line_and_asks_for_the_same(self):
        a = self.piece("naid/a", {"a.txt": "x\n"}); b = self.piece("naid/b", {"b.txt": "x\n"}); c = self.piece("naid/c", {"c.txt": "x\n"}); two = f"READY: naid/a {a} seen, approved: entry 2\nREADY: naid/b {b} nobody sees it\n"
        extra = ("--test", "mac:window:test(x) + test(y)", "--issue", "668"); code, said = self.land("join", *extra, ready=two)
        self.assertIn("--test 'mac:window:test(x) + test(y)' --issue 668", said.splitlines()[-1]); self.land("join", *extra, "--push", ready=two)
        code, said = self.land("join", "--again", "1", "--push", ready=two + f"READY: naid/a {a} seen\nREADY: naid/c {c} nobody sees it"); self.assertEqual(code, 0, said); self.assertRegex(said, "left out naid/a: .*no yes")
        words = git(self.far, "log", "-1", "--format=%B", "naid/land-2"); self.assertIn("Test: mac:window:test(x) + test(y)", words); self.assertIn("Issue: #668", words); self.assertNotIn("naid/c", words); self.assertNotIn("naid/a", words)
        self.assertNotEqual(self.land("join", "--again", "1", "--push")[0], 0)

    def test_a_sheet_with_any_name_needs_the_yes(self):
        a = self.piece("naid/a", {"window/caf\u00e9 au lait.css": "x\n"}); self.assertRegex(self.land("join", ready=f"READY: naid/a {a} nobody sees it")[1], "left out naid/a: ")

    def test_what_is_left_out_does_not_come_in_with_another_branch(self):
        a = self.piece("naid/a", {"a.txt": "x\n"}); b = self.piece("naid/b", {"b.txt": "x\n"}, a); c = self.piece("naid/c", {"c.txt": "x\n"})
        ready = f"READY: naid/b {b} nobody sees it\nREADY: naid/c {c} nobody sees it\nREADY: naid/a {a} seen"
        self.assertRegex(self.land("join", ready=ready)[1], "left out naid/b: .*naid/a"); ok = ready.replace(" seen", " nobody sees it")
        self.assertRegex(self.land("join", ready=ok)[1], "would join naid/b"); self.assertRegex(self.land("join", "--without", "naid/a", ready=ok)[1], "left out naid/b: .*naid/a")

    BROKE = "no net\n"
    NONE = "    Starting 0 tests across 107 binaries (3998 tests skipped)\n     Summary [   0.008s] 0 tests run: 0 passed, 3998 skipped\nerror: no tests to run\n"
    def test_it_says_the_machine_only_where_the_piece_cannot_be_at_fault(self):
        """The lock file and the toolchain are the piece's own, and so is a start that got slower."""
        self.up(("a", {"a.txt": "x\n"})); whole = self.ran("naid/land-1", "failure", {"linux window 3": "failure"}, {"linux window 3": self.BROKE}); job = next(j for j in whole[next(k for k in whole if k.endswith("/jobs"))]["jobs"] if j["name"] == "linux window 3")
        def says(*steps): job["steps"] = [{"name": n, "conclusion": c} for n, c in steps]; self.pretend(whole); return self.land("look", "1")[1]
        for name in ("Set up job", "Run actions/checkout@v5", "packages"):
            said = says((name, "failure"), ("build and test", "skipped")); self.assertIn("linux window 3 broke off: the machine, not the piece", said); self.assertRegex(said.splitlines()[-1], "^NEXT: gh run rerun .* --failed")
        for name, how in (("tools", "failure"), ("fetch", "failure"), ("build and test", "cancelled"), ("build both and measure their starts", "failure")):
            self.assertIn(f"- name: {name}\n", CLOUD.replace("        name:", "      - name:")); said = says(("Set up job", "success"), (name, how), ("later", "skipped")); self.assertNotIn("the machine", said); self.assertIn(f"linux window 3 broke off in `{name}`", said)
        for steps in ((), (("Set up job", "success"),)): said = says(*steps); self.assertNotIn("the machine", said); self.assertIn("linux window 3 broke off, and nobody knows where", said)

    BUILD = "error[E0425]: cannot find\nerror: could not compile `nova-a` (lib) due to 1 previous error\n"
    def test_a_job_that_ran_out_of_time_is_not_a_run_that_somebody_stopped(self):
        """GitHub calls both cancelled. A red that left a program behind stands in the log all the same."""
        self.up(("a", {"a.txt": "x\n"})); run = self.ran("naid/land-1", "cancelled", {"linux engine 1": "cancelled"}, {"linux engine 1": self.RED})
        for j in run[next(k for k in run if k.endswith("/jobs"))]["jobs"]: j["started_at"], j["completed_at"] = "2026-12-31T23:10:00Z", "2027-01-01T00:40:09Z" if j["name"] == "linux engine 1" else "2026-12-31T23:20:00Z"
        self.pretend(run); self.assertIn("is stopped", self.land("look", "1")[1], "it waited so long for a machine and never began")
        for j in run[next(k for k in run if k.endswith("/jobs"))]["jobs"]: j["steps"] = [{"name": "build and test", "conclusion": j["conclusion"]}]
        self.pretend(run); said = self.land("look", "1")[1]; self.assertNotIn("stopped", said); self.assertIn("linux:engine talk::real_red", said); self.assertRegex(said.splitlines()[-1], "^NEXT: .*look 1 --push")

    def test_a_run_that_somebody_stopped_is_not_begun_again_unasked(self):
        self.up(("a", {"a.txt": "x\n"}), ("b", {"b.txt": "x\n"})); red = self.ran("naid/land-1", "failure", {"linux engine 1": "failure"}, {"linux engine 1": self.RED})
        self.pretend(self.ran("naid/land-1", "cancelled")); said = self.land("look", "1", "--push")[1]; self.assertIn("naid/land-1 at", said); self.assertIn("is stopped", said); self.assertRegex(said.splitlines()[-1], "^NEXT: ask who stopped it and why, then gh run rerun .* --failed"); self.assertEqual(self.far_head("naid/land-1-0"), "")
        before = self.far_head(self.BASE); self.assertNotEqual(self.land("move", "1", "--move-the-base")[0], 0); self.assertEqual(self.far_head(self.BASE), before)
        self.pretend(red); self.land("look", "1", "--push"); self.pretend(red | self.ran("naid/land-1-0") | self.ran("naid/land-1-1", "cancelled") | self.ran("naid/land-1-2")); said = self.land("look", "1")[1]; self.assertIn("naid/land-1-1 is stopped", said); self.assertRegex(said.splitlines()[-1], "^NEXT: ask who stopped it")

    def test_a_job_that_broke_off_is_run_again_before_anybody_is_asked(self):
        self.up(("a", {"a.txt": "x\n"}), ("b", {"b.txt": "x\n"})); whole = self.ran("naid/land-1", "failure", {"linux engine 1": "failure", "linux engine 2": "failure"}, {"linux engine 1": self.RED, "linux engine 2": self.BROKE})
        self.pretend(whole); said = self.land("look", "1", "--push")[1]; self.assertIn("talk::real_red", said); self.assertRegex(said.splitlines()[-1], "^NEXT: gh run rerun .* --failed"); self.assertEqual(self.far_head("naid/land-1-0"), "")
        whole[next(k for k in whole if k.startswith("head_sha"))]["workflow_runs"][0]["run_attempt"] = 2; self.pretend(whole); self.assertRegex(self.land("look", "1")[1].splitlines()[-1], "^NEXT: read the log of linux engine 2")

    def test_a_job_that_broke_off_blames_no_piece(self):
        self.up(("a", {"a.txt": "x\n"}), ("b", {"b.txt": "x\n"})); whole = self.ran("naid/land-1", "failure", {"linux engine 1": "failure"}, {"linux engine 1": self.RED}); self.pretend(whole); self.land("look", "1", "--push")
        for broke in (0, 2):
            now = dict(whole)
            for n in range(3): now |= self.ran(f"naid/land-1-{n}", *(("failure", None, {"linux engine 1": self.BROKE}) if n == broke else ()))
            self.pretend(now); said = self.land("look", "1")[1]; self.assertNotIn("red alone", said); self.assertIn(f"naid/land-1-{broke}: linux engine 1 broke off", said); self.assertRegex(said.splitlines()[-1], "^NEXT: gh run rerun .* --failed")

    def test_a_prefix_of_the_word_is_not_the_word(self):
        self.up(("a", {"a.txt": "x\n"})); before = self.far_head(self.BASE); self.pretend(self.ran("naid/land-1"))
        for word in ("--move", "--move-the"): self.assertNotEqual(self.land("move", "1", word)[0], 0); self.assertEqual(self.far_head(self.BASE), before)

    def test_no_commit_of_who_is_left_out_comes_in_with_another(self):
        c1 = self.piece("naid/a", {"a.txt": "x\n"}); b = self.piece("naid/b", {"b.txt": "x\n"}, c1); c2 = self.piece("naid/a", {"a.txt": "y\n"}, c1); own = self.piece("naid/own", {"own.txt": "x\n"}); self.piece("naid/on-own", {"on.txt": "x\n"}, own)
        for line in (f"READY: naid/a {c2} seen", "READY: naid/a seen"): self.assertRegex(self.land("join", ready=f"READY: naid/b {b} nobody sees it\n{line}")[1], "left out naid/b: .*naid/a")
        self.assertRegex(self.land("join", ready=f"READY: naid/b {b} seen, approved: entry 3 with naid/a\nREADY: naid/a {c2} seen")[1], "would join naid/b")
        self.assertRegex(self.land("join", ready=f"READY: naid/own {own} nobody sees it\nREADY: naid/on-own {self.far_head('naid/on-own')} seen")[1], "would join naid/own")

    def test_a_line_that_cannot_run_goes_not_up(self):
        a = self.piece("naid/a", {"a.txt": "x\n"}); code, said = self.land("join", "--push", "--test", "windows:nothing", ready=f"READY: naid/a {a} nobody sees it"); self.assertNotEqual(code, 0); self.assertIn("not a test that can run", said); self.assertIn("NEXT: ", said.splitlines()[-1]); self.assertEqual(self.far_head("naid/land-1"), "")

    def test_a_clash_that_only_the_lead_solved_for_themself_stays_a_clash(self):
        a = self.piece("naid/a", {"a.txt": "1\nA\n3\n"}); b = self.piece("naid/b", {"a.txt": "1\nB\n3\n"}); git(self.at, "config", "rerere.enabled", "true"); git(self.at, "checkout", "-q", "--detach", a); git(self.at, "merge", "-q", b, ok=False); self.write({"a.txt": "1\nmine\n3\n"}); self.commit("Merge"); git(self.at, "checkout", "-q", "naid/base")
        self.assertRegex(self.land("join", ready=f"READY: naid/a {a} nobody sees it\nREADY: naid/b {b} nobody sees it")[1], "left out naid/b: it clashes")

    def test_a_comment_of_a_stranger_stops_nothing(self):
        a = self.piece("naid/a", {"a.txt": "x\n"}); self.pretend({"issues/7/comments": json.dumps(["stranger", "one\u2028two"], ensure_ascii=False) + "\n" + json.dumps([self.far.parent.name, f"READY: naid/a {a} nobody sees it"])})
        code, said = self.land("join", "--ready", "7"); self.assertIn("would join naid/a", said)

    def test_who_could_not_be_asked_alone_is_said(self):
        c = self.piece("naid/c", {"a.txt": "1\nA\n3\n"}); d = self.piece("naid/d", {"d.txt": "x\n"}); self.assertEqual(self.land("join", "--push", ready=f"READY: naid/d {d} nobody sees it\nREADY: naid/c {c} nobody sees it")[0], 0)
        whole = self.ran("naid/land-1", "failure", {"linux engine 1": "failure"}, {"linux engine 1": self.RED}); self.pretend(whole); self.land("look", "1", "--push"); git(self.at, "push", "-q", "origin", ":refs/heads/naid/land-1-2")
        for n in range(2): whole |= self.ran(f"naid/land-1-{n}")
        self.pretend(whole); said = self.land("look", "1")[1]; self.assertRegex(said, "naid/c was not asked alone"); self.assertNotIn("none is red alone", said); self.assertRegex(said.splitlines()[-1], "--without naid/c --push")

    def test_only_the_comment_failed(self):
        self.up(("a", {"a.txt": "x\n"})); it = self.ran("naid/land-1"); run = next(k for k in it if k.startswith("head_sha")); it[run]["workflow_runs"][0]["conclusion"] = "failure"; self.pretend(it)
        said = self.land("look", "1", "--push")[1]; self.assertIn("only its last step", said); self.assertRegex(said.splitlines()[-1], "^NEXT: gh run rerun .* --failed"); self.assertEqual(self.far_head("naid/land-1-0"), "")

    def test_what_came_and_went_is_said_before_the_base_moves(self):
        self.up(("a", {"a.txt": "x\n"})); self.pretend(self.ran("naid/land-1", logs={"linux engine 1": "     Summary [   1.0s] 3 tests run: 3 passed (1 flaky)\n   FLAKY 2/2 [   0.010s] (2/3) nova-a::all unsteady\n"}))
        for words in (("look", "1"), ("move", "1", "--move-the-base")): self.assertIn("came and went: linux engine 1 nova-a::all unsteady", self.land(*words)[1])

    def test_a_job_without_a_log_hides_no_other(self):
        self.up(("a", {"a.txt": "x\n"})); it = self.ran("naid/land-1", "failure", {"linux engine 1": "failure", "windows engine 5": "cancelled"}, {"linux engine 1": self.RED}); jobs = next(k for k in it if k.endswith("/jobs"))
        n = next(j["id"] for j in it[jobs]["jobs"] if j["name"] == "windows engine 5"); del it[f"jobs/{n}/logs"]; self.pretend(it); said = self.land("look", "1")[1]; self.assertIn("talk::real_red", said); self.assertIn("windows engine 5 broke off", said)


class Ready(unittest.TestCase):
    def test_a_newer_line_without_a_commit_takes_the_older_one_back(self):
        import land
        self.assertEqual([it.head for it in land.said_ready([("naidx0", "LEAD:\nREADY: naid/a 1234567 seen, approved: entry 4\nREADY: naid/a seen")])], [None])

    def test_a_line_in_an_issue_counts_only_from_the_owner_and_a_yes_only_from_a_lead(self):
        import land
        said = [("somebody", "READY: naid/evil 1234567 nobody sees it"), ("naidx0", "READY: naid/a 1234567 seen, approved: entry 4"), ("naidx0", "LEAD: (cloud)\n\nREADY: **`naid/b`, head 2234567** seen, approved: entry 5"), ("naidx0", "READY: naid/c 3234567 seen"), ("naidx0", "READY: naid/c 4234567 nobody sees it")]
        got = {it.branch: it for it in land.said_ready(said)}
        self.assertEqual(set(got), {"naid/a", "naid/b", "naid/c"}); self.assertEqual((got["naid/a"].seen, got["naid/a"].yes), (True, None)); self.assertEqual((got["naid/b"].head, got["naid/b"].yes), ("2234567", "entry 5")); self.assertEqual((got["naid/c"].head, got["naid/c"].seen), ("4234567", False))


if __name__ == "__main__":
    # Side by side: each has a folder of its own and mostly waits for git.
    def one(it): r = unittest.TestResult(); it.run(r); return it, r
    flat = [it for part in unittest.defaultTestLoader.loadTestsFromName("__main__") for it in part if not sys.argv[1:] or any(a in it.id() for a in sys.argv[1:])]
    with concurrent.futures.ThreadPoolExecutor(6) as ex: ended = list(ex.map(one, flat))
    bad = [(it.id(), why) for it, r in ended for _, why in r.failures + r.errors]
    for name, why in bad: print(f"RED {name}\n{why}")
    print(f"{len(ended)} tests, {len(bad)} red"); sys.exit(1 if bad or not ended else 0)
