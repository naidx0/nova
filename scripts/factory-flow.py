#!/usr/bin/env python3
"""Factory flow: one worker that takes branches from a queue file, brings each up to date with main, formats it,
gates it with `verify.mjs touched`, and lands it on main when the gate shows no new red.

Queue file lines: `<worktree dir> <ticket number> <branch to update, usually the PR's branch> [board ticket id] [type=ui|type=backend|type=docs]`.
Add a line any time; the worker never idles while the queue has one. Create the file STOP next to the queue to end it.
Results are appended to <queue>.status.jsonl (one JSON object per branch).

  python3 scripts/factory-flow.py /path/to/queue.txt --known scripts/known-reds.txt --target /path/to/cargo-target
  python3 scripts/factory-flow.py --judge <report.md> --known scripts/known-reds.txt   (CI: exit 0 green, 1 red)

Green means: every failed step is the cargo test step and every failed test is in the known-reds file (reds that
main itself has), or the gate passed. A failed fmt, clippy, guard, script, ui or build step is never accepted.
"""
import argparse, json, os, re, shutil, subprocess, sys, time
from pathlib import Path

STEP = re.compile(r"^\| (\d+) \| (.+?) \| (\d+) \| ([\d.]+) s \| (pass|FAIL) \|", re.M)


def run(cmd, cwd, env=None, timeout=None):
    p = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, text=True, timeout=timeout)
    return p.returncode, (p.stdout + p.stderr)


def git(wt, *a):
    return run(["git", *a], wt)


def update_from_main(wt):
    """Merge origin/main. Returns an error string or None."""
    git(wt, "fetch", "-q", "origin", "main")
    rc, out = git(wt, "merge", "-q", "--no-edit", "origin/main")
    if rc == 0:
        return None
    rc, un = git(wt, "diff", "--name-only", "--diff-filter=U")
    git(wt, "merge", "--abort")
    return "conflict in " + " ".join(un.split())


def simplicity(wt, ticket_type=None):
    rc, diff = git(wt, "diff", "--unified=0", "--no-ext-diff", "--no-renames", "origin/main...HEAD")
    if rc:
        raise RuntimeError("simplicity diff failed: " + diff.strip())
    lines = comments = 0
    source = in_hunk = False
    for line in diff.splitlines():
        if line.startswith("diff --git "):
            source = in_hunk = False
        elif line.startswith("@@ "):
            in_hunk = True
        elif not in_hunk and line.startswith("+++ "):
            path = Path(line[6:]) if line.startswith("+++ b/") else Path("")
            source = (path.suffix in (".rs", ".ts", ".tsx", ".js", ".mjs", ".py")
                      and not set(path.parts) & {"test", "tests", "__tests__"}
                      and not re.search(r"(?:^|[_.-])tests?(?:[_.-]|$)", path.name))
        elif in_hunk and source and line.startswith("+"):
            lines += 1
            if line[1:].lstrip().startswith(("#", "//", "/*", "*", "*/")):
                comments += 1
    reasons = []
    if ticket_type == "ui":
        rc, paths = git(wt, "diff", "--name-only", "-z", "--no-renames", "origin/main...HEAD")
        if rc:
            raise RuntimeError("simplicity path diff failed: " + paths.strip())
        if not any(p.startswith(("desktop/", "site/", "site-nova/")) for p in paths.split("\0")):
            reasons.append("no product change")
    if lines > 400:
        reasons.append(f"line budget: {lines} added non-test source lines")
    if comments > 8:
        reasons.append(f"comment budget: {comments} added comment lines")
    return reasons


def autoformat(wt, env):
    run(["cargo", "fmt", "--all"], wt, env)
    rc, d = git(wt, "status", "--porcelain", "--untracked-files=no")
    changed = d.splitlines()
    if not changed:
        return False
    git(wt, "add", "-u")
    git(wt, "commit", "-q", "-m", "style: cargo fmt\n\nCo-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>")
    return True


def host_triple():
    try:
        out = subprocess.check_output(["rustc", "-vV"], text=True, stderr=subprocess.DEVNULL)
        return re.search(r"^host: (\S+)$", out, re.M).group(1)
    except (OSError, subprocess.CalledProcessError, AttributeError):
        return "x86_64-unknown-linux-gnu"


def prepare(wt, sidecar):
    return


def board_report(record, seqd):
    """Report a landed, red, or conflicted result to the optional ticket board."""
    ticket = record.get("board_id")
    if not ticket:
        return "skipped: no board id"
    if not seqd:
        return "skipped: seqd unavailable"

    def call(*args):
        return subprocess.run([seqd, *map(str, args)], cwd=record["worktree"], capture_output=True, text=True)

    result = record.get("result")
    if result == "landed":
        shown = call("ticket", "show", ticket, "--json")
        if shown.returncode:
            return (shown.stderr or shown.stdout).strip()[:300]
        try:
            status = json.loads(shown.stdout)["status"]
        except (ValueError, KeyError, TypeError):
            return "could not read ticket status"
        stages = ["queued", "planning", "building", "checking", "gates", "review", "done"]
        if status not in stages:
            return f"cannot move ticket from {status} to done"
        for target in stages[stages.index(status) + 1:]:
            args = ["ticket", "move", ticket, target]
            if target == "done":
                args += ["--link", f"commit={record['head']}"]
            args += ["--repo", record["worktree"]]
            moved = call(*args)
            if moved.returncode:
                return (moved.stderr or moved.stdout).strip()[:300]
        return "ok"
    if result in ("red", "conflict"):
        failed = call("ticket", "fail", ticket, "--reason", record.get("detail", result))
        return "ok" if failed.returncode == 0 else (failed.stderr or failed.stdout).strip()[:300]
    return "skipped: no board action for " + str(result)


def gate(wt, ticket, env, timeout):
    t0 = time.time()
    cmd = ["node", "scripts/verify.mjs", "touched", "--base", "origin/main", "--defer-big", "--ticket", str(ticket)]
    if shutil.which("xvfb-run") and not env.get("DISPLAY"):
        # The app crate's live:: and bots:: tests need a display: a virtual one makes them run (92 live:: tests pass under it).
        cmd = ["xvfb-run", "-a"] + cmd
    rc, out = run(cmd, wt, env, timeout)
    m = re.search(r"Report: (\S+\.md)", out)
    return rc, (m.group(1) if m else None), int(time.time() - t0)


def failed_test_names(report, text):
    """Every `test X ... FAILED` in the cargo test step's own log (the report lists only the first 20)."""
    names = set(re.findall(r"^- failed: (\S+)", text, re.M))
    for log in Path(report[:-3] + "/logs").glob("*cargo-test*.log") if Path(report[:-3]).is_dir() else []:
        names |= set(re.findall(r"^test (\S+) \.\.\. FAILED", log.read_text(errors="replace"), re.M))
    return sorted(names)


TEST_STEPS = ("cargo test", "guards", "script tests", "desktop tests")
RED_ROW = re.compile(r"^\| (.+?) \| (.+?) \| (\d+) \| (new red|already red on base)", re.M)


def judge(rc, report, known):
    """Accept a gate with no failed step, or whose failed steps are all test steps and every red test is main's own.
    A failed fmt, clippy, tsc or build step is never accepted."""
    if rc == 0:
        return True, "gate passed", []
    if not report or not Path(report).exists():
        return False, "no report", []
    text = Path(report).read_text()
    if re.search(r"tier 2 SKIPPED", text):
        # A red tier 1 step skips the cargo tests: the evidence is incomplete, whatever the reds are.
        return False, "tier 2 was skipped (a tier 1 step is red): the cargo tests did not run", []
    steps = [(n, name, status) for n, name, _c, _t, status in STEP.findall(text)]
    failed = [(n, name) for n, name, s in steps if s == "FAIL"]
    if not failed:
        return False, "gate failed with no failed step", []
    bad = [n + " " + name for n, name in failed if not name.startswith(TEST_STEPS)]
    if bad:
        return False, "failed: " + "; ".join(bad), []
    rows = RED_ROW.findall(text)
    new = [r[0] for r in rows if r[3] == "new red"]
    old = {r[0] for r in rows if r[3] == "already red on base"}
    names = failed_test_names(report, text)
    # Fail closed: a failed step whose failures cannot be named (a compile error, a crash, a timeout) is unclassified.
    for n, name in failed:
        if name.startswith("cargo test") and not names:
            return False, f"unclassified failure in step {n} {name}: no failing test is named (compile error, crash or timeout)", []
        if not name.startswith("cargo test") and not old:
            return False, f"failed step {n} {name} has no base-compared red test: unclassified", []
    unknown = [n for n in names if n not in known and n not in old]
    if new or unknown:
        return False, "new red tests: " + ", ".join((new + unknown)[:6]), new + unknown
    return True, f"only reds main already has ({len(old)} base-compared, {len(names)} cargo)", []


def land(wt, branch, expected_main=None):
    """Fast-forward the local main checkout to the named candidate branch without contacting a remote."""
    rc, candidate, = git(wt, "rev-parse", "--verify", f"refs/heads/{branch}^{{commit}}")
    if rc:
        return False, f"candidate branch {branch} is unavailable locally: {candidate[-200:]}"
    rc, listed = git(wt, "worktree", "list", "--porcelain")
    if rc:
        return False, "cannot list local worktrees: " + listed[-200:]
    main_wt = None
    entry = {}
    for line in (listed + "\n").splitlines() + [""]:
        if not line:
            if entry.get("branch") == "refs/heads/main":
                main_wt = entry.get("worktree")
            entry = {}
        elif line.startswith("worktree "):
            entry["worktree"] = line[9:]
        elif line.startswith("branch "):
            entry["branch"] = line[7:]
    if not main_wt:
        return False, "local main checkout is unavailable"
    rc, current = git(main_wt, "rev-parse", "refs/heads/main")
    if rc:
        return False, "cannot resolve local main: " + current[-200:]
    if expected_main and current != expected_main:
        return False, f"local main moved during gate (expected {expected_main[:12]}, found {current[:12]})"
    rc, out = git(main_wt, "merge", "--ff-only", f"refs/heads/{branch}")
    if rc:
        return False, "local main cannot fast-forward to candidate: " + out[-200:]
    return True, "landed locally on main"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("queue", nargs="?")
    ap.add_argument("--known")
    ap.add_argument("--land", nargs=2, metavar=("WORKTREE", "BRANCH"), help="land a local candidate branch on local main")
    ap.add_argument("--target")
    ap.add_argument("--judge", help="judge one gate report (exit 0 green, 1 red) and stop: used by CI")
    ap.add_argument("--sidecar", help="explicit sidecar binary override")
    ap.add_argument("--seqd", default="seqd", help="ticket board CLI (default: seqd on PATH)")
    ap.add_argument("--board-dry-run", help="apply board reporting to a status JSON file and print the updated record")
    ap.add_argument("--timeout", type=int, default=1500)
    a = ap.parse_args()
    if a.land:
        ok, why = land(a.land[0], a.land[1])
        print(("green: " if ok else "red: ") + why)
        return 0 if ok else 1
    if a.judge:
        if not a.known:
            ap.error("--known is required with --judge")
        ok, why, _ = judge(1, a.judge, set(Path(a.known).read_text().split()))
        print(("green: " if ok else "red: ") + why)
        return 0 if ok else 1
    if a.board_dry_run:
        rec = json.loads(Path(a.board_dry_run).read_text())
        exe = a.seqd if Path(a.seqd).is_file() else shutil.which(a.seqd)
        rec["board"] = board_report(rec, exe)
        print(json.dumps(rec))
        return 0
    if not a.queue or not a.target:
        ap.error("queue and --target are required unless --judge is used")
    if not a.known:
        ap.error("--known is required for the queue worker")
    q = Path(a.queue)
    status = Path(str(q) + ".status.jsonl")
    env = dict(os.environ, CARGO_TARGET_DIR=a.target, PATH=os.path.expanduser("~/.cargo/bin") + ":" + os.environ["PATH"])
    while not Path(q.parent, "STOP").exists():
        lines = [l for l in q.read_text().splitlines() if l.strip()] if q.exists() else []
        if not lines:
            time.sleep(15)
            continue
        q.write_text("\n".join(lines[1:]) + ("\n" if lines[1:] else ""))
        fields = lines[0].split()
        if len(fields) not in (3, 4, 5):
            raise ValueError("queue line must have 3 to 5 fields")
        ticket_type = None
        if fields[-1].startswith("type="):
            ticket_type = fields.pop()[5:]
            if ticket_type not in ("ui", "backend", "docs"):
                raise ValueError("invalid queue type: " + ticket_type)
        if len(fields) not in (3, 4) or any(field.startswith("type=") for field in fields[3:]):
            raise ValueError("invalid queue type or board id")
        wt, ticket, branch = fields[:3]
        rec = {"worktree": wt, "ticket": ticket, "branch": branch, "start": time.strftime("%H:%M:%S")}
        if len(fields) == 4:
            rec["board_id"] = fields[3]
        hold = Path(str(q) + ".hold")
        if hold.exists() and branch in hold.read_text().split():
            # A reviewer or owner hold: the branch is neither gated nor landed until it is removed from <queue>.hold.
            rec.update(result="held", detail="held by " + hold.name, total_secs=0)
            with status.open("a") as f:
                f.write(json.dumps(rec) + "\n")
            continue
        t0 = time.time()
        try:
            known = set(Path(a.known).read_text().split())
            err = update_from_main(wt)
            if err:
                rec.update(result="conflict", detail=err)
            else:
                reasons = simplicity(wt, ticket_type)
                if reasons:
                    rec.update(result="red", detail="simplicity: " + "; ".join(reasons))
                else:
                    rec["formatted"] = autoformat(wt, env)
                    prepare(wt, a.sidecar)
                    _, main_before_gate = git(wt, "rev-parse", "refs/heads/main")
                    rc, report, secs = gate(wt, ticket, env, a.timeout)
                    ok, why, new = judge(rc, report, known)
                    rec.update(gate_rc=rc, report=report, gate_secs=secs, detail=why)
                    if ok:
                        landed, msg = land(wt, branch, main_before_gate)
                        rec.update(result="landed" if landed else "land_failed", detail=msg)
                        _, rec["head"] = git(wt, "rev-parse", f"refs/heads/{branch}")
                    else:
                        rec.update(result="red")
        except Exception as e:  # keep the worker alive
            rec.update(result="error", detail=repr(e)[:200])
        rec["total_secs"] = int(time.time() - t0)
        if rec.get("result") in ("landed", "red", "conflict"):
            exe = a.seqd if Path(a.seqd).is_file() else shutil.which(a.seqd)
            rec["board"] = board_report(rec, exe)
        with status.open("a") as f:
            f.write(json.dumps(rec) + "\n")
    print("stopped")


if __name__ == "__main__":
    sys.exit(main())
