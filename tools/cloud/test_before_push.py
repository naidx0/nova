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


class Pushes(unittest.TestCase):
    def setUp(self):
        self.at = os.path.realpath(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.at, True)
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

    def run_it(self, *words, said=""):
        # Without cargo, so that nothing is built.
        env = {**os.environ, "HOME": self.at, "PATH": os.pathsep.join(it for it in os.environ["PATH"].split(os.pathsep) if not os.path.exists(os.path.join(it, "cargo")))}
        done = subprocess.run([sys.executable, os.path.join(self.at, TOOL), *words], cwd=self.at, input=said, capture_output=True, text=True, env=env)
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
        self.commit("feat: a")
        code, said = self.push()
        self.assertEqual((code, "no green check" in said), (1, True), said)
        self.assertEqual(self.run_it()[0], 0)
        self.assertEqual(self.push()[0], 0)
        self.git("commit", "-q", "--amend", "-m", "feat: other words, the same files")
        self.assertEqual(self.push()[0], 0)
        self.write("crates/nova-a/src/more.rs", "pub fn b() {}\n")
        self.commit("feat: b")
        self.assertEqual(self.push()[0], 1)

    def test_what_is_not_in_the_commit_is_not_checked(self):
        self.write("crates/nova-a/src/more.rs", "pub fn a() {}\n")
        code, said = self.run_it()
        self.assertEqual((code, "not in the commit" in said), (1, True), said)

    def test_a_hurry_is_said_and_kept(self):
        self.write("crates/nova-a/src/more.rs", "pub fn a() {}\n")
        self.commit("feat: a\n\nUnchecked: soon")
        self.assertEqual(self.push()[0], 1)
        self.git("commit", "-q", "--amend", "-m", "feat: a\n\nUnchecked: the machine has no room for a build")
        code, said = self.push()
        self.assertEqual((code, "UNCHECKED" in said), (0, True), said)
        with open(os.path.join(self.at, ".git/before-push.txt"), encoding="utf8") as file: self.assertIn("no room for a build", file.read())

    def test_what_an_agent_wants_to_run(self):
        self.write("crates/nova-a/src/more.rs", "pub fn a() {}\n")
        self.commit("feat: a")
        for words, code in (("ls", 0), ("git status", 0), ("git push", 2), ("cd . && git push -u origin HEAD", 2), ("git push --no-verify", 2), ("git commit -m a && git push", 2),
                            ("git stash push", 0), ("grep -r 'git push' .", 0), ("git push origin --delete old", 0), ("git push --dry-run", 0)):
            asked = json.dumps({"cwd": self.at, "tool_input": {"command": words}})
            done = subprocess.run(["sh", os.path.join(self.at, "tools/cloud/hooks/claude.sh"), "asks"], input=asked, capture_output=True, text=True, cwd=self.at)
            self.assertEqual(done.returncode, code, f"{words}: {done.stderr}")


if __name__ == "__main__":
    unittest.main()
