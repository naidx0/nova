# Test fixtures

`fake-bins/` holds the fake agent CLIs every test and capture uses in place of a real `claude`, `codex` or account
(AGENTS.md "Fail closed"). Each fake's first lines say what it speaks and which words or variables change what it does.

`actions-project/` is a small project for the Actions menu (`seq_bridge::actions`): `package.json` scripts for a dev
server that keeps running, tests that pass, a lint that fails and a build, and a `.nova/actions.json` with a command of
its own and a setup for new worktrees. Every one runs a part of `tasks.js`, which needs nothing but Node.

## Shooting the app so it reads like real use

By default a fake answers by echoing its prompt (`config_dir=... got: <the whole prompt>`). Tests read that echo, so it
stays. A screenshot of it is junk: Nova's own instructions show up as a chat message, and as a thread's last line in the
sidebar.

Set `FAKE_SHOT=1` and the fakes answer the way an agent would:

- a short answer that fits the ask ("Make the header stay put on scroll" gets "Header now stays put on scroll.");
- one or two tool steps before it (a file read, an edit, the project's tests), in each CLI's own wire shape. Nothing
  is read, written or run;
- a believable context size with the turn: Claude 24,000 of 200,000 tokens, Codex 41,000 of 272,000, Pi 18,000 of
  200,000. ACP agents and Grok report none, as the real ones do not.

Shot mode lives in `fake_shot.py`, beside the fakes. A test that copies one fake alone into its own folder gets the echo, with or without `FAKE_SHOT`.

The answer follows the first line of what the person typed: a greeting, a fix, a test run, a review, a question, a plan,
something to build. In a group chat a Pilot answers the last message, in the chat's answer shape (the verdict, `Did:`,
what to check, `Next:`). `fake-bins/fake_shot.py` is the whole table; add a line there when a shot needs another
answer.

| Variable | What it does |
|---|---|
| `FAKE_SHOT=1` | Answers as an agent instead of echoing. |
| `FAKE_CONTEXT_TOKENS=188000` | How full the context is after each turn (here, nearly full). |
| `FAKE_REPLY_FILE=<file>` | Claude only: that file's words as the answer, streamed a word or two at a time. |
| `FAKE_TOOL_FIRST=1` | Claude only: the message's `TOOL <Name> <json>` lines are called before the answer, not after it. |
| `FAKE_LIMIT_V2=1`, `FAKE_ERROR=1`, `FAKE_CRASH=1` | A used-up plan, a failed turn, a CLI that dies mid-run. |

A message with the word `approve` in it makes the agent ask before it runs `git fetch`, so the ask and both answers to
it can be shot. In shot mode only the person's own words set these off, never a word of the prompt Nova built.

### One run, start to finish

Build the app once with the `shot` feature and put `seqd` next to it, then drive the real window with a script
(`native/app/src/script.rs` lists the steps). Everything lives in a throwaway folder: the profile, the data, the home
the CLIs sign in to, and a PATH that holds only the fakes. Never point this at your own data.

```sh
cargo build --locked --manifest-path native/Cargo.toml -p sequence --features shot
cargo build --locked -p sequence-daemon && cp target/debug/seqd* native/target/debug/   # Pilots' tools need it there

W=$(mktemp -d) && mkdir -p "$W/bin" "$W/data" "$W/out" "$W/home/.claude" "$W/home/.codex" "$W/Studio"
touch "$W/home/.claude/.signed-in" "$W/home/.codex/.signed-in"      # signed in, as the fakes' status reads it
echo '{"onboarded":true}' > "$W/data/ui-settings.json"                # skip the first run
for c in claude codex; do                                             # the fakes under the CLIs' real names
  ln -s "$PWD/tests/fixtures/fake-bins/fake-$c" "$W/bin/$c"           # Windows: see below
done

cat > "$W/walk.txt" <<'EOF'
connect claude
pilot Ada
wait 1500
type Make the header stay put when the page scrolls
send
wait 9000
theme light
wait 300
shot reply-light
theme dark
wait 300
shot reply-dark
quit
EOF

env HOME="$W/home" USERPROFILE="$W/home" APPDATA="$W/home/AppData/Roaming" LOCALAPPDATA="$W/home/AppData/Local" \
  PATH="$W/bin:/usr/bin:/bin" FAKE_SHOT=1 \
  SEQUENCE_DEBUG_PROFILE="$W" SEQUENCE_DATA="$W/data" SEQUENCE_SCRIPT="$W/walk.txt" SEQUENCE_SCRIPT_OUT="$W/out" \
  native/target/debug/sequence
```

On Windows (Git Bash) three things differ. A symlink will not start a Python script, so each fake gets a `.cmd`
wrapper. The PATH also needs Python and System32. And the app wants Windows paths, so make the folder with
`W=$(cygpath -m "$(mktemp -d)")` and run `native/target/debug/sequence.exe`:

```sh
for c in claude codex; do
  printf '@echo off\r\npython "%s/tests/fixtures/fake-bins/fake-%s" %%*\r\n' "$(cygpath -m "$PWD")" "$c" > "$W/bin/$c.cmd"
done
PATH="$W/bin:$(dirname "$(command -v python)"):/c/Windows/System32:/c/Windows"
```

A turn that edits a file ends on `npm test`. Nova asks a run that edited and never ran the tests to run them, and
that second turn's answer would stand in the shot instead of the first.

Look at every shot before it goes in a pull request, light and dark. Name the people and projects in a shot with
invented names (the folder above is `Studio`).
