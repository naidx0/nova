#!/usr/bin/env python3
"""What the time of Nova's engine goes into while six agents work, by cause. Linux, with `perf`.

    tools/works.py <nova-host> [--seconds 60] [--agents 6] [--perf perf]

Build that program with names in it, and the one that plays the agents:

    CARGO_PROFILE_RELEASE_STRIP=none CARGO_PROFILE_RELEASE_DEBUG=line-tables-only cargo build --release -p nova-host --bin nova-host
    cargo build --release -p nova-host --example works

Each moment that `perf` saw counts for the first cause that stands in its calls, from the outside to the inside.
"""
import argparse, collections, os, pathlib, re, subprocess, sys, tempfile, time

ROOT = pathlib.Path(__file__).resolve().parents[1]
# What it is, and how the names of its calls look. A name in them has its length before it: `9sees_jobs`.
CAUSES = [
    ("all programs of the computer", r"9sees_jobs|4runs6system5procs"),
    ("changes in files, and git", r"9nova_host7changes|12nova_changes|6branch"),
    ("words into the big file", r"10save_words"),
    ("usage, plans and logs", r"9nova_host4logs|5plans"),
    ("a line is read and taken apart", r"7process4read"),
    ("the driver of the agent", r"10speak_with"),
    ("a step of an agent, into the store", r"6Worker4call|6Worker5works"),
    ("words, into the talk", r"6Worker4grow|4Host4grow|5Store4grow"),
    ("all else of the session's own loop", r"6Worker4work|11runs_worker"),
    ("telling the windows", r"9nova_host(5serve|5first|6listen)"),
    ("all else of the engine", r"\d+nova_"),
]


def samples(said):
    """The calls of each moment, innermost first."""
    calls = []
    for line in said:
        if line[:1] in " \t" and line.strip():
            calls.append(line.split(None, 1)[1].strip())
        elif calls:
            yield calls
            calls = []
    if calls:
        yield calls


def main():
    ask = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ask.add_argument("engine", type=pathlib.Path)
    ask.add_argument("--seconds", type=int, default=60)
    ask.add_argument("--agents", type=int, default=6)
    ask.add_argument("--perf", default="perf")
    args = ask.parse_args()
    with tempfile.TemporaryDirectory() as room:
        begins, data = pathlib.Path(room, "begins"), pathlib.Path(room, "data")
        plays = [ROOT / "target/release/examples/works", str(args.seconds), str(args.agents), args.engine.resolve()]
        works = subprocess.Popen(plays, env={**os.environ, "WORKS_BEGINS": str(begins)})
        while not begins.exists() or not begins.read_text():
            if works.poll() is not None:
                sys.exit("the agents did not begin")
            time.sleep(0.2)
        record = [args.perf, "record", "-q", "-e", "cpu-clock", "-F", "1999", "--call-graph", "dwarf,32768", "-p", begins.read_text(), "-o", data]
        subprocess.run([*record, "--", "sleep", str(max(args.seconds - 5, 1))], check=True, stdout=subprocess.DEVNULL)
        if works.wait():
            sys.exit("the agents ended with a fault")
        said = subprocess.run([args.perf, "script", "-i", data, "--no-inline", "-F", "comm,tid,time,ip,sym"], check=True, text=True, errors="replace", stdout=subprocess.PIPE, stderr=subprocess.DEVNULL).stdout
    count, all_ = collections.Counter(), 0
    for calls in samples(said.splitlines()):
        words, all_ = "\n".join(calls), all_ + 1
        count[next((what for what, how in CAUSES if re.search(how, words)), "woken by the system, and asleep again")] += 1
    if not all_:
        sys.exit("perf saw nothing")
    print(f"| Cause | Part of it, of {all_} moments |\n|---|---:|")
    for what, many in count.most_common():
        print(f"| {what} | {many / all_ * 100:.1f} % |")


if __name__ == "__main__":
    main()
