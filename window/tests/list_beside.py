"""What a list of 2,000 sessions costs, beside commits before, by turns.

    python window/tests/list_beside.py <a commit before>[,<another>] [--rounds 6]

It builds the tests of the window for each commit and for this one, always with the measure that lies here
(`calm_tests::two_thousand_sessions`), and runs them by turns. Two computers are never compared, and neither are two runs. With a
commit in between one sees whose it is.
"""
import argparse, json, os, pathlib, re, shutil, statistics, subprocess, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
MEASURE = "window/src/calm_tests.rs"
LINE = re.compile(r"MANY (\w+): middle ([\d.]+), longest ([\d.]+), works ([\d.]+), draws ([\d.]+), late (\d+) of (\d+), measured (\d+)")


def run(*args, **more):
    return subprocess.run([str(it) for it in args], check=True, **more)


def built(commit, room):
    """The tests of this commit, or of what lies here."""
    at = ROOT
    if commit:
        at = room / f"at-{commit}"
        if subprocess.run(["git", "cat-file", "-e", f"{commit}^{{commit}}"], cwd=ROOT, capture_output=True).returncode:
            run("git", "fetch", "-q", "--unshallow", "origin", cwd=ROOT)
        run("git", "worktree", "add", "-q", "--detach", at, commit, cwd=ROOT)
        shutil.copy(ROOT / MEASURE, at / MEASURE)
    # A folder for each: in one for both, cargo takes what the other built last for its own, for that is newer than the files here.
    target = room / f"target-{commit or 'this'}"
    env = {**os.environ, "CARGO_TARGET_DIR": str(target)}
    out = run("cargo", "test", "--no-run", "--locked", "--message-format=json-render-diagnostics", cwd=at / "window", env=env, stdout=subprocess.PIPE, text=True).stdout
    said = [json.loads(it) for it in out.splitlines() if it.startswith("{")]
    exe = [it["executable"] for it in said if it.get("executable") and it["target"]["name"] == "nova-window" and it["profile"]["test"]][-1]
    to = room / f"{commit or 'this'}{pathlib.Path(exe).suffix}"
    shutil.copy(exe, to)
    shutil.rmtree(target, ignore_errors=True)
    return to


def beside(commits, rounds):
    room = pathlib.Path(tempfile.mkdtemp(prefix="list-"))
    try:
        all_ = {**{it[:8]: built(it, room) for it in commits}, "this": built(None, room)}
        seen = {}
        # No program with our code starts without a place of its own (`tools/apart`).
        own = {**os.environ, "NOVA_SETUP_TRY": str(room / "own")}
        for n in range(rounds):
            for name in list(all_)[:: 1 if n % 2 else -1]:
                words = run(all_[name], "calm_tests::two_thousand_sessions", "--exact", "--ignored", "--nocapture", "--test-threads=1",
                            cwd=ROOT / "window", env=own, stdout=subprocess.PIPE, text=True).stdout
                found = LINE.findall(words)
                if not found: raise SystemExit(f"{name} measured nothing:\n{words[-3000:]}")
                for what, *numbers in found: seen.setdefault((what, name), []).append([float(it) for it in numbers])
        print(f"\n2,000 sessions, {rounds} rounds by turns, ms of one picture, the middle of the rounds. Late: longer than 16.7")
        for what in ["wheel", "one", "fifty"]:
            for name in all_:
                middle, longest, works, draws, late, of, measured = zip(*seen[what, name])
                print(f"{what:6} {name:9} middle {statistics.median(middle):6.2f} ({min(middle):.2f} to {max(middle):.2f})"
                      f"  the window's work {statistics.median(works):6.2f}  drawing {statistics.median(draws):6.2f}"
                      f"  longest {statistics.median(longest):6.2f}, of all {max(longest):6.2f}  late {sum(late):.0f} of {sum(of):.0f}"
                      f"  rows measured in one, at most {max(measured):.0f}")
    finally:
        for it in commits: subprocess.run(["git", "worktree", "remove", "--force", str(room / f"at-{it}")], cwd=ROOT)
        shutil.rmtree(room, ignore_errors=True)


if __name__ == "__main__":
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("before", help="one commit, or several with a comma between")
    ask.add_argument("--rounds", type=int, default=6)
    ask = ask.parse_args()
    beside(ask.before.split(","), ask.rounds)
