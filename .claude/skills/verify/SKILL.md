---
name: verify
description: Check a change in Nova the way a person would meet it, before saying that it is done. Starts a real Nova without its window on Linux with an agent that only pretends, drives sessions, stops, kills and restarts it, gets pictures of the window from GitHub's machines, and lists the faults that our readers find again and again. Has the check that must be green before a git push that asks GitHub for tests (before-push.py). Use before each such push, before DONE, before a big branch goes to READY, when reading somebody's piece, and when a run is red and it is not clear why.
---

# Is it really so?

A green test says that a test is green. This is for the rest: that the thing runs, that a person gets what the issue asks for, and that it does not break beside it. Say what you saw, not what should be.

What you check decides the way:

| You changed | Way |
|---|---|
| The engine, sessions, what programs may, updates, the server | [Start one and drive it](#start-one-and-drive-it), here on Linux, ten seconds |
| What the window shows | [Pictures](#pictures-of-the-window), and look at every one of them |
| Anything, and GitHub is to test it | [The check before a push](#before-a-push). Without it the push is refused |
| Anything | [What goes wrong here](errors.md): read the kinds that fit your change and try to break it that way |

Which part of Nova is driven how: [features](features/README.md).

## Before a push

Commit, then:

```sh
.claude/skills/verify/tools/before-push.py
```

It looks at what is new since the server's newest branch in yours and runs what fits, cheapest first: the `Test:` and `Look:` lines and whether each filter names a test, keys and folders of persons, that all builds that uses what you changed (the examples too, and the window for Windows and a Mac), every test that reads our own code, and the tests nearest to your change. It stops at the first thing that is wrong and says how to mend it. Read `NOT checked` at its end: that is for GitHub and for you.

- **Only to keep your work at the server**: a last commit without `Test:` and `Look:` lines goes without a build. Do it often, what lies only in your container can be lost.
- Green holds for exactly these files. Another commit with other files asks again, other words in the message do not.
- **Red on purpose**: the last commit begins with `test(`. Then the tests that are new or changed in it may be red, and nothing else.
- A rule that is broken in files you did not change came with the commit you began with: it says so and lets you go.
- **In a hurry**, or when the check itself is wrong: a line `Unchecked: <why>` in the last commit. All see it there. Never `--no-verify`.
- What it did not know and GitHub did: teach it that in the same push, when this machine could have known.
- Which tests a filter names, without a build: `python3 tools/cloud/there.py 'windows:window:test(/^talk::/)'`.

## Start one and drive it

**Launch.** From the root of the repository, on Linux:

```sh
.claude/skills/verify/tools/nova-try.sh start
```

It builds `nova` with the pretended agent (some minutes the first time, `NOVA_BIN=<program>` takes one that is there), starts it in `$TRY` (a new folder, `/tmp/nova-try` when nothing is said), adds the project "Shop" and lets itself in. It is usable when the last line says `ready`. Two at once: each its own `TRY`. In a container where you are root it goes on as `nobody`, because Nova does not run as root.

**Doctor.** `nova-try.sh doctor` changes nothing. It says when that program was built and what the last commit of the engine is, whether it runs, and whether it answers. Exit 0: worth driving. **When it says OLDER**, build first: that program proves nothing about your change.

**Drive.** `nova-try.sh nova <words>` is any command of `nova` in there:

```sh
T=.claude/skills/verify/tools/nova-try.sh
$T nova new --agent pretend --name Receipt --follow "say Hello"      # a session, and what happens in it
$T nova list --json                                                   # one line of JSON each: id, state, line
$T nova say <id> --wait "say More"                                    # the answer alone, exit 0
$T nova new --agent pretend --name Long "$(printf 'say Begun\nsleep 60000')"
$T nova cancel <id>                                                   # whoever waits for it ends with exit 5
```

What the pretended agent does for which words stands at the head of `crates/nova-host/src/pretend.rs`. What only the window can do goes over its own line: `tools/speaks.py <data folder> do '<Act as JSON>'`, and `watch 3` shows every row that changes. Take ids from `list --json`, never from the place in a list.

**Evidence.** `$TRY/evidence` has a file for each command by itself: what you typed, what came, the exit code. Add what `list` says afterwards. Both sides count: what the person sees, and that it is still so after `nova stop` and `nova start`. A page of the code is no evidence.

**Cleanup.** `nova-try.sh stop` ends only what `start` began, by its own command, and leaves `evidence`. Never end something by its name: others run Nova on this machine too.

**What this does not prove**, and you say so: the real programs of the makers, a sign-in, the window, Windows, a Mac, a real second computer.

## Pictures of the window

The window does not run here. First its types, on this machine:

```sh
.claude/skills/verify/tools/window-types.sh win && .claude/skills/verify/tools/window-types.sh mac
```

Both, because each has lines the other never sees. Then let GitHub draw it. In the message of the last commit of a push:

```
Issue: #123
Test: windows:window:test(/^helpers::/)
Look: windows:window:test(a_name_of_a_test_that_writes_pictures)
```

`Look:` runs also what is `#[ignore]`d and keeps what the test writes into `NOVA_PICTURES` as `pictures-<n>` of the run. Fetch them, **open each one**, and compare it with the sentence in the issue: 860 and 1440 wide and the smallest window, Night, Dusk, Black frame, Ultra black, at rest, under the pointer, empty, with a very long name, with a hundred. Write what you saw, one line for each. A picture that nobody opened is no evidence.

**Before and after**: `window/src/look_tests.rs` builds in the last version too, and draws the same data after the same presses in both. A change that a person sees gets its test there, by the number that it has in the list for the owner. For the version before, put the file and its line in `window/src/pages/mod.rs` onto that version's tag, run `look_tests::` in both, and compare the names with `diff <(ls new) <(ls old)`.

GitHub's Windows has no graphics card. How a movement feels, a real glass and a Mac are for the lead: `MAC: <filter>`.

## When a run is red

```sh
.claude/skills/verify/tools/reds.py <run id>
```

`known` is red without you. For `NEW`, in this order: does the commit say `test(native):` alone? Then it is red on purpose. Is it red alone, twice? Then it is yours, also when it is an old test. Is it green alone and red in the crowd? Then it measures time or shares something: look for the clock in it. After two tries write down what you know and go on.

`cancelled` after 90 minutes with a `Summary` in it: the tests were through, and a program that one of them left behind (`FAIL + LEAK`) kept the job open. Look at that test, not at the machine.

## Before you say that it is done

1. Each sentence of the issue: where did you see it happen? Name the evidence.
2. Take your change out once. The new test has to go red. Put it back.
3. The kinds in [errors.md](errors.md) that fit.
4. What is not proven, said plainly.

When this skill was wrong about something, mend it in the same push. When Nova was wrong, that goes into the issue and never into this skill as a way around it.
