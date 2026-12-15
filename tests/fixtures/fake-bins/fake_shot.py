"""Shot mode for the fake CLIs: with FAKE_SHOT set, a fake answers the way an agent would instead of echoing its
prompt, so a screenshot of a run reads like real use (tests/fixtures/README.md says how to shoot with it).

A turn is one or two tool steps, then a short answer that fits what was asked. `ask` finds the person's own words in
the prompt Nova built around them; `turn` picks the steps and the answer. Nothing is read, run or written: the steps are
only announced. Each fake says them in its own CLI's wire shape, and reports a believable context size with the turn.
"""
import json, os, re

def pilot_receipt(prompt, provider):
    """Echo the actual selection. Outside shot mode expose the prompt too, to test history and recall."""
    _, marker, raw = prompt.rpartition("\nPilot context: ")
    if not marker:
        return None
    try:
        picks, _ = json.JSONDecoder().raw_decode(raw)
        receipt = "\n".join(f"{p['label']} — {p['content'][:100].strip()}" for p in picks)
    except (ValueError, TypeError, KeyError):
        return None
    return f"Received by {provider}:\n{receipt}" + ("" if on() else f"\n{prompt}")


def on():
    return bool(os.environ.get("FAKE_SHOT"))

def context(default):
    """The tokens the session's context holds after a turn: FAKE_CONTEXT_TOKENS, else the fake's own believable size."""
    return int(os.environ.get("FAKE_CONTEXT_TOKENS", str(default)))

# The blocks Nova wraps a request in (crates/core/src/search.rs WRAPPING): its own words, never the person's.
_WRAPPING = (("<memory>\n", "</memory>\n"), ("<sequence>\n", "</sequence>\n"), ("<history>\n", "</history>\n"),
             ("<note>", " earlier messages omitted.</note>\n"), ("<handoff>\n", "</handoff>\n"))

def ask(prompt):
    """The person's own words in `prompt`: the wrapping blocks dropped, a delegated run's task, a group chat's last
    message (crates/core/src/groupchat.rs builds that prompt), and never the app rule's closing paragraph."""
    t = prompt
    for a, b in _WRAPPING:
        t = re.sub(re.escape(a) + ".*?" + re.escape(b), "", t, flags=re.S)
    # A context handoff (crates/core/src/context_handoff.rs) marks the person's message after the handed turns.
    m = re.search(r"<message>\n(.*)\n</message>", t, flags=re.S)
    if m: t = m.group(1)
    if "Conversation so far:\n" in t:
        head, _, convo = t.rpartition("Conversation so far:\n")
        convo = convo.split("When an emoji says all you would")[0]
        names = ["Person", "Agent"]
        m = re.search(r"In it: (.*)\.\n$", head)
        if m: names += m.group(1).split(", ")
        said = [s for s in re.finditer(r"^(?:" + "|".join(map(re.escape, names)) + r"): ", convo, re.M)]
        t = convo[said[-1].end():] if said else convo
    t = t.split("Your task:")[-1]
    t = t.split("\n\nIf this makes an app:")[0]
    return t.strip()

# What an agent does about an ask, first match on the ask's first line: (pattern, steps, verdict, what it did, outputs,
# next step). A step is (kind, path or command, detail): "read" with a line of the file, "run" with the command's output,
# "edit" with the (old, new) text, where an empty old text is a new file. Paths are relative to the session's folder.
# A turn that edits ends on the project's tests, as an agent's does: Nova asks a run that edited and never ran them to
# run them (core runs.rs CHECK_GATE), and that second turn's answer would stand in the shot instead of this one.
_TESTS = ("run", "npm test", "42 passed")
_TURNS = [
    # "approve" is the word every fake asks permission on (to run `git fetch`); `decided` is what it says afterwards.
    (r"\bapprove", [], "I'll fetch the latest from origin first.", "", [], ""),
    (r"^(hi|hello|hey|yo|good (morning|afternoon|evening))\b[^?]{0,20}$", [],
     "Hi! What would you like to work on?", "", [], ""),
    (r"^you edited files after your last test or build run", [("run", "npm test", "42 passed")],
     "The tests pass after that change.", "", [], ""),
    (r"header|sticky|scroll|navbar",
     [("edit", "src/components/Header.css", ("  position: relative;", "  position: sticky;\n  top: 0;\n  background: var(--surface);")),
      _TESTS],
     "Header now stays put on scroll.", "made the header sticky and gave it a background so text does not show through.",
     ["src/components/Header.css", "`npm test`"], "check it on a phone-width window."),
    (r"\btests?\b|failing|flaky|\bci\b",
     [("edit", "src/lib/dates.test.ts", ('expect(day(now)).toBe("Mon");', 'expect(day(now, "UTC")).toBe("Mon");')),
      _TESTS],
     "All 42 tests pass now.", "the date test read the local time zone; it now pins UTC.",
     ["src/lib/dates.test.ts", "`npm test`"], ""),
    (r"fix|bug|broken|error|crash|doesn.t work|not working",
     [("edit", "src/auth/session.ts", ("  redirect(next);\n  await save(session);", "  await save(session);\n  redirect(next);")),
      _TESTS],
     "Fixed: sign-in no longer loops.", "the redirect ran before the session was saved; it now waits for the save.",
     ["src/auth/session.ts", "`npm test`"], "sign out and back in once to confirm."),
    (r"review|audit|look at|look over|check\b",
     [("run", "git diff --stat main", " 4 files changed, 86 insertions(+), 12 deletions(-)"),
      ("read", "src/sync/retry.ts", "export async function retry<T>(job: () => Promise<T>, tries = 5) {")],
     "Looks good, with one thing to change: the retry loop never backs off.", "read the diff against main.",
     ["src/sync/retry.ts"], "add a backoff before this merges."),
    (r"explain|summar|what does|how does|why\b|where\b|\?$",
     [("read", "README.md", "# Studio"), ("read", "src/settings/load.ts", "export const settings = load();")],
     "Settings are read once at startup and kept in memory, so a change needs a restart.", "", [], ""),
    (r"plan|idea|brainstorm|think about|options", [],
     "Here's a plan: ship the import first, then the sync, then the polish.", "", [], ""),
    (r"add|build|create|make|write|implement|set up",
     [("edit", "src/settings/Export.tsx", ("", "export function Export() {\n  return <Toggle on={on} onChange={save} />;\n}")),
      _TESTS],
     "Added, with a test.", "built it behind the existing settings toggle.",
     ["src/settings/Export.tsx", "`npm test`"], "try it from Settings."),
]
_DEFAULT = ([("read", "README.md", "# Studio")], "Done. I kept the change small and left the rest as it was.", "", [], "")

def decided(ok):
    """What the agent says once the person has answered its ask to run `git fetch`."""
    return " Fetched: this branch is up to date with origin." if ok else " Okay, I won't run that."

def turn(prompt):
    """The turn for `prompt`: (steps, answer). The answer is one line, or a group chat's answer shape (verdict, "Did:",
    what to check, "Next:") when the prompt asks for that shape and work was done."""
    words = ask(prompt)
    first = next((l for l in words.splitlines() if l.strip()), "").strip().lower()
    steps, verdict, did, outputs, nxt = next((t[1:] for t in _TURNS if re.search(t[0], first)), _DEFAULT)
    if "Did:" in prompt and did:
        said = [verdict, "Did: " + did] + ["- " + o for o in outputs] + (["Next: " + nxt] if nxt else [])
        return steps, "\n".join(said)
    return steps, verdict
