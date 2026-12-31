"""The "Issue:", "Times:", "Test:" and "Look:" lines of a commit message, as the jobs of cloud.yml. What it does not know stops the run.

`Look: windows:window:test(name)` runs these with a folder for the pictures that they make, also those that only run when they are asked
for, and keeps the folder with the run.
`Test: windows:start:<commit> [words of window/tests/starts.py]` builds that commit and this one and measures how they start, by turns
in one job. `<commit>..<commit>` measures the second one instead of this. Without a commit it is this one alone.
A part without a filter is cut in pieces, a machine for each, and a red one gets one more try there: "came and went" in the comment.
`Test: windows:engine:all()` is the same in one job. `Test: linux:engine:none()` only builds.
A commit with `Land: <branch>` (land.py) is tested on that branch alone, and not again on the base that it becomes.
`Test: windows:start:--git <commit>` counts and measures how often both start git, see window/tests/starts_git.py.
`Test: windows:kit:test(name)` runs the tests of `window/vendor/stencil-gfx`."""
import json, os, re, sys

ON = {"mac": "macos-15", "windows": "windows-2025", "linux": "ubuntu-24.04"}
CUT = {("windows", "engine"): 4, ("windows", "window"): 4, ("linux", "engine"): 2, ("linux", "window"): 2}
NO_LINUX = "--exclude nova-windows --exclude nova-pages --exclude nova-chrome --lib --bins --tests"
# These ask what git, the shell and the way to open a program do on a Mac.
NOT_ON_LINUX = "to_see_what_goes_out_starts_no_program_that_the_folder_names|a_killed_engine_leaves_no_shell_and_nothing_that_it_started|a_command_of_nova_is_never_mixed_with_what_a_person_types"

# The engine does not say on Linux how busy its computer is, and the kit makes letters there as high as whole dots.
WINDOW_NOT_ON_LINUX = "a_window_that_is_made_small_asks_no_other_computer_how_busy_it_is|another_computer_is_silent_when_the_line_shows_none_of_its_numbers|another_computer_says_how_busy_it_is_at_most_every_two_seconds_and_nothing_to_a_hidden_window|the_activity_of_another_computer_names_no_other_program|letters_are_as_large_as_their_size_at_every_scale"


def jobs(text):
    out = []
    # So often each test runs, one after the other: to see whether it is steady.
    times = re.findall(r"^Times:\s*(.*?)\s*$", text, re.M)
    if times and not (len(times) == 1 and re.fullmatch(r"[1-9]\d?", times[0])):
        sys.exit(f"not a number of times, 1 to 99: {', '.join(times)}")
    for kind, line in re.findall(r"^(Test|Look):\s*(\S.*?)\s*$", text, re.M):
        on, part, only = (line.split(":", 2) + ["", ""])[:3]
        look = kind == "Look"
        if look and not (part in ("window", "engine") and only):
            sys.exit(f"not something to look at: {line}")
        if (on, part) == ("windows", "start"):
            if not re.fullmatch(r"([0-9a-f]{7,40}(\.\.[0-9a-f]{7,40})?)?( ?--?[a-z]+( [\w,-]+)?)*", only):
                sys.exit(f"not a start that can be measured: {line}")
            out.append({"name": f"{on} {part} {len(out) + 1}", "on": ON[on], "at": "window", "what": "start", "only": only})
            continue
        if on not in ON or part not in ("engine", "window", "kit") or on == "linux" and part == "kit" or re.search(r"['\"`$\\\\]", only):
            sys.exit(f"not a test that can run: {line}")
        n = 1 if only or look or times else CUT.get((on, part), 1)
        cuts = [f"--partition slice:{k}/{n} --retries 1" for k in range(1, n + 1)] if n > 1 else ["--no-tests pass" if only == "none()" else ""]
        what = "--workspace" if part == "engine" else ""
        if (on, part) == ("linux", "engine"):
            what += " " + NO_LINUX
        if on == "linux":
            only = f"({only or 'all()'}) - test(/({NOT_ON_LINUX if part == 'engine' else WINDOW_NOT_ON_LINUX})$/)"
        if part == "kit": what = "--lib --features custom-gpu"
        if times:
            what += f" --stress-count {times[0]}"
        at = {"engine": ".", "window": "window", "kit": "window/vendor/stencil-gfx"}[part]
        for cut in cuts:
            out.append({"name": f"{on} {part} {len(out) + 1}", "on": ON[on], "at": at, "what": what, "only": only or "all()", "look": look, "cut": cut})
    return out


if __name__ == "__main__":
    said = sys.stdin.read()
    issue = re.search(r"^Issue:\s*#?(\d+)\s*$", said, re.M)
    land = re.search(r"^Land:\s*(\S+)\s*$", said, re.M)
    elsewhere = land and land[1] != os.environ.get("GITHUB_REF_NAME", land[1])
    print("jobs=" + json.dumps([] if elsewhere else jobs(said)))
    print("issue=" + (issue[1] if issue else ""))
