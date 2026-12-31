"""For one proof: one fault of each kind that only a build shows, planted on the base, and what before-push.py says to it, for the third time."""
import json, os, re, subprocess, sys, time
TOOL = ".claude/skills/verify/tools/before-push.py"
def sh(*words): return subprocess.run(words, check=True, capture_output=True, text=True).stdout.strip()
def add(name, text):
    with open(name, "a", encoding="utf8") as file: file.write(text)
def word():
    name = "crates/nova-model/src/tools.rs"
    text = open(name, encoding="utf8").read()
    open(name, "w", encoding="utf8").write(text.replace("pub enum Want {\n", "pub enum Want {\n    /// Planted.\n    PlantedHere,\n", 1))
RED = "\n#[cfg(test)]\nmod planted {\n    #[test]\n    fn a_planted_one() {\n        assert_eq!(1, 2, \"planted\");\n    }\n}\n"
CASES = [
    ("clean, in the engine and in the window", "feat(native): planted", lambda: (add("crates/nova-desk/src/lib.rs", "// Planted.\n"), add("window/src/main.rs", "// Planted.\n")), 0),
    ("clean, in the window alone", "feat(native): planted", lambda: add("window/src/talk/rows.rs", "// Planted.\n"), 0),
    ("clean, a sheet alone", "feat(native): planted", lambda: add("window/src/look.css", "\n/* Planted. */\n"), 0),
    ("clean, in one crate of the engine", "feat(native): planted", lambda: add("crates/nova-changes/src/lib.rs", "// Planted.\n"), 0),
    ("a new word that another crate does not know", "feat(native): planted", word, 1),
    ("an example that does not compile", "feat(native): planted", lambda: add("crates/nova-host/examples/held.rs", "fn planted() -> u32 { \"a\" }\n"), 1),
    ("does not compile on Windows alone", "feat(native): planted", lambda: add("window/src/main.rs", "#[cfg(windows)]\nfn planted() -> u32 {\n    \"a\"\n}\n"), 1),
    ("does not compile on a Mac alone", "feat(native): planted", lambda: add("window/src/main.rs", "#[cfg(target_os = \"macos\")]\nfn planted() -> u32 {\n    \"a\"\n}\n"), 1),
    ("a size of its own in a sheet", "feat(native): planted", lambda: add("window/src/look.css", "\n.planted-here { font-size: 13px }\n"), 1),
    ("a red test", "feat(native): planted", lambda: add("crates/nova-changes/src/lib.rs", RED), 1),
    ("a red test on purpose", "test(native): planted", lambda: add("crates/nova-changes/src/lib.rs", RED), 0),
]
base = sh("git", "rev-parse", "HEAD")
sh("git", "config", "user.name", "planted"); sh("git", "config", "user.email", "planted@example.com")
bad = 0
def go(what, message, plant, code, *before):
    global bad
    sh("git", "checkout", "-q", "--force", "--detach", base)
    plant()
    sh("git", "commit", "-qam", message)
    begun = time.time()
    done = subprocess.run([*before, sys.executable, TOOL, "--base", base], capture_output=True, text=True)
    right = done.returncode == code
    bad += not right
    print(f"\n##### {'RIGHT' if right else 'WRONG'} {what}: exit {done.returncode}, {time.time() - begun:.0f} s\n{done.stdout}{done.stderr}", flush=True)
go("(to be warm)", "feat(native): planted", CASES[0][2], 0)
for case in CASES: go(*case)
sh("git", "checkout", "-q", "--force", "--detach", base); CASES[8][2](); sh("git", "commit", "-qam", "feat(native): a base with a fault"); base = sh("git", "rev-parse", "HEAD")
go("clean, on a base that breaks a rule", "feat(native): planted", CASES[1][2], 0)
sh("git", "checkout", "-q", "--force", "--detach", base + "~1"); base = sh("git", "rev-parse", "HEAD")
if os.getuid(): go("clean, and I am root", "feat(native): planted", CASES[3][2], 0, "sudo", "-E", "env", f"PATH={os.environ['PATH']}", f"HOME={os.environ['HOME']}", "GIT_CONFIG_COUNT=1", "GIT_CONFIG_KEY_0=safe.directory", "GIT_CONFIG_VALUE_0=*")
sys.exit(bad)
