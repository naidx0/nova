"""One planted fault of each kind that before-push.py knows without a build, and a clean change. In a small repository of its own.
   python3 tools/cloud/test_before_push.py"""
import json, os, shutil, subprocess, sys, tempfile, unittest

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
TOOL = ".claude/skills/verify/tools/before-push.py"
LIB = """#[cfg(test)]
mod tests {
    #[test]
    fn it_adds() {}
    #[test]
    #[ignore = "asked for"]
    fn it_draws() {}
    #[cfg(windows)]
    #[test]
    fn only_on_windows() {}
}
mod more;
"""
# What makes a push dear: GitHub's machines run tests for it.
ASKS = "\n\nTest: linux:engine:test(it_adds)"


class Pushes(unittest.TestCase):
    def setUp(self):
        self.at, self.home = os.path.realpath(tempfile.mkdtemp()), os.path.realpath(tempfile.mkdtemp())
        for it in (self.at, self.home): self.addCleanup(shutil.rmtree, it, True)
        # What builds only pretends: it says what stands in `says`, and ends red when there is something.
        os.makedirs(os.path.join(self.home, ".cargo/bin"))
        for name in ("cargo", "rustc"):
            with open(os.path.join(self.home, ".cargo/bin", name), "w") as file: file.write('#!/bin/sh\necho "host: x86_64-unknown-linux-gnu"\n[ "$2" = run ] || exit 0\ncase "$*" in *--no-run*) exit 0 ;; esac\n[ -f "$HOME/says" ] || exit 0\n[ ! -f "$HOME/only" ] || case "$*" in *"$(cat "$HOME/only")"*) ;; *) exit 0 ;; esac\ncat "$HOME/says"; exit 100\n')
            os.chmod(file.name, 0o755)
        self.write(".claude/skills/verify/tools/window-types.sh", "exit 0\n")
        self.write("window/Cargo.toml", '[package]\nname = "window"\n')
        for one in (TOOL, ".claude/skills/verify/tools/known-reds.txt", "tools/cloud/asks.py", "tools/cloud/there.py", "tools/cloud/hooks/claude.sh", "tools/cloud/hooks/pre-push"):
            os.makedirs(os.path.dirname(os.path.join(self.at, one)), exist_ok=True)
            shutil.copy(os.path.join(ROOT, one), os.path.join(self.at, one))
        self.write("crates/nova-a/Cargo.toml", '[package]\nname = "nova-a"\n')
        self.write("crates/nova-a/src/lib.rs", LIB)
        self.write("crates/nova-a/src/more.rs", 'macro_rules! each {\n    ($($name:ident)*) => {$(\n        #[test]\n        fn $name() {}\n    )*};\n}\neach! { made_one made_two }\neach!(made_three made_four);\nmacro_rules! short {\n    ($($name:ident)*) => { $(#[test] fn $name() {})* };\n}\nshort!(made_a made_b);\neach! {\n    made_five\n    made_six\n}\n')
        self.git("init", "-q", "-b", "work")
        self.commit("begin")
        self.git("update-ref", "refs/remotes/origin/next", "HEAD")

    def git(self, *words):
        env = {**os.environ, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull}
        return subprocess.run(["git", "-c", "user.name=a", "-c", "user.email=a@example.com", *words], cwd=self.at, check=True, capture_output=True, text=True, env=env).stdout.strip()

    def write(self, name, text):
        os.makedirs(os.path.dirname(os.path.join(self.at, name)), exist_ok=True)
        with open(os.path.join(self.at, name), "w", encoding="utf8") as file: file.write(text)

    def commit(self, message):
        self.git("add", "-A")
        self.git("commit", "-q", "--allow-empty", "-m", message)

    def env(self):
        return {**os.environ, "HOME": self.home, "PATH": os.pathsep.join(it for it in os.environ["PATH"].split(os.pathsep) if not os.path.exists(os.path.join(it, "cargo")))}

    def run_it(self, *words, said="", at=None):
        done = subprocess.run([sys.executable, os.path.join(at or self.at, TOOL), *words], cwd=at or self.at, input=said, capture_output=True, text=True, env=self.env())
        return done.returncode, done.stdout + done.stderr

    def refused(self, message, word, **files):
        for name, text in files.items(): self.write("docs/" + name + ".md", text)
        self.commit(message)
        code, said = self.run_it("--quick")
        self.assertEqual(code, 1, said)
        self.assertIn(word, said)

    def test_a_clean_change_goes(self):
        self.write("docs/a.md", "Words.\n")
        self.commit("docs: words\n\nTest: linux:engine:test(it_adds)\nTest: windows:engine:test(only_on_windows)\nTest: linux:engine:test(=more::made_two)\nTest: linux:engine:test(=more::made_four)\nTest: linux:engine:test(=more::made_six)\nTest: linux:engine:test(=more::made_b)\nLook: linux:engine:test(it_draws)")
        self.assertEqual(self.run_it("--quick")[0], 0, self.run_it("--quick")[1])

    def test_the_tests_of_the_kit_are_known_too(self):
        # It goes in with tabs, and its build script knows words for more than one system.
        self.write("window/vendor/stencil-gfx/Cargo.toml", '[package]\nname = "stencil-gfx"\n')
        self.write("window/vendor/stencil-gfx/src/lib.rs", "mod path;\n#[cfg(all(test, native))]\nmod small;\n#[cfg(all(test, wasm))]\nmod page;\n")
        self.write("window/vendor/stencil-gfx/src/path.rs", "fn adds() {}\n\n#[cfg(test)]\nmod tests {\n\tuse super::*;\n\n\t#[cfg(windows)]\n\t#[test]\n\tfn it_is_small() {\n\t\tadds();\n\t}\n}\n")
        for it in ("small", "page"): self.write(f"window/vendor/stencil-gfx/src/{it}.rs", f"#[test]\nfn it_draws_a_{it}() {{}}\n")
        self.commit("docs: words\n\nTest: windows:kit:test(=path::tests::it_is_small)\nTest: mac:kit:test(=small::it_draws_a_small)")
        self.assertEqual(self.run_it("--quick")[0], 0, self.run_it("--quick")[1])
        self.refused("fix: a\n\nTest: windows:kit:test(it_draws_a_page)", "names no test")

    def test_what_needs_a_relay_of_its_own_runs_on_each_system(self):
        asked = "".join(f"Test: {on}:engine:package(nova-road)\n" for on in ("linux", "windows", "mac"))
        said = subprocess.run([sys.executable, os.path.join(self.at, "tools/cloud/asks.py")], input=asked, capture_output=True, text=True).stdout
        for job in json.loads(said.partition("jobs=")[2].partition("\n")[0]): self.assertIn("--features nova-road/relay-test", job["what"], job["name"])

    def test_a_measure_names_no_tests_and_goes(self):
        first = self.git("rev-parse", "HEAD")[:9]
        for it in ("--budget", "--opens 24 --heap", "--streams"):
            self.commit(f"docs: words\n\nTest: windows:start:{first} {it}")
            self.assertEqual(self.run_it("--quick")[0], 0, self.run_it("--quick")[1])

    def test_a_filter_that_names_nothing(self): self.refused("fix: a\n\nTest: linux:engine:test(it_ads)", "names no test")
    def test_a_filter_for_another_system(self): self.refused("fix: a\n\nTest: linux:engine:test(only_on_windows)", "there on windows")
    def test_a_filter_of_tests_that_wait_to_be_asked(self): self.refused("fix: a\n\nTest: linux:engine:test(it_draws)", "`Look:` line")
    def test_a_filter_that_cannot_be_read(self): self.refused("fix: a\n\nTest: linux:engine:test(it_adds", "cannot be read")
    def test_a_crate_or_a_program_that_is_not_there(self): self.refused("fix: a\n\nTest: linux:engine:test(it_adds) | binary(drafts)", "there is no binary drafts")
    def test_a_system_that_nobody_knows(self): self.refused("fix: a\n\nTest: lunix:engine:test(it_adds)", "not a test that can run")
    def test_which_tests_are_there_and_which_are_guards(self):
        self.write("crates/nova-a/src/more.rs", "#[cfg(test)]\n#[path = \"far.rs\"]\nmod deep;\n")
        self.write("crates/nova-a/src/far.rs", """fn files() -> String {
    env!("CARGO_MANIFEST_DIR").to_owned() + "/src"
}
#[test]
fn no_file_says_it_twice() {
    files();
}
fn opens() -> World {
    World::new()
}
#[test]
fn what_opens_a_window_is_no_guard() {
    files();
    opens();
}
#[tokio::test]
async fn it_waits() {}
""")
        says = "import importlib.util as u, sys; s = u.spec_from_file_location('bp', sys.argv[1]); bp = u.module_from_spec(s); s.loader.exec_module(bp); " \
               "all = bp.there.tests('.', 'engine', 'linux'); print([it.name for it in bp.there.chosen(sys.argv[2], all)], [it.name for it in bp.guards('engine', all)])"
        said = subprocess.run([sys.executable, "-c", says, os.path.join(self.at, TOOL), "test(/^more::/) and not test(#*_guard) - test(=more::deep::it_waits)"], cwd=self.at, capture_output=True, text=True)
        self.assertEqual(said.stdout.strip(), "['more::deep::no_file_says_it_twice'] ['more::deep::no_file_says_it_twice']", said.stderr)

    def test_an_example_that_linux_cannot_have_is_no_fault(self):
        self.write("crates/nova-a/examples/window.rs", "use nova_windows::Ask;\n")
        self.write("crates/nova-a/examples/held.rs", "use nova_a::gone;\n")
        says = "import importlib.util as u, sys; s = u.spec_from_file_location('bp', sys.argv[1]); bp = u.module_from_spec(s); s.loader.exec_module(bp); bp.SYSTEM = 'linux'\n" \
               "try: bp.compiles('it', [sys.executable, '-c', 'import sys; print(sys.argv[1]); sys.exit(101)', sys.argv[2]], '.', 'mend')\n" \
               "except bp.Red as why: print('RED', why)\n" \
               "print(bp.left_out)"
        for files, words in ((["window"], "['crates/nova-a/examples/window.rs: it does not build on Linux']"), (["window", "held"], "RED it does not compile: crates/nova-a/examples/held.rs:1:5: error: gone")):
            errors = "\n".join(f"crates/nova-a/examples/{it}.rs:1:5: error: gone" for it in files)
            said = subprocess.run([sys.executable, "-c", says, os.path.join(self.at, TOOL), errors], cwd=self.at, capture_output=True, text=True)
            self.assertIn(words, said.stdout, said.stderr)
            self.assertEqual("RED" in said.stdout, len(files) > 1)

    def test_a_key(self): self.refused("fix: a", "looks like a key", a="ghp_" + "aB3" * 12)
    def test_a_clash_that_was_not_mended(self): self.refused("fix: a", "left of a clash", a="<<<<<<< HEAD\na\n")
    def test_a_folder_of_a_person(self): self.refused("fix: a\n\nSeen in /Users/" + "jdoe/dev", "folder of a person")
    def test_a_long_dash(self): self.refused("fix: a \u2014 b", "long dash")

    def push(self):
        head = self.git("rev-parse", "HEAD")
        return self.run_it("--hook", said=f"refs/heads/work {head} refs/heads/naid/work {'0' * 40}\n")

    def test_code_goes_only_with_a_green_check_for_exactly_these_files(self):
        self.write("crates/nova-a/src/more.rs", "pub fn a() {}\n")
        self.commit("feat: a" + ASKS)
        code, said = self.push()
        self.assertEqual((code, "no green check" in said), (1, True), said)
        self.assertEqual(self.run_it()[0], 0)
        self.assertEqual(self.push()[0], 0)
        self.git("commit", "-q", "--amend", "-m", "feat: other words, the same files" + ASKS)
        self.assertEqual(self.push()[0], 0)
        self.write("crates/nova-a/src/more.rs", "pub fn b() {}\n")
        self.commit("feat: b" + ASKS)
        self.assertEqual(self.push()[0], 1)

    def test_what_is_only_kept_at_the_server_needs_no_build(self):
        self.write("crates/nova-a/src/more.rs", "pub fn a() {}\n")
        self.commit("feat: a, half of it")
        self.assertEqual(self.push(), (0, ""))
        self.assertEqual(self.agent("git push"), 0)
        self.git("commit", "-q", "--amend", "-m", "feat: a" + ASKS)
        self.assertEqual((self.push()[0], self.agent("git push")), (1, 2))
        self.write("docs/a.md", "ghp_" + "aB3" * 12)
        self.commit("feat: a, more of it")
        self.assertEqual(self.push()[0], 1)

    def test_what_is_not_in_the_commit_is_not_checked(self):
        self.write("crates/nova-a/src/more.rs", "pub fn a() {}\n")
        code, said = self.run_it()
        self.assertEqual((code, "not in the commit" in said), (1, True), said)
        self.write("DESIGN.md", "a")
        self.commit("feat: a")
        self.write("DESIGN.md", "b")
        self.assertEqual(self.run_it()[0], 1)

    def test_a_hurry_is_said_and_kept(self):
        self.write("crates/nova-a/src/more.rs", "pub fn a() {}\n")
        self.commit("feat: a\n\nUnchecked: soon")
        self.assertEqual(self.push()[0], 1)
        self.git("commit", "-q", "--amend", "-m", "feat: a\n\nUnchecked: the machine has no room for a build")
        code, said = self.push()
        self.assertEqual((code, "UNCHECKED" in said), (0, True), said)
        with open(os.path.join(self.at, ".git/before-push.txt"), encoding="utf8") as file: self.assertIn("no room for a build", file.read())

    def code(self):
        self.write("crates/nova-a/src/more.rs", "pub fn a() {}\n#[cfg(test)]\nmod new {\n    #[test]\n    fn it_is_new() {}\n}\n")
        self.commit("feat: a" + ASKS)

    def test_a_green_that_looked_at_less_is_none(self):
        self.code()
        self.assertEqual(self.run_it("--base", "HEAD")[0], 0)
        self.assertEqual(self.push()[0], 1)

    def test_without_cargo_there_is_no_green(self):
        self.code()
        os.remove(os.path.join(self.home, ".cargo/bin/cargo"))
        code, said = self.run_it()
        self.assertEqual((code, "no cargo here" in said, self.push()[0]), (1, True, 1), said)

    def test_a_key_that_was_taken_out_again(self):
        self.write("docs/a.md", "ghp_" + "aB3" * 12)
        self.commit("docs: a")
        self.refused("docs: b", "looks like a key", a="nothing")

    def test_a_key_that_only_a_merge_had(self):
        self.git("branch", "side")
        self.write("docs/a.md", "one\n")
        self.commit("docs: a")
        self.git("checkout", "-q", "side")
        self.write("docs/a.md", "two\n")
        self.commit("docs: b")
        with self.assertRaises(subprocess.CalledProcessError): self.git("merge", "-q", "work")
        self.write("docs/a.md", "ghp_" + "aB3" * 12 + "\n")
        self.commit("merge: both")
        self.refused("docs: c", "looks like a key", a="one\ntwo\n")

    def test_a_file_that_moved_away_is_gone(self):
        self.git("mv", "crates/nova-a/src/more.rs", "more.rs")
        self.commit("feat: a" + ASKS)
        self.assertEqual(self.push()[0], 1)

    def test_a_filter_of_a_branch_that_does_not_lie_here(self):
        self.code()
        self.assertEqual(self.run_it()[0], 0)
        self.git("branch", "other")
        self.write("crates/nova-a/src/more.rs", "pub fn b() {}\n")
        self.commit("feat: b")
        self.assertEqual(self.agent("git push origin other"), 0)
        for line in ("linux:engine:test(no_such_test)", "lunix:engine:test(it_adds)"):
            self.git("checkout", "-q", "other")
            self.git("commit", "-q", "--amend", "-m", f"feat: a\n\nTest: {line}")
            self.git("checkout", "-q", "work")
            self.assertEqual(self.agent("git push origin other"), 2, line)

    def test_a_message_on_the_way(self):
        self.commit("docs: a\n\nSeen in /home/" + "jdoe/dev")
        self.refused("docs: b", "folder of a person", a="b")

    def test_what_nextest_says_of_a_red_test(self):
        self.code()
        def says(state, name="more::new::it_is_new"):
            with open(os.path.join(self.home, "says"), "w") as file: file.write(f"  TRY 2 {state} [   0.012s] (3/4) nova-a {name}\n    thread '{name}' (12) panicked at src/more.rs:5:9:\n    planted\n")
            return self.run_it()
        code, said = says("FAIL")
        self.assertEqual((code, "are red" in said or "is red" in said, "planted" in said), (1, True, True), said)
        for state in ("ABRT", "FL+LK", "SIG 42"): self.assertEqual(says(state)[0], 1, state)
        # Ended by the check itself, because the time was over.
        self.assertEqual(says("TERM")[0], 0)
        code, said = says("TMT")
        self.assertEqual((code, "did not come to an end" in said), (0, True), said)
        # What was green so far had only been ended by the check.
        os.remove(os.path.join(self.at, ".git/before-push.txt"))
        self.git("commit", "-q", "--amend", "-m", "test(native): a" + ASKS)
        code, said = says("FAIL")
        self.assertEqual((code, "red on purpose" in said), (0, True), said)
        self.assertEqual(self.push()[0], 0)
        self.assertEqual(says("FAIL", "tests::it_adds")[0], 1)
        # It holds only as long as the commit says that it is meant.
        self.git("commit", "-q", "--amend", "-m", "feat: a" + ASKS)
        self.assertEqual(self.push()[0], 1)
        # And only for the tests of that commit.
        self.write("docs/b.md", "b")
        self.commit("test(native): b")
        self.assertEqual(says("FAIL")[0], 1)

    def test_a_fault_that_was_there_before_stops_nobody(self):
        self.write("crates/nova-a/src/rules.rs", '#[test]\nfn no_file_says_it() {\n    include_str!("more.rs");\n}\n')
        self.write("crates/nova-a/src/old.rs", "")
        self.write("crates/nova-a/src/lib.rs", LIB + "#[cfg(test)]\nmod rules;\n")
        self.commit("feat: the guard")
        self.git("update-ref", "refs/remotes/origin/next", "HEAD")
        self.code()
        with open(os.path.join(self.home, "only"), "w") as file: file.write("no_file_says_it")
        def says(what, ends="note: run with `RUST_BACKTRACE=1`"):
            with open(os.path.join(self.home, "says"), "w") as file: file.write(f"        FAIL [   0.012s] (3/4) nova-a rules::no_file_says_it\n    thread 'rules::no_file_says_it' (12) panicked at src/rules.rs:3:5:\n    1 file: [\"{what}\"]\n    {ends}\n")
            return self.run_it()
        for ends in ("note: run with `RUST_BACKTRACE=1`", "stack backtrace:\n  0: more.rs"):
            code, said = says("src/old.rs says it", ends)
            self.assertEqual((code, "RED on the commit you began with" in said), (0, True), said)
        for what in ("src/more.rs says it", "src/old.rs and more.rs", "a name that stands twice"):
            code, said = says(what)
            self.assertEqual((code, "is red: rules::no_file_says_it" in said), (1, True), said)

    def test_a_push_from_another_worktree_through_the_hook_of_git(self):
        server, other = os.path.join(self.home, "server"), os.path.join(self.home, "other")
        subprocess.run(["git", "init", "-q", "--bare", server], check=True)
        self.git("remote", "add", "origin", server)
        self.git("config", "core.hooksPath", "tools/cloud/hooks")
        self.git("worktree", "add", "-q", "-b", "other", other)
        first, self.at = self.at, other
        self.code()
        push = lambda: subprocess.run(["git", "push", "-q", "origin", "other"], cwd=other, capture_output=True, text=True, env=self.env())
        done = push()
        self.assertEqual((done.returncode, "no green check" in done.stderr), (1, True), done.stderr)
        # An agent whose session began in the first folder is asked too.
        self.at = first
        self.assertEqual(self.agent("git push", other), 2)
        self.assertEqual((self.agent("git push"), self.agent(f"cd {other} && git push"), self.agent(f"git -C '{other}' push"), self.agent("cd /nowhere && git push")), (0, 2, 2, 2))
        self.at = other
        self.assertEqual(self.run_it()[0], 0)
        self.assertEqual((self.agent("git push", other), self.agent("git push", os.path.join(other, "crates"))), (0, 0))
        self.assertEqual(push().returncode, 0)
        self.at = first

    def agent(self, words, at=None):
        asked = json.dumps({"cwd": at or self.at, "tool_input": {"command": words}})
        return subprocess.run(["sh", os.path.join(self.at, "tools/cloud/hooks/claude.sh"), "asks"], input=asked, capture_output=True, text=True, cwd=self.at, env=self.env()).returncode

    def test_an_agent_that_pushes_another_branch(self):
        self.git("branch", "good")
        self.code()
        self.git("branch", "bad")
        self.git("checkout", "-q", "good")
        for words, code in (("git push", 0), ("git push origin good", 0), ("git push origin bad", 2), ("git push -u origin +bad:refs/heads/x", 2), ("git push --all origin", 2), ("git push --repo=origin bad", 2), ("git push origin :bad", 0)):
            self.assertEqual(self.agent(words), code, words)

    def test_what_an_agent_wants_to_run(self):
        self.write("crates/nova-a/src/more.rs", "pub fn a() {}\n")
        self.commit("feat: a" + ASKS)
        for words, code in (("ls", 0), ("git status", 0), ("git push", 2), ("cd . && git push -u origin HEAD", 2), ("git push --no-verify", 2), ("git commit -m a && git push", 2),
                            ("git --no-pager push", 2), ("timeout 100 git push", 2), ("if true; then git push; fi", 2), ("git push 2>&1 | tail -3", 2),
                            ("git stash push", 0), ("grep -r 'git push' .", 0), ("git log --grep push", 0), ("git push origin --delete old", 0), ("git push --dry-run", 0)):
            self.assertEqual(self.agent(words), code, words)


if __name__ == "__main__":
    unittest.main()
