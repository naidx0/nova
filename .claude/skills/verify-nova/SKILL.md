---
name: verify-nova
description: "Drive the real Nova desktop app (native/, GPUI) the way a person does and keep the proof: launch it from an empty throwaway profile with the repo's fake agent CLIs, run doctor, drive a feature by its debug-selector handles with a step script, capture light and dark screenshots plus the store's rows, and clean up only what the run started. Use it to prove any change to a screen or flow in the app before a pull request, when asked to run, shoot or check Nova end to end, or when a test passes but nobody has looked at the real window."
---

# Verify Nova

Nova's primary surface is the desktop app in `native/` (binary `sequence`). Two other surfaces exist and have their own
proof: `seqd` (`crates/daemon`, a CLI; drive it with `cargo run -p sequence-daemon -- <cmd>` and a throwaway
`SEQUENCE_DATA`, proof is stdout, stderr and exit code) and `seq-shell` (`crates/seq-shell`, the library the app calls;
its proof is its own tests). This skill covers the app.

The app already ships its driver: `native/app/src/script.rs`. A build with the `shot` feature reads a step script when
`SEQUENCE_DEBUG_PROFILE` and `SEQUENCE_SCRIPT` are set, runs it in the real window (input goes straight into the
window, never the OS pointer, keyboard or focus) and writes `shot <name>` steps as PNGs. The helper beside this file,
`verify-nova.mjs`, wraps it: it builds, makes a throwaway world per run, launches, checks, collects and cleans up.

Every command below runs from the repository root. The helper is `node .claude/skills/verify-nova/verify-nova.mjs`;
call it `V` in your head.

## The one command

A lane proving a change runs the feature's script (or its own, in the same step language) and reads the shots:

```sh
node .claude/skills/verify-nova/verify-nova.mjs build && node .claude/skills/verify-nova/verify-nova.mjs run .claude/skills/verify-nova/scripts/<feature>.txt --run <name>
```

Exit 0 means the script ran to its `quit` with no failed step and no crash, not that the screen is right: look at
every shot in `target/verify-nova/<name>/evidence/shots/` (light and dark) and check `store.json` against the
feature's recipe before saying verified.

## Build (once per change to native/ or crates/)

```sh
node .claude/skills/verify-nova/verify-nova.mjs build
```

It runs `cargo build --locked -p sequence-daemon`, `cargo build --locked -p seq-peer --features iroh --example
local_relay` (the paired run's relay) and
`cargo build --locked --manifest-path native/Cargo.toml -p sequence --features shot,local-relay-ca`, then copies `seqd`
next to `native/target/debug/sequence` (Pilots' tools look for it there). `local-relay-ca` lets a debug build trust a
paired run's own relay root; a release build with it does not compile, and the release checks refuse it. A machine that allows one native build at a time sets
`NOVA_BUILD_LOCK=<a folder path>`: the helper makes that folder for the build, removes it after, and exits 9 without
building when it already exists. A cold build takes tens of minutes; later ones rebuild only what changed. The shipped
release has no `shot` feature, so it can never run a script.

## Launch

```sh
node .claude/skills/verify-nova/verify-nova.mjs launch .claude/skills/verify-nova/scripts/coding-thread.txt --run ct-1
```

- Makes `<root>/ct-1/world/` (`<root>` is `$VERIFY_NOVA_ROOT`, else `target/verify-nova/`): `bin/` with the fake
  `claude` and `codex` from `tests/fixtures/fake-bins/` and the fake ACP agent as `agy` (Antigravity) (a `.cmd` wrapper
  on Windows, a symlink elsewhere), `home/`
  where both fakes read as signed in (an empty `.signed-in` file, no token), `data/ui-settings.json` with
  `{"onboarded":true}` (pass `--first-run` to start at the first-run screens instead), `Studio/` (a sample project
  folder) and `tmp/`.
- Starts the app with only these variables: `HOME`, `USERPROFILE` (and on Windows `APPDATA`, `LOCALAPPDATA`,
  `SystemRoot`) inside the world; `PATH` = the world's `bin`, Python's folder, the system folders;
  `SEQUENCE_DEBUG_PROFILE=<world>`, `SEQUENCE_DATA=<world>/data`, `SEQUENCE_SCRIPT`, `SEQUENCE_SCRIPT_OUT`,
  `NOVA_CRASH_DIR`, `TMPDIR`/`TEMP`/`TMP`, `FAKE_SHOT=1`. Nothing else from your shell reaches it.
- The debug profile keeps the chat store in `<world>/app`, seqd's data in `<world>/data`, and every secret in
  `<world>/test-only-vault` (seq-vault never touches the OS credential store or Keychain under a debug profile).
- Ready means the first frame is drawn: the helper waits for the app's `--startup-report` line
  `first_frame_ms_since_process_start=` in `evidence/app.log` (up to 180 s, `--ready-timeout <s>`), and fails with the
  log's tail if the app exits first.
- Chat answers: with `FAKE_SHOT=1` the fakes answer like an agent (`tests/fixtures/fake-bins/fake_shot.py`: a step or
  two, then a short answer that fits the ask). `--reply <file>` makes Claude answer with that file's words instead,
  streamed a word or two at a time (`--env FAKE_REPLY_MS=<ms>` paces them); `--echo` keeps the raw echo for a check
  that needs it. Words in the person's own message switch the fake: `two threads` (two side threads through Nova's
  harness), `SLOWSTEP <n>` (n Bash calls 1.5 s apart), `STREAM <n> <ms>`, `NARRATE`, `approve` (an ask before
  `git fetch`), `TOOL <Name> <json>` lines (`key shift-enter` between lines). `--env K=V` adds a fake's switch
  (`FAKE_ERROR=1`, `FAKE_LIMIT_V2=1`, ...; each fake's first lines list them).
- `--seed <folder>` copies that folder's files into the folders a run's chats work in (a DM's or New thread's default
  folder, `home/Documents/Agent Work`, and the `coding` step's `code/`), so an answer can link to real files:
  `fixtures/files/` holds a Markdown brief and an HTML page.

## Doctor

```sh
node .claude/skills/verify-nova/verify-nova.mjs doctor          # the build: run it before launch
node .claude/skills/verify-nova/verify-nova.mjs doctor ct-1     # the build and the live run
```

Read-only. `FAIL` lines exit 1. It checks: the app binary exists, `sequence --version` names a commit whose diff to HEAD
touches none of `native/`, `crates/`, `tests/fixtures/`, `Cargo.toml`, `Cargo.lock`; the binary has the `shot` feature;
no tracked source under `native/` or `crates/` was edited after the build; `seqd` sits beside the app; Python and the
fakes exist. With a run: its pid is alive and still this build's executable, the first frame was drawn, no script step
failed, the app did not refuse the profile, profile, data and home are inside the run's world, and the fakes come first
on `PATH`. It also prints the TCP ports the app listens on and how many steps have run; each run's doctor output is
kept in its evidence. Run it first whenever anything looks off.

## Drive

A script is one step a line (`#` lines are comments). The full list is the doc comment at the top of
`native/app/src/script.rs`; the ones you will use most:

| Step | What it does |
|---|---|
| `workbench` | first step only: the run opens the v2 workbench (NovaV2) on the profile, not the legacy window |
| `connect claude` | an agent account added with its own sign-in and its models asked for, as Settings > Providers does |
| `pilot Ada` / `pilot Bo ask_first` | a Claude Pilot (Full access, or `ask_first`, `act_then_tell`, `read_only`) and its DM opened |
| `work <pilot id> <prompt>` | that Pilot works on the prompt in its own chat; what it asks waits in Needs you |
| `channel <name> <pilot id>` | a channel with you and that Pilot, opened |
| `coding <pilot id> <title>` | a coding thread in the world's `code/` folder with you and that Pilot, opened |
| `open <route>` | `new`, `home`, `activity`, `automations`, `settings:<page>` (`pilots`, `tools`, `devices`, `providers`, ...), `page:memory`, `dm:<id>`, `channel:<key>`, `thread:<a>/<b>` |
| `type <text>`, `key <keystroke>`, `send` | keys into whatever has focus (`key cmd-k`, `key escape`) |
| `note <prefix> <file>`, `typefile <file>`, `waitfile <file>` | the value a drawn handle carries after `<prefix>:` written to a file; that file's text typed once it has some; or a wait until it has some (a paired run's code and done note, through `$SHARE`) |
| `click`, `rightclick`, `hover`, `press`, `release`, `scroll <sel> <px>` | at the centre of the element drawn with that `debug_selector` |
| `wait <ms>`, `wait <selector>` | a fresh frame, then a pause; or until that element is drawn (fails the script after 60 s) |
| `theme light\|dark`, `size small\|default\|large`, `window <w> <h>` | appearance |
| `clock <ms>\|off` | pins the motion clock that many ms after the first `clock`, so shots are frames of a motion |
| `chrome off\|on` | stages the person's Chrome as installed, remote debugging off or listening |
| `shot <name>` | the window as `<name>.png` in the run's `evidence/shots/` |
| `quit` | end the run (every script ends with it) |
| `restart` | ends the app there and starts it again on the same world (store, settings, profile) with the lines after it; each part is checked as its own run |

Handles are the strings passed to `debug_selector` in `native/` (`rg 'debug_selector' native/scenes native/shell
native/kit`). Prefer them to coordinates; there is no other addressing. `connect`, `pilot`, `work` and `channel` seed
state through the app's own API (a fresh profile has no account, Pilot or chat); everything a feature is judged on must
then be done with `open`, `click`, `type` and the rest, as a person would. Feature recipes and their scripts:
[`features/README.md`](features/README.md), [`scripts/`](scripts/).

Then wait for the script to finish:

```sh
node .claude/skills/verify-nova/verify-nova.mjs wait ct-1 --timeout 300
```

It returns when the app's process ends, or after the timeout. The app ending is not the script finishing: a step that
fails (`script <n>: <step> failed: <why>`) and a crash (`panicked at`, `has overflowed its stack`) end it too. Exit 0
only when the script's last step is `quit`, every step before it logged its `script <n>:` line, and the log has no
crash. Otherwise exit 1, with the reason and the log's tail.

## Evidence

Everything lands in `<root>/<run>/evidence/` and survives cleanup:

- `script.txt`: the exact steps; `app.log`: the app's stdout and stderr, one `script <n>: <step>` line per step done;
- `shots/*.png`: every `shot` step;
- `store.json`: the run's chat store after the run, read-only: threads (`id, title, agent, status, parent_id, kind,
  project`), the first 300 characters of each message, and the app settings (`settings.main`: a default model);
- `spawns.jsonl`: one line per agent session the app started, with its argv (`--model`, `--resume`);
- `ui-settings.json`: the window's own settings as the run left them;
- `files.txt`: files under the world's `work/` (Pilots' own chats) and `Studio/` (side effects in the project);
- `doctor-*.txt`, `run.json` (pid, commit, environment, and what wait and cleanup did); `crash/` if the app crashed.

`wait` fails a run whose evidence names this computer: every file but the shots is read for its host name and system
names, in any case. Shots go to a public branch.

Proof standards:

- Drive the real path: clicks, keys and routes, from a fresh profile. Never an internal setter, a scene render or a
  test hook for the behaviour under test. Seed steps are for preconditions only.
- The quiet window. The script's window is never drawn by the OS on its own: only a step draws it (a `wait`, a
  `shot`, a step at an element). A motion (a menu, a page push, a theme's cross-fade) starts on the first frame drawn
  after the change that began it, so a `shot` straight after a change is that first frame, at opacity 0. Wait for the
  element you shoot (`wait <selector>`), then longer than the longest motion: a `shot` needs at least 500 ms of
  `wait <ms>` after the last step that changes the window, the last `wait <selector>` (the element appearing starts
  its own motion) and the last `clock off`. While the `clock` is pinned a shot is a frame chosen on purpose and needs
  none, and a `wait <ms>` moves no motion, so it does not count. Never flip the theme to force a draw. `run` and `launch` refuse a script that breaks this,
  naming the line and the `wait 500` to add.
- Capture the action and the result: a shot before the action, one after it, and the settled state. Shoot light and
  dark of every screen you touched (`theme light`, `wait 500`, `shot x-light`, `theme dark`, `wait 500`,
  `shot x-dark`). A fresh profile follows the computer's appearance, so set `theme light` before the first shot or a
  "light" shot comes out dark.
- Check side effects, not only pixels: the turn's rows in `store.json`, the files in `files.txt`, a setting in
  `world/data/ui-settings.json` (read it before cleanup).
- The fakes are the only mock: they stand in for the vendor CLIs at the process boundary the app already has. Nothing
  else is faked. Look at every shot before you cite it; a shot that shows the fake's echo or a path is not evidence.

## Cleanup

```sh
node .claude/skills/verify-nova/verify-nova.mjs cleanup ct-1
```

Stops only what this run started: the pid in `run.json` with its process tree, and only after checking that the pid
still runs this build's executable; then any process whose command line names the run's world (a fake CLI's wrapper,
`seqd`). Never by process name. Then it removes `world/` and checks that `evidence/` is still there with `run.json`,
`app.log` and `script.txt`. Run it after every attempt, failed ones too.

## Helpers

`run` does doctor, launch, doctor on the run, wait and cleanup in one go, and cleans up even when a step fails. It
refuses to launch a build doctor rejects (a stale binary would prove another app):

```sh
node .claude/skills/verify-nova/verify-nova.mjs run .claude/skills/verify-nova/scripts/coding-thread.txt --run ct-1
node .claude/skills/verify-nova/verify-nova.mjs list     # every run in this checkout: running, quit or cleaned
```

## Two computers on one machine

`pair` proves what needs two computers (linking, a thread on one showing on the other) with two apps on this machine
and no outside network:

```sh
VERIFY_NOVA_ROOT=/private/tmp/pair node .claude/skills/verify-nova/verify-nova.mjs pair \
  .claude/skills/verify-nova/scripts/pair-1.txt .claude/skills/verify-nova/scripts/pair-2.txt --run pair-1
```

It starts a fake GitHub with one made-up account and the relay from `build` on 127.0.0.1, with a root made for the
run, then two worlds: the first named as in Isolation, the second "Desk Mac" on a Mac, "Studio PC" on Windows. Each
gets the root (`SEQUENCE_TEST_RELAY_CA`, read only with a debug profile) and runs its own script, where `$RELAY` is the
relay's address and `$SHARE` a folder both computers read. `relays $RELAY` sets that relay, `github fake_ana` signs in
to the fake account, `folder <name>` gives a work folder. Exit 0 means both scripts reached `quit` and nothing left the machine:

- every proxy variable points at the fake GitHub, which logs any request for another host as `OUTSIDE` in
  `evidence/github-calls.log` and refuses it;
- every second it lists the far end of each connected socket the two apps and their children hold
  (`evidence/sockets.log`); anything but loopback fails the run. A connection shorter than a second can slip between
  samples, and an unconnected UDP socket has no far end; given the root, the app binds its peer socket to 127.0.0.1,
  so its UDP cannot leave the machine either.

Evidence is in `<root>/<run>/evidence` (the relay's address and root, both logs) and in `<run>-1` and `<run>-2`, one
per computer, each with its own shots. Every process the run started stops at the end, failed runs too.

- On macOS give a short real root: the app's socket path has a length limit, and `/tmp` is a symlink that the blob
  store refuses.
- Linking by account goes through a gist the two apps poll every 30 s, so the scripts wait for it (`wait 45000`, then
  a handle), never a shorter round.
- Linking by code (`pair-code-1.txt`, `pair-code-2.txt`) signs in to nothing: the first computer's Show my code instead
  draws `pairing-code:<code>`, `note pairing-code $SHARE/code` keeps it, and the second's `typefile $SHARE/code` types
  it. The second computer's Link comes on the first one's retry (30 s), inside a selector wait's 60 s, so no fixed pause is needed; the first stays up until the second notes it is linked (`waitfile`). Each computer's
  `peers.json` (the peer store's `devices`, `device_accounts` and chats) proves the link: the other computer listed,
  not by account. `<run>/evidence/share/` keeps the code that was used (and the second computer's done note) after the
  run.
- A third script (`pair a.txt b.txt c.txt`) runs a third computer on the same relay and fake GitHub, named "Home PC"
  on Windows, "Home Mac" on a Mac: someone else's, for what needs a friend too. `move-host-1.txt`, `move-host-2.txt` and
  `move-host-3.txt` move a chat with a friend from the owner's first computer to their second: the friend added by
  code (`note people-code-value`), the second computer linked by code and made the host (it never acknowledges the
  notice itself), the chat's notice shot on the friend's and the first computer, then a message each way after the
  move: the friend's reaches Sent and the second computer's answer reaches the friend.
- Keep `connect claude` out of a paired script: in a debug profile it reached three outside hosts (a planted control:
  the run failed on them).

## Isolation

- Each run has its own world: profile, chat store, data, home, temp, vault and fake CLIs. Two runs, in one checkout or
  two, share nothing but the read-only app binary. A debug profile takes no single-instance guard, so they can run side
  by side.
- No fixed port: the driver dispatches input inside the app's own process, and nothing needs a debug port. Each app
  listens on one ephemeral port on 127.0.0.1 that the OS picks (four runs at once got four different ones). Doctor
  lists them.
- The script's window opens without focus (on a second display when there is one) and is addressed by its handle inside
  the process, never by an OS window handle, so two runs cannot steer each other's windows.
- Never point a run at real data: no real `HOME`, `~/.claude`, `~/.codex`, account, token, credential store or
  Keychain. The helper builds the environment from nothing, so none can leak in. If you start the app by hand, copy the
  helper's environment from a run's `run.json`.
- The app calls this computer "Desk PC" on Windows, "Studio Mac" on a Mac and "Build Box" on Linux
  (`COMPUTERNAME`, which it reads before the system's own name), so no shot shows the real one. Doctor checks it.

## Not yet proved on macOS

The helper and every recipe here ran on Windows 11 (DirectX, a debug build): build, doctor, launch, four runs at
once, wait, cleanup, and the controls (a step on a handle that is not drawn fails the run; a script with no `quit` is
stopped by cleanup; a crash fails `wait`; `run` refuses a stale build). Every recipe in `features/` ran end to end there
on 2026-12-02, five at once. On macOS
these steps have not run and stay unverified until a run there covers them:

- the fakes linked into `bin/` by symlink (Windows uses `.cmd` wrappers) and `python3` found on a `PATH` of
  `/usr/bin:/bin:/usr/sbin:/sbin` plus Python's own folder;
- the app starting with the minimal environment (no `TMPDIR` from launchd, `LANG` from the caller), and Metal's
  `render_to_image` for `shot` with no screen-recording permission;
- the quiet window: a second display when present, else a window on the main display that must not take focus;
- `cleanup`'s process-group kill (`kill -<pid>`) and its `ps` command-line sweep;
- doctor's `lsof` port listing and its `ps -o comm=` executable check (on macOS `comm` may be a truncated path; the
  helper then matches the file name only).

## Keep it honest

When the app changes, update the matching feature file and script in the same pull request. pstack's
`maintain-verification-skill` keeps the map in step with the app.
