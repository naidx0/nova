"""What a list of 2,000 sessions costs, or a long talk, beside commits before, by turns.

    python window/tests/list_beside.py <a commit before>[,<another>] [--rounds 6] [--talk | --pieces] [--without-this]

It builds the tests of the window for each commit and for this one, always with the measure that lies here
(`calm_tests::two_thousand_sessions`), and runs them by turns. Two computers are never compared, and neither are two runs. With a
commit in between one sees whose it is.

`--talk`: a talk of a hundred turns whose agent works, under the wheel and while its words stream (`calm_tests::a_long_talk`).
`--pieces`: what the drawing of that list goes into, in each version (`calm_tests::what_the_list_is_drawn_for`).
`--without-this`: only those commits, so that one sees what the change of another branch does before it is joined.
"""
import argparse, json, os, pathlib, re, shutil, statistics, subprocess, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
MEASURE = "window/src/calm_tests.rs"
DRAW = "    fn draw(&mut self) -> f64 {\n"
CARD = "    pub fn card(&mut self) -> &mut stencil_ui::gfx::Renderer {\n        &mut self.draws.get_or_insert_with(renders).1\n    }\n\n"
PIECE = re.compile(r"LIST ([^:]+): ([\d. ]+)")
LINE = re.compile(r"MANY (\w+): middle ([\d.]+), longest ([\d.]+), works ([\d.]+), draws ([\d.]+), card ([\d.]+), late (\d+) of (\d+), measured (\d+), threads ([\d.]+)")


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
        # One before 1 January has no way to what its tests draw with, and gets the one of today.
        helps = at / "window/src/tests.rs"
        words = helps.read_text(encoding="utf-8")
        if "pub fn card(" not in words:
            assert words.count(DRAW) == 1, "the tests of this version draw in another way"
            helps.write_text(words.replace(DRAW, CARD + DRAW), encoding="utf-8", newline="\n")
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


def beside(commits, rounds, pieces, talk, this):
    room = pathlib.Path(tempfile.mkdtemp(prefix="list-"))
    try:
        all_ = {**{it[:8]: built(it, room) for it in commits}, **({"this": built(None, room)} if this else {})}
        seen = {}
        # No program with our code starts without a place of its own (`tools/apart`).
        own = {**os.environ, "NOVA_SETUP_TRY": str(room / "own")}
        measure, line = ("what_the_list_is_drawn_for", PIECE) if pieces else ("a_long_talk" if talk else "two_thousand_sessions", LINE)
        for n in range(rounds):
            for name in list(all_)[:: 1 if n % 2 else -1]:
                words = run(all_[name], f"calm_tests::{measure}", "--exact", "--ignored", "--nocapture", "--test-threads=1",
                            cwd=ROOT / "window", env=own, stdout=subprocess.PIPE, text=True).stdout
                found = line.findall(words)
                if not found: raise SystemExit(f"{name} measured nothing:\n{words[-3000:]}")
                for what, *numbers in found: seen.setdefault((what, name), []).append([float(it) for it in " ".join(numbers).split()])
        if pieces:
            print(f"\nWhat the list of 2,000 is drawn for, {rounds} rounds by turns, of one picture, the middle of the rounds")
            for what in dict.fromkeys(what for what, _ in seen):
                for name in all_:
                    draws, card, threads, kit, passes, calls, new = (statistics.median(it) for it in zip(*seen[what, name]))
                    print(f"{what:22} {name:9} drawing {draws:6.2f} ms  card {card:6.2f}  all threads {threads:6.1f}  kit {kit:5.2f}"
                          f"  passes {passes:5.1f}  draws {calls:5.1f}  new textures {new:5.2f}")
            return
        print(f"\n{'A talk of a hundred turns whose agent works' if talk else '2,000 sessions'}, {rounds} rounds by turns, ms of one picture,"
              " the middle of the rounds. Late: longer than 16.7. The card: what it takes of the drawing, and 0 where it does not tell."
              " All threads: what they worked for one, also beside it")
        for what in dict.fromkeys(what for what, _ in seen):
            for name in all_:
                middle, longest, works, draws, card, late, of, measured, threads = zip(*seen[what, name])
                print(f"{what:6} {name:9} middle {statistics.median(middle):6.2f} ({min(middle):.2f} to {max(middle):.2f})"
                      f"  the window's work {statistics.median(works):6.2f}  drawing {statistics.median(draws):6.2f}  the card {statistics.median(card):6.2f}"
                      f"  longest {statistics.median(longest):6.2f}, of all {max(longest):6.2f}  late {sum(late):.0f} of {sum(of):.0f}"
                      f"  rows measured in one, at most {max(measured):.0f}  all threads {statistics.median(threads):6.1f}")
    finally:
        for it in commits: subprocess.run(["git", "worktree", "remove", "--force", str(room / f"at-{it}")], cwd=ROOT)
        shutil.rmtree(room, ignore_errors=True)


if __name__ == "__main__":
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("before", help="one commit, or several with a comma between")
    ask.add_argument("--rounds", type=int, default=6)
    which = ask.add_mutually_exclusive_group()
    which.add_argument("--talk", action="store_true")
    which.add_argument("--pieces", action="store_true")
    ask.add_argument("--without-this", action="store_true")
    ask = ask.parse_args()
    beside(ask.before.split(","), ask.rounds, ask.pieces, ask.talk, not ask.without_this)
