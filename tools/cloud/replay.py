"""For one proof: before-push.py on commits of the past, one after the other in one folder, as in a container that is warm."""
import contextlib, importlib.util, io, json, os, subprocess, sys, time
part, of = int(sys.argv[1]), int(sys.argv[2])
tool = os.path.abspath("tool")
cases = json.load(open(f"{tool}/tools/cloud/replay.json"))
mine = cases[len(cases) * part // of:len(cases) * (part + 1) // of]
os.makedirs("replay-out", exist_ok=True)
out = os.path.abspath("replay-out")
subprocess.run(["git", "-C", tool, "fetch", "-q", "origin", *sorted({c[k] for c in mine for k in ("commit", "base")})], check=True)
subprocess.run(["git", "clone", "-q", "--shared", "--no-checkout", tool, "past"], check=True)
past = os.path.abspath("past")
spec = importlib.util.spec_from_file_location("bp", f"{tool}/.claude/skills/verify/tools/before-push.py")
bp = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bp)
bp.ROOT = past
os.chdir(past)
def go(case, warm):
    subprocess.run(["git", "checkout", "-q", "--force", "--detach", case["commit"]], check=True)
    bp.left_out.clear(); bp.START = time.time(); said = io.StringIO(); refused = ""
    try:
        with contextlib.redirect_stdout(said):
            change = bp.Change(case["commit"], case["base"])
            bp.quick(change)
            if change.builds():
                bp.the_types(change)
                bp.the_tests(change)
    except bp.Red as why: refused = str(why)
    one = {**case, "warm": warm, "seconds": round(time.time() - bp.START), "refused": refused, "left_out": list(bp.left_out), "said": said.getvalue()}
    print(json.dumps(one)[:3000], flush=True)
    return one
# The first is only to be warm.
go({**cases[-1], "commit": mine[0]["base"], "base": mine[0]["base"] + "~1"}, False)
with open(f"{out}/replay-{part}.jsonl", "w") as file:
    for case in mine: file.write(json.dumps(go(case, True)) + "\n"); file.flush()
