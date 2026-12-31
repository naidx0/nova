#!/usr/bin/env python3
"""How Nova feels, as one table, and whether it became worse: `window/src/tests/feel.rs` for this version, or for two at once.

    python3 tools/feel.py                     this one alone, with all that is not committed yet
    python3 tools/feel.py <commit>            that commit and this one, both at once. It ends red when this one is worse
    python3 tools/feel.py <commit> --release  built as people get it, for a real computer. The first build takes long

    --rounds 3     so often each of the two is measured
    --same 20      this one against itself, so often, and how often that would have been red: it says where the line belongs
    --back 2       this one is held back by so many milliseconds in each picture: it has to be red
    --out FOLDER   the tables and all that was measured, without a word of anybody

Without --release our own part of it is slow, as in every test: then only the difference of two versions says something.
It counts what the thread of the window works, so what else runs there does not matter much. It says nothing about a graphics
card, a screen, the system around it, or what a hand feels.
"""
import argparse, json, os, pathlib, shutil, statistics, subprocess, sys, tempfile, time

BEGUN = time.monotonic()
ROOT = pathlib.Path(__file__).resolve().parent.parent
FEEL = "window/src/tests/feel.rs"


def build(at, release, target):
    """The program with the tests of the window in it."""
    line = ["cargo", "test", "--no-run", "--locked", "--bin", "nova-window", "--message-format=json", *["--release"] * release]
    env = {**os.environ, "CARGO_TARGET_DIR": str(target), "CARGO_INCREMENTAL": "0"}
    done = subprocess.run(line, cwd=at / "window", env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, encoding="utf-8", errors="replace")
    said = [json.loads(it) for it in done.stdout.splitlines() if it.startswith("{")]
    if done.returncode:
        reds = [it["message"]["rendered"] for it in said if it["reason"] == "compiler-message" and it["message"]["level"] == "error"]
        sys.exit(f"it does not build: {at}\n" + ("\n".join(reds) or done.stderr[-3000:]))
    for it in said:
        if it.get("executable") and it["profile"]["test"] and it["target"]["name"] == "nova-window": return pathlib.Path(it["executable"])
    sys.exit("cargo built no tests of the window")


def before(commit, release, target, room):
    """The older one. What measures is this commit's, whatever it measures."""
    at = room / "before"
    subprocess.run(["git", "worktree", "add", "--detach", "--force", str(at), commit], cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
    try:
        shutil.copy(ROOT / FEEL, at / FEEL)
        tests = at / "window/src/tests.rs"
        said = tests.read_text(encoding="utf-8")
        if "\nmod feel;" not in said: tests.write_text(said.replace("\nmod at_work;", "\nmod at_work;\nmod feel;", 1), encoding="utf-8")
        return keep(build(at, release, target), room / "older")
    finally:
        subprocess.run(["git", "worktree", "remove", "--force", str(at)], cwd=ROOT, check=False)


def keep(program, to):
    to = to.with_suffix(program.suffix)
    shutil.copy2(program, to)
    return to


def start(program, room, test, says, more):
    out = room / f"{says}-{time.monotonic_ns()}.json"
    env = {**os.environ, **more, says: str(out)}
    line = [str(program), f"tests::feel::{test}", "--exact", "--ignored", "--nocapture"]
    return out, subprocess.Popen(line, cwd=ROOT / "window", env=env, stdout=open(out.with_suffix(".log"), "wb"), stderr=subprocess.STDOUT)


def ends(run):
    out, program = run
    if program.wait() or not out.exists():
        sys.exit("it could not be measured:\n" + out.with_suffix(".log").read_text(encoding="utf-8", errors="replace")[-3000:])
    return json.loads(out.read_text())


def turns(programs, rounds, room, mores):
    """Both at the same time, so that whatever else happens on this computer happens to both."""
    all_ = [[] for _ in programs]
    for n in range(rounds):
        runs = [(k, start(programs[k], room, "how_nova_feels", "NOVA_FEEL", mores[k])) for k in (range(len(programs)) if n % 2 == 0 else reversed(range(len(programs))))]
        for k, run in runs: all_[k].append({(it["moment"], it["when"], it["hz"]): it for it in ends(run)})
        print(f"round {n + 1} of {rounds}, after {time.monotonic() - BEGUN:.0f} s", flush=True)
    return all_


def of(them, part=0.5):
    them = sorted(them)
    return them[min(int(len(them) * part), len(them) - 1)] if them else 0.0


# Of one line in one run: what decides, and how it is said.
LATE, WAY, WORK = (lambda it: it["late"]), (lambda it: of(it["ways"])), (lambda it: of(it["works"], 0.95))


def worse(old, new):
    """What of this line got worse, in words. `old` and `new`: the same line of each round.

    Each round of the new one has to lie over each of the old one: one that lies among them is not told apart from it. And by more
    than MARGIN, which is what one version differed from itself, see `--same`."""
    out = []
    for says, value, more, least in (("late", LATE, 0.0, 2), ("way", WAY, MARGIN, LEAST)):
        a, b = [value(it) for it in old], [value(it) for it in new]
        if min(b) > max(a) and statistics.median(b) > statistics.median(a) * (1 + more) and statistics.median(b) - statistics.median(a) >= least: out.append(says)
    # A picture that took 16.6 ms and takes 16.7 now is late, and nobody sees that.
    a, b = statistics.median(map(WORK, old)), statistics.median(map(WORK, new))
    if "late" in out and b < a * (1 + MARGIN): out.remove("late")
    return out


MARGIN, LEAST = 0.15, 0.5


def table(all_, names):
    """The middle of all rounds."""
    mid = lambda runs, key, value: statistics.median(value(run[key]) for run in runs)
    rows, reds = [], []
    for key in all_[0][0]:
        name, when, hz = key
        both = []
        for runs in all_:
            way = f"{mid(runs, key, WAY):.1f}, {max(of(run[key]['ways'], 1) for run in runs):.1f}" if runs[0][key]["ways"] else ""
            both.append(f"{mid(runs, key, lambda it: len(it['works'])):.0f}, {mid(runs, key, LATE):.0f} | {mid(runs, key, lambda it: of(it['works'], 1)):.1f} | {way}")
        red = worse([run[key] for run in all_[0]], [run[key] for run in all_[1]]) if len(all_) > 1 else []
        if red: reds.append(f"{name}, {when}, {hz} pictures a second: {' and '.join({'late': 'more late pictures', 'way': 'a longer way to the picture'}[it] for it in red)}")
        rows.append(f"| {name} | {when} | {hz} | {' | '.join(both)} |" + (" **worse** |" if red else " |" if len(all_) > 1 else ""))
    head = "| | | screen |" + "".join(f" {it}: pictures, late | longest, ms | from the hand to the picture, ms: middle, longest |" for it in names) + (" |" if len(all_) > 1 else "")
    return "\n".join([head, "|" + "---|" * (head.count("|") - 1), *rows]), reds


def held(programs, names, room):
    runs = [start(it, room, "what_nova_holds_after_it", "NOVA_HOLDS", {}) for it in programs]
    all_ = [ends(run) for run in runs]
    rows = [f"| {them[0]['moment']} | " + " | ".join(f"{it['once']:.0f}, {it['thirty']:.0f}" for it in them) + " |" for them in zip(*all_)]
    head = "| In memory, MB |" + "".join(f" {it}: after it, after thirty times |" for it in names)
    return "\n".join([head, "|" + "---|" * (head.count("|") - 1), *rows])


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("commit", nargs="?")
    ask.add_argument("--rounds", type=int, default=3)
    ask.add_argument("--release", action="store_true")
    ask.add_argument("--same", type=int, default=0)
    ask.add_argument("--back", type=float, default=0.0)
    ask.add_argument("--out", type=pathlib.Path)
    ask = ask.parse_args()
    target = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "window/target"))
    room = pathlib.Path(tempfile.mkdtemp(prefix="feel-"))
    out = ask.out or room
    out.mkdir(parents=True, exist_ok=True)
    try:
        programs, names = [], []
        if ask.commit: programs.append(before(ask.commit, ask.release, target, room)); names.append("before")
        programs.append(keep(build(ROOT, ask.release, target), room / "this")); names.append("now")
        if ask.same: programs, names = [programs[-1]] * 2, ["it", "it again"]
        if ask.back and len(programs) == 1: programs, names = programs * 2, ["it", "held back"]
        print(f"built after {time.monotonic() - BEGUN:.0f} s", flush=True)
        mores = [{}] * (len(programs) - 1) + [{"NOVA_FEEL_BACK": str(ask.back)}]
        all_ = turns(programs, ask.same or ask.rounds, room, mores)
        said, reds = table(all_, names)
        if ask.same:
            # As if each few rounds in a row had been a job of their own.
            jobs = [n for n in range(0, ask.same - ask.rounds + 1, ask.rounds)]
            wrong = [table([runs[n:n + ask.rounds] for runs in order], names)[1] for n in jobs for order in (all_, all_[::-1])]
            print(f"\nOf {len(wrong)} jobs with {ask.rounds} rounds, one version against itself, {sum(map(bool, wrong))} would have been red: {[it for it in wrong if it]}")
            reds = []
        else: said += "\n\n" + held(programs, names, room)
        ends_ = "Nothing got worse." if not reds else "Worse:\n" + "\n".join(f"- {it}" for it in reds)
        if len(programs) > 1 and not ask.same: said += "\n\n" + ends_
        print(f"\nHOW IT FEELS\n\n{said}\n\nafter {time.monotonic() - BEGUN:.0f} s", flush=True)
        (out / "how-it-feels.md").write_text(said + "\n", encoding="utf-8")
        (out / "all.json").write_text(json.dumps([[list(run.values()) for run in runs] for runs in all_]))
        return 1 if reds else 0
    finally:
        shutil.rmtree(room, ignore_errors=True)


if __name__ == "__main__": sys.exit(main())
