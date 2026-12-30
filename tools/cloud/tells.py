"""The comment of cloud.yml: how each job ended, with every red by name and the first lines of why."""
import collections, json, os, pathlib, re

run = f"https://github.com/{os.environ['GITHUB_REPOSITORY']}/actions/runs/{os.environ['GITHUB_RUN_ID']}"
print(f"TESTS: `{os.environ['GITHUB_SHA'][:9]}` on `{os.environ['GITHUB_REF_NAME']}`: **{os.environ['RESULT']}**. [Run]({run})\n")
for n, job in enumerate(json.loads(os.environ["JOBS"])):
    log = pathlib.Path(f"logs/log-{n}/log.txt")
    if not log.exists():
        # With one artifact alone the folder is not named after it.
        log = pathlib.Path("logs/log.txt")
    text = log.read_text(errors="replace") if log.exists() else ""
    if job["what"] == "start":
        said = re.search(r"^(?:middle, ms from|One hour in which) .*?(?=^marks in the profile|\Z)", text, re.M | re.S)
        print(f"- {job['name']} `{job['only']}`\n\n```\n{(said[0] if said else text[-1500:]).strip()[:6000]}\n```")
        continue
    total = re.findall(r"Summary \[.*", text)
    print(f"- {job['name']} `{job['only'][:200]}`: {total[-1] if total else 'no test ran'}")
    # Each red stands there twice: as it happened, and again below the summary.
    text = text.rsplit("Summary [", 1)[0]
    reds = collections.Counter(re.findall(r"^\s+(?:FAIL|TIMEOUT|SIG\w+|ABORT)(?: \+ LEAK)? \[.*?\] +(?:\[.*?\] +)?(?:\(.*?\) +)?(.*?)\r?$", text, re.M))
    for name, times in sorted(reds.items())[:40]:
        print(f"  - `{name}`" + (f": {times} times" if times > 1 else ""))
    why = re.findall(r"^(?:error(?:\[E\d+\])?: .*|.*panicked at .*\n.*)$", text, re.M)[:8]
    if why:
        print("\n```\n" + "\n".join(it.strip()[:400] for it in why).replace("```", "'''") + "\n```")
