"""How soon Nova answers a hand, against an older Nova: a letter, and from Enter until it works, the first step and the first word.

    python window/tests/begins.py <a commit before> [--rounds 5]

It builds the tests of the window for that commit and for this one, both with the `window/src/begins_tests.rs` that lies here, and runs them
by turns: a pretended agent, the first message of a session and its third, in a folder without git, in a small project and in one with
20,000 files. The clock begins at the key. Two computers are never compared, and neither are two runs. It is red when one of the numbers
is later than before by more than a tenth and by a whole picture of a screen that shows 120 in a second. What is less stands in the
table, and nobody sees it. Runs on Windows, a Mac and Linux.
"""
import argparse, collections, json, os, pathlib, shutil, statistics, subprocess, sys, tempfile

from starts_git import as_a_person_has_it

ROOT = pathlib.Path(__file__).resolve().parents[2]
PICTURE = 1000 / 120
TEST = "begins_tests::how_soon_a_turn_begins"


def run(*args, **more):
    return subprocess.run([str(it) for it in args], check=True, **more)


def built(commit, room):
    """The program with the tests of this commit, or of what lies here, and the folder that it runs in."""
    at = ROOT
    if commit:
        at = room / f"at-{commit[:8]}"
        if subprocess.run(["git", "cat-file", "-e", f"{commit}^{{commit}}"], cwd=ROOT, capture_output=True).returncode:
            # Only a whole name can be fetched by itself.
            run("git", "fetch", "-q", *(["--depth=1", "origin", commit] if len(commit) == 40 else ["--unshallow", "origin"]), cwd=ROOT)
        run("git", "worktree", "add", "-q", "--detach", at, commit, cwd=ROOT)
        shutil.copy(ROOT / "window/src/begins_tests.rs", at / "window/src/begins_tests.rs")
        main = at / "window/src/main.rs"
        words = main.read_text(encoding="utf-8")
        if "mod begins_tests;" not in words: main.write_text(words + "\n#[cfg(test)]\nmod begins_tests;\n", encoding="utf-8")
    # A folder for each: in one for both, cargo takes what the other built last for its own, for that is newer than the files here.
    target = pathlib.Path(os.environ.get("BEGINS_TARGET", room / "target")) / (commit or "here")[:8]
    env = {**os.environ, "CARGO_TARGET_DIR": str(target), "CARGO_INCREMENTAL": "0"}
    out = run("cargo", "test", "--locked", "--no-run", "--message-format=json", cwd=at / "window", env=env, stdout=subprocess.PIPE).stdout
    said = [json.loads(it) for it in out.decode().splitlines() if it.startswith("{")]
    exe = [it["executable"] for it in said if it.get("executable") and it["target"]["name"] == "nova-window" and it["profile"]["test"]]
    to = room / f"exe-{commit[:8] if commit else 'here'}{pathlib.Path(exe[-1]).suffix}"
    shutil.copy(exe[-1], to)
    # There is no room for both of them.
    if "BEGINS_TARGET" not in os.environ: shutil.rmtree(target, ignore_errors=True)
    return to, at / "window"


def measured(exe, at):
    # No program with our code starts without a place of its own (`tools/apart`).
    own = {**as_a_person_has_it(), "NOVA_SETUP_TRY": str(exe.parent / "own")}
    out = run(exe, "--exact", TEST, "--ignored", "--nocapture", "--test-threads=1", cwd=at, env=own, stdout=subprocess.PIPE).stdout.decode()
    # The first line can stand behind the name of the test.
    rows = [it[it.index("begins\t"):].split("\t") for it in out.splitlines() if "begins\t" in it]
    return {tuple(row[1:4]): float(row[4]) for row in rows}


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("before", help="one commit, or several with a comma between")
    ask.add_argument("--rounds", type=int, default=5)
    ask = ask.parse_args()
    room = pathlib.Path(tempfile.mkdtemp())
    befores = ask.before.split(",")
    both = [*(built(it, room) for it in befores), built(None, room)]
    times = [collections.defaultdict(list) for _ in both]
    for n in range(ask.rounds):
        # Who begins changes.
        for at in sorted(range(len(both)), reverse=n % 2 == 1):
            for key, ms in measured(*both[at]).items(): times[at][key].append(ms)
    print(f"\n{sys.platform}, {os.cpu_count()} processors, milliseconds, the median of {ask.rounds} rounds by turns (the fastest and the slowest)\n")
    print(f"| Folder | | | {' | '.join(it[:8] for it in befores)} | here | |\n|---|---|---|{'---:|' * len(both)}---|")
    late = 0
    for key in times[-1]:
        was, *_, now = (statistics.median(all[key]) for all in times)
        slow = now > was * 1.1 and now - was > PICTURE
        late += slow
        said = [f"{statistics.median(all[key]):.1f} ({min(all[key]):.1f} to {max(all[key]):.1f})" for all in times]
        print(f"| {' | '.join(key)} | {' | '.join(said)} | {'later' if slow else ''} |")
    print(f"\n{late} of {len(times[-1])} are later than before.")
    for it in befores: run("git", "worktree", "remove", "--force", room / f"at-{it[:8]}", cwd=ROOT)
    shutil.rmtree(room, ignore_errors=True)
    sys.exit(late > 0)


if __name__ == "__main__":
    main()
