"""How often Nova starts git in a project, how long that takes, and whether it still says the same.

    python window/tests/starts_git.py <a commit before> [another] [--rounds 20] [--storms 4] [--only no]

It builds two small programs (`crates/nova-changes/examples`) for each of these commits and for this one, always from the source that
lies here, and runs them by turns: `starts` counts and measures what a turn and a look cost in five kinds of folders, `rows` prints
all that a person is told about folders of every odd kind. Two computers are never compared, and neither are two runs. It is red when
one of them says another word than this one. `--only`: the kinds of folders whose name begins so are measured and no others, for more
rounds in the same time. Nothing of a person's git is read. Runs on Windows, a Mac and Linux.
"""
import argparse, collections, os, pathlib, shutil, statistics, subprocess, sys, tempfile, time

ROOT = pathlib.Path(__file__).resolve().parents[2]
EXAMPLES = "crates/nova-changes/examples"


def run(*args, **more):
    return subprocess.run([str(it) for it in args], check=True, **more)


def built(commit, room):
    """The two programs of this commit, or of what lies here."""
    # A folder for each: in one for both, cargo takes what the other built last for its own, for that is newer than the files here.
    at, target = ROOT, ROOT / "target/starts-git" / (commit or "here")[:8]
    if commit:
        at = room / f"at-{commit[:8]}"
        if subprocess.run(["git", "cat-file", "-e", f"{commit}^{{commit}}"], cwd=ROOT, capture_output=True).returncode:
            # Only a whole name can be fetched by itself.
            run("git", "fetch", "-q", *(["--depth=1", "origin", commit] if len(commit) == 40 else ["--unshallow", "origin"]), cwd=ROOT)
        run("git", "worktree", "add", "-q", "--detach", at, commit, cwd=ROOT)
        (at / EXAMPLES).mkdir(exist_ok=True)
        for name in ["starts.rs", "rows.rs"]: shutil.copy(ROOT / EXAMPLES / name, at / EXAMPLES / name)
    env = {**os.environ, "CARGO_TARGET_DIR": str(target)}
    run("cargo", "build", "--release", "--locked", "-p", "nova-changes", "--examples", cwd=at, env=env)
    to = room / f"exe-{commit[:8] if commit else 'here'}"
    to.mkdir()
    end = ".exe" if os.name == "nt" else ""
    for name in ["starts", "rows"]: shutil.copy(target / f"release/examples/{name}{end}", to / f"{name}{end}")
    if commit: run("git", "worktree", "remove", "--force", at, cwd=ROOT)
    return to


def as_a_person_has_it():
    """On Windows the path of a person has a small program that starts git itself. GitHub's own shell has git itself there."""
    top = next((it for it in pathlib.Path(shutil.which("git")).parents if (it / "cmd/git.exe").is_file()), None)
    if os.name != "nt" or not top: return dict(os.environ)
    path = [it for it in os.environ["PATH"].split(os.pathsep) if it and not pathlib.Path(it).is_relative_to(top)]
    said = {name: it for name, it in os.environ.items() if name.upper() not in ("PATH", "MSYSTEM", "EXEPATH", "PLINK_PROTOCOL")}
    return {**said, "PATH": os.pathsep.join([str(top / "cmd"), *path])}


def said(exe, *args):
    return run(exe, *args, stdout=subprocess.PIPE, env=as_a_person_has_it()).stdout


def lines(out):
    return [it.split("\t") for it in out.decode().splitlines()]


def table(title, names, rows):
    print(f"\n**{title}**\n\n| | {' | '.join(names)} |\n|---|{'---:|' * len(names)}")
    for what, all in rows: print(f"| {what} | {' | '.join(all)} |")
    sys.stdout.flush()


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("commits", nargs="+")
    ask.add_argument("--rounds", type=int, default=20)
    ask.add_argument("--storms", type=int, default=4)
    ask.add_argument("--only", default="")
    ask.add_argument("--rests", action="store_true", help="two seconds pass after a project was opened, as with a person")
    ask.add_argument("--where", action="store_true", help="when each git of each step began and ended, and nothing else")
    ask = ask.parse_args()
    room = pathlib.Path(tempfile.mkdtemp())
    names = [it[:8] for it in ask.commits] + ["here"]
    exes = [built(it, room) for it in [*ask.commits, None]]
    if len({next(it.glob("starts*")).read_bytes() for it in exes}) < len(exes): sys.exit("Two of these are one and the same program. That would say that nothing is gained.")
    there = shutil.which("git", path=as_a_person_has_it()["PATH"])
    print(run(there, "--version", capture_output=True, text=True).stdout.strip(), "|", there, "|", sys.platform, "|", os.cpu_count(), "processors")

    if ask.where:
        began, all = time.time(), [collections.defaultdict(lambda: ([], [], "", "")) for _ in exes]
        for n in range(ask.rounds):
            for at in sorted(range(len(exes)), reverse=n % 2 == 1):
                for place, what, _, name, start, end, parts, words in lines(said(exes[at] / "starts", "where", "1", ask.only, *(["rests"] if ask.rests else []))):
                    it = all[at][what, name]; it[0].append(float(start)); it[1].append(float(end)); all[at][what, name] = (it[0], it[1], parts, words)
        for name, its in zip(names, all):
            print(f"\n**{name}**, the median of {ask.rounds} rounds, ms after the begin of the step\n\n| | git | began | ended | took | |\n|---|---|---:|---:|---:|---|")
            for (what, which), (starts, ends, parts, words) in its.items():
                print(f"| {what} | {which} | {statistics.median(starts):.1f} | {statistics.median(ends):.1f} | {statistics.median(b - a for a, b in zip(starts, ends)):.1f} | {parts[:400]} {words[-120:] if which != 'all of it' else ''} |")
        sys.exit()

    counts = [{(place, what): (int(n) + int(own), words) for place, what, n, own, words in lines(said(exe / "starts", "count"))} for exe in exes]
    keys = list(counts[-1])
    table("Starts of git", names, [(f"{place}: {what}", [str(all[place, what][0]) for all in counts]) for place, what in keys])
    print("\nWhich ones, here:\n")
    for place, what in keys[: len(keys) // 5]: print(f"- {what}: {counts[-1][place, what][1]}")
    sys.stdout.flush()

    # The same twice first: what one version says otherwise in two runs is chance, and proves nothing about another.
    words = [said(exe / "rows", str(ask.storms)) for exe in [exes[0], *exes]]
    print(f"\n{len(words[-1])} bytes of answers. {names[0]} says the same twice: {words[0] == words[1]}")
    other = False
    for name, its in zip(names[:-1], words[1:-1]):
        same = its == words[-1]
        other |= not same
        print(f"{name} and here say the same: {same}")
        if not same:
            pairs = zip(its.splitlines(), words[-1].splitlines())
            for n, (a, b) in enumerate(pairs):
                if a != b: print(f"  line {n}: {a[:300]!r}\n       here: {b[:300]!r}"); break
    sys.stdout.flush()

    began, times = time.time(), [collections.defaultdict(list) for _ in exes]
    for n in range(ask.rounds):
        # Who begins changes.
        for at in sorted(range(len(exes)), reverse=n % 2 == 1):
            for place, what, _, ms in lines(said(exes[at] / "starts", "time", "1", ask.only, *(["rests"] if ask.rests else []))): times[at][place, what].append(float(ms))
    keys = list(times[-1])
    middle = lambda all: (statistics.median(all), *statistics.quantiles(all, n=4)[::2]) if ask.only else (statistics.median(all),)
    row = lambda key: ["{:.0f} ({:.0f} to {:.0f})".format(*it) if len(it) > 1 else f"{it[0]:.0f}" for it in (middle(all[key]) for all in times)]
    table(f"Milliseconds, the median of {ask.rounds} rounds by turns ({time.time() - began:.0f} s)", names, [(f"{place}: {what}", row((place, what))) for place, what in keys])
    shutil.rmtree(room, ignore_errors=True)
    sys.exit(other)


if __name__ == "__main__":
    main()
