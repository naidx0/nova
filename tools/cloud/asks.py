"""The "Issue:", "Times:" and "Test:" lines of a commit message, as the jobs of cloud.yml. What it does not know stops the run."""
import json, re, sys

ON = {"mac": "macos-15", "windows": "windows-2025", "linux": "ubuntu-24.04"}
NO_LINUX = "--exclude nova-windows --exclude nova-pages --exclude nova-chrome --lib --bins --tests"
# These ask what git, the shell and the way to open a program do on a Mac.
NOT_ON_LINUX = "to_see_what_goes_out_starts_no_program_that_the_folder_names|taking_it_off_leaves_the_work|a_killed_engine_leaves_no_shell_and_nothing_that_it_started|a_command_of_nova_is_never_mixed_with_what_a_person_types"


def jobs(text):
    out = []
    # So often each test runs, one after the other: to see whether it is steady.
    times = re.findall(r"^Times:\s*(.*?)\s*$", text, re.M)
    if times and not (len(times) == 1 and re.fullmatch(r"[1-9]\d?", times[0])):
        sys.exit(f"not a number of times, 1 to 99: {', '.join(times)}")
    for line in re.findall(r"^Test:\s*(\S.*?)\s*$", text, re.M):
        on, part, only = (line.split(":", 2) + ["", ""])[:3]
        if on not in ON or part not in ("engine", "window") or (on, part) == ("linux", "window") or re.search(r"['\"`$\\\\]", only):
            sys.exit(f"not a test that can run: {line}")
        what = "--workspace" if part == "engine" else ""
        if (on, part) == ("linux", "engine"):
            what += " " + NO_LINUX
            only = f"({only or 'all()'}) - test(/({NOT_ON_LINUX})$/)"
        if times:
            what += f" --stress-count {times[0]}"
        out.append({"name": f"{on} {part} {len(out) + 1}", "on": ON[on], "at": "." if part == "engine" else "window", "what": what, "only": only or "all()"})
    return out


if __name__ == "__main__":
    said = sys.stdin.read()
    issue = re.search(r"^Issue:\s*#?(\d+)\s*$", said, re.M)
    print("jobs=" + json.dumps(jobs(said)))
    print("issue=" + (issue[1] if issue else ""))
