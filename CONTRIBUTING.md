# Contributing to Nova

Thanks for helping. This page is the whole process; `AGENTS.md` has the repo map and the rules your coding agent should
follow, and they apply to you too.

## Before you start

- **Open an issue first** for a new feature, a new dependency, a change to the UI's look, a change to the JSON contract
  (`docs/CORE-API.md`), anything touching accounts, sign-in or approvals, and anything over a few hundred lines. Say
  what you want to change and why; wait for a yes before building.
- **Go straight to a pull request** for a bug fix with a failing test, a typo, a doc that is wrong, or a test that was
  missing.
- One change per pull request. A refactor rides alone, never inside a fix.

## Set up

```sh
sh scripts/setup-dev.sh        # macOS and Linux; Windows: scripts/setup-windows.ps1
```

It makes a project-local Python venv for the script tests, builds `seqd` once and installs the git hooks (`hk.pkl`):
before a commit, the staged Rust's format; before a push, about a second: the commits' authorship and no key or real
name in them, in every ref the push carries (it needs git 2.36 or newer, and refuses on an older one), and an advisory
list of the lint traps CI's clippy would fail in the pushed Rust (`scripts/lint-traps.mjs`; it never blocks). The
builds and tests run on GitHub (below), not in the hook. A clone set up before the push hook carried its refs must install it
again: `sh scripts/setup-dev.sh`, or `cp scripts/hooks/pre-push "$(git rev-parse --git-common-dir)/hooks/pre-push"`.
Build and run commands are in `README.md`. You need Rust through rustup (stable, 1.90 or newer), Node 20 or newer and
Python 3.10 or newer. On Windows the setup script installs them; keep the checkout out of OneDrive, whose sync locks
`target`.

## Make the change

1. Branch from `main`: `git switch -c fix/<what>`.
2. **A fix starts with a test that fails.** Write it, run it, see it fail for the reason you expect, then make the
   smallest change that turns it green. New behaviour comes with a test that fails without it.
3. Never weaken a test to get green: no deleting, skipping, `#[ignore]` or loosening an assertion. If a test is wrong,
   fix its expectation in its own commit and say why.
4. Tests use the fake CLIs in `tests/fixtures/fake-bins/`. Never a real `claude`, `codex`, account, token or network.
5. Touching UI? Render the scene light and dark and look at both before you ask for review:
   `sequence --scene <id> --theme light --shot light.png` (built with `--features shot`). CI makes the pull request's
   shots: see "Screenshots" below.

## Run the checks

A pull request to `main` must pass the `checks` job of `.github/workflows/ci.yml`. It is green when every one of these
is, and each runs the command beside it:

| Job | Runs on | Command |
|---|---|---|
| changes | Linux | `node scripts/ci-changes.mjs reach <base> <head>`: does the change reach the native app, its macOS-only code, the desktop tests, the site, the fidelity scorer or the formal specs |
| lint | Linux | `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets --locked -- -D warnings` |
| scripts | Linux | `node --test 'scripts/*.test.mjs'` (Python with pyyaml and pillow) |
| site | Linux | `npm ci --prefix site`, `npm run build --prefix site`, then `node --test` on `site/tests` (but `browser.test.mjs`) and `site-nova/tests` |
| fidelity | Linux | `python -m pytest tools/fidelity/tests -q` (with `tools/fidelity/requirements.txt`); about 31 of its 52 tests skip there, since they need a folder of reference renders the runner does not have |
| formal | Linux | `TLA2TOOLS=<tla2tools.jar> node scripts/formal-check.mjs` (TLA+ and Lean) |
| rust | Linux, in five parts | `cargo nextest run --workspace --locked --profile ci` (the `ci` profile is the default one plus a JUnit report) |
| rust-macos | macOS | the root workspace on macOS: `cargo nextest run --workspace --locked` (on a pull request, only the crates its macOS-only changes are in and every crate above them; Linux ran every test), its `MACOS_TESTS` (the tests that need a browser or the keyring, run on macOS alone) with `SEQUENCE_TEST_OS_KEYRING=1`, then the lint job's `cargo clippy` |
| rust-windows | Windows | the root workspace on Windows: `cargo nextest run --workspace --locked --no-run` (its tests built), then the lint job's `cargo clippy`. `windows-tests.yml` runs the tests (all but `MACOS_TESTS`) without blocking: 17 are red on the runner and being fixed |
| macos | macOS | `cargo nextest run --locked --manifest-path native/Cargo.toml --workspace --no-run` (builds the app and the tests), `python3 native/tools/bundle_macos_test.py`, then `cargo nextest run --locked --manifest-path native/Cargo.toml --workspace` (on a pull request whose change is all in `native/`, only the tests `node scripts/verify.mjs touched` selects for it) |
| windows | Windows | `cargo nextest run --locked --manifest-path native/Cargo.toml --workspace --no-run` (builds the app and the tests; runs none) |
| native-clippy | Windows | `cargo clippy --locked --manifest-path native/Cargo.toml --workspace --all-targets -- -D warnings` (the native app's lint, on its Windows code paths) |
| secrets | Linux | gitleaks with `.gitleaks.toml` |

`fast gate` gives the same verdict over the jobs that run on Linux (changes, lint, scripts, site, fidelity, formal, rust,
secrets), in about five minutes, before the macOS and Windows jobs end; `checks` is still the one that must pass. A red
test job names each failed test as an annotation (`gh run view <run id>` lists them, with the line that panicked) and in
a table on the run's summary page with the command that reruns it (`scripts/ci-test-report.mjs`); its JUnit report is kept
as an artifact for 30 days.

The native jobs are the long ones. A pull request that changes nothing the native app builds or reads skips them:
that is the `native/` folder, the crates it links, the files its sources name (icons, fixtures, the brand book) and the
workflows. One that reaches the app must pass all three: `macos` (the app and its tests built, every native test run,
the bundle test), `windows` (the app and its tests built) and `native-clippy` (the lint, on the Windows code paths).
`rust-macos` runs only for a change to the root workspace's macOS-only code, since macOS runners are the scarce ones: a
source of a root crate that names a macOS cfg (`target_os = "macos"`) or a module declared under one, a manifest, lock
file, build script, workflow or vendored crate, or the modules its `MACOS_TESTS` filter runs. An app source a root test
reads as text (seq-guards) is data to it, not macOS code. Once it runs, a pull request's macOS-only files pick its tests (`osTests`): their crates and every crate that depends on them, or every test when one of them is in no crate (a workflow, the lock file, a script). `rust-windows` runs by the same rules for the root workspace's Windows-only code: a cfg naming
Windows (`cfg(windows)`, `target_os = "windows"`), a module declared under one, the build's own files, or a file named for
Windows (a `.rc` resource, a manifest). `scripts/ci-changes.mjs` derives these lists from the
tree, and `checks` still has to be green. `site`, `fidelity` and `formal` run only for a change that reaches their folders
(`site/` and `site-nova/`, `tools/fidelity/`, `docs/formal/` and `scripts/formal-check.mjs`), the files their sources
name (the brand book, for the site), a workflow or a script a workflow runs. `formal` also runs for a change to a state
machine the specs model (`FORMAL_PATHS` in `scripts/ci-changes.mjs`, the list `scripts/touched.mjs` selects by too). A
push to `main` runs every job.

Not run on GitHub, each by name:

- `tools/anatomy`'s test imports a kit that is not in this tree.
- `tools/poke`'s tests skip everywhere but macOS, and no macOS job runs them: `node --test tools/poke/*.test.mjs` on a
  Mac.
- The site's `browser.test.mjs` reads parts of the landing that load late before they arrive on the slower runner. It
  passes on a Mac: `node --test site/tests/browser.test.mjs` after the build.

The dependency check (`node scripts/deps-check.mjs`: unused crates, advisories) runs in `.github/workflows/deps.yml`,
which is not required: a new advisory or the advisory database being down is news from outside, not the change's
fault. It runs daily on `main`, by hand, and on a pull request that changes a manifest, a lock file, a `deny.toml` or
the check itself.

The Windows native tests run on every pull request that reaches the native app too, in `.github/workflows/windows-tests.yml`
(`cargo nextest run --locked --manifest-path native/Cargo.toml --workspace`, in two parts, on the target the windows
job saves). 23 of them are still red on the runner, so they cannot fail their job and `checks` does not wait for them;
their checks show on the pull request beside `checks`, but a failing test there shows only in the test step's log and
as an annotation: the step continues on error, so the check ends green (a failed build or setup still turns it red).

Nova ships on macOS and Windows; Linux comes later. Until then the Linux build of the app is not checked on pull
requests: `.github/workflows/linux-app.yml` builds it, runs its tests with no display and lints its Linux code paths,
run by hand from the Actions tab. The jobs above that run on a Linux runner (changes, lint, scripts, rust, secrets)
check code every platform uses.

Before you push, run `node scripts/verify.mjs touched`: it runs only the checks and tests your diff reaches (the rules are in `scripts/touched.mjs`), one at a time, and writes a report with the reason for every skip. On macOS it skips clippy (CI runs it; `--clippy` forces it). It is not a second CI; push and let the pull request's jobs gate. `cargo install cargo-nextest` once if you have not. While you
work, one package or one test is quicker: `cargo nextest run -p <package> <test name>`, or `node --test
scripts/verify.test.mjs` for one script. Native code under `native/` is formatted by hand; never run `cargo fmt` there.

Read the exit code. A check is green only at exit 0.

A local test run never touches your own keychain or credential store. Every crate whose tests link `seq-vault` (also
through a dev-dependency) switches on its `testing` feature in its dev-dependencies, and only there
(`crates/seq-guards/tests/vault_isolation.rs` checks both), and in such a
build any store that would be the OS credential store is a throwaway test-only store instead: one private folder per
test process (`seq-vault-test-store-...` in the temp folder, owner-only, removed when the process exits). Nothing is set
in the environment, so a `SEQUENCE_DEBUG_PROFILE` you set yourself still wins. Only `SEQUENCE_TEST_OS_KEYRING=1` keeps
the real store, and only CI's `rust-macos` job sets it, for the tests it runs against the runner's keyring on purpose.
On macOS, `node scripts/keychain-probe.mjs -- cargo nextest run ...` runs any test command with the Keychain's entry
points intercepted (answered in place, never reached) and fails, naming the test, on any call;
`node scripts/keychain-probe.mjs --self-test` proves it catches one. A test's child started through `/bin/sh` is not
covered: macOS drops the probe there.

The switch never ships. A release build of the app, seqd or seq-node refuses to compile with it (a const assertion on
`seq_vault::TEST_SWITCH`), so `cargo test --release` of a package that builds one of those binaries fails by design;
every release flow (`release.yml`, `scripts/release-local.sh`, `scripts/release.mjs`, `scripts/release-linux-node.sh`)
also runs `node scripts/test-switch-check.mjs` on each binary before it packs it, and a script test finds every pack
command and fails on one without the check before it. A
debug binary a test build leaves behind (`native/target/debug/sequence` after `cargo nextest run`) has the switch on: run
from there, it keeps its secrets in the throwaway store, not your keychain. A debug build of the app opens only a
throwaway profile: started without `SEQUENCE_DEBUG_PROFILE` set to a folder, it says so and exits before it opens a
store or the keychain (`sequence --help` lists the flags and variables). A release build
(`cargo build --release --manifest-path native/Cargo.toml -p sequence`) runs against your own profile and keychain.

seq-peer's `local-relay-ca` feature (the app's and seq-shell's pass it through) lets a debug build trust a relay root
the run gives it, for a relay on this machine. It never ships either: its module does not compile without debug
assertions; the app and seq-node assert it off in release; no manifest turns it on outside `[features]` and
dev-dependencies, and the shipped builds resolve without it; no release-like profile turns debug assertions on; and
`test-switch-check.mjs` fails on its marker too (`crates/seq-guards/tests/local_relay_ca.rs`).

## Commits and pull requests

- Small commits, each one buildable, with a message that says what changed and why in plain words.
- Comments, docs, commit messages and pull request text describe the behaviour and its reason, never who asked; sample
  people and workspaces get invented names (`no_person` in `crates/seq-guards` checks it).
- Stage files by name. Keep unrelated files, generated output and local config out of the commit.
- No secrets anywhere: keys and tokens live in environment variables or the OS credential store, never in a file, a
  commit, a log or a fixture. `node scripts/public-audit.mjs` lists anything that looks like one.
- Title a pull request `type(scope): what changes, in plain words`: `fix(chat): tool groups stay put while a run
  streams`, `feat(sync): threads reach every computer on the account`. The type is fix, feat, perf, test, ci, docs,
  refactor or chore; the scope is the area it changes (app, chat, files, preview, sync, devices, pilots, core, daemon,
  providers, peer, mcp, ci, site). One problem per pull request.
- Fill in the pull request template, in its order: TL;DR (what changes for the person), Problem (what they saw), Cause
  (the why you proved), Change, Scope (what it touches and what it leaves alone), Before and after (screenshots for UI,
  light and dark; numbers for speed; the steps for behaviour) and Verification (the test that failed first, the
  commands and their exit codes, what you did not verify). Problem and Cause may be left out of a feat, docs, ci, test,
  refactor or chore. No attribution footer, and no real person's, machine's or workspace's name: write the problem any
  person using Nova hits. The `pr` workflow (`scripts/pr-shape.mjs`) checks the title, the sections and the names
  (by `no_person`'s rules) and runs again when you edit them.
- Keep the branch current with `main` and resolve conflicts on your side. A maintainer merges once `checks` is green
  and the review is done.

## Screenshots

CI makes a pull request's screenshots; nobody uploads images by hand. In the "Before and after" section of the pull
request, name what to shoot in a fenced block marked `shots`, one per line:

```shots
101
i-onboarding-name
tests/fixtures/shots/home.txt
```

- A scene id is what `sequence --scene` takes. A path is a real-app script: a `.txt` file in the repository holding the
  steps `native/app/src/script.rs` lists. CI runs it in a throwaway profile with the fake CLIs, once per theme, and
  sets the theme itself, so leave `theme` out of the script. Every `shot <name>` in it becomes one shot.
- CI renders each shot at the pull request's base and at its head, light and dark, at the default window size, and
  posts one comment with a before and after table per shot. It updates that comment on every push, and when you change
  the block. At most 8 lines; a line that is neither a scene id nor a script path fails the `shots` check with the line.
- A pair whose before and after are the same bytes says "no difference" instead of the after: the change drew nothing
  new there. A scene draws its own sample data, so it shows a change only where the scene itself draws it.
- A scene is drawn in tiles the window's size. Each render also draws one chat scene again in quarter tiles, and the two
  must match away from the tile edges, or the `shots` check fails: a tile drawn unlike its neighbours (a seam) moves
  with the edges. Its control draws the scene with no settling frames, the way a seam was made, and must find one.
- The `shots` check is not required to merge. It renders on GitHub's Windows runner with its software renderer, which
  the comment says too. Text is drawn by Windows there, so glyph edges differ a little from a Mac's.
- The images live at `refs/shots/pr-<number>`, outside the branch list, and the comment links them by commit. A pull
  request that closes without merging has them deleted; a merged one keeps them.
- A fork works the same way: the workflow that runs your code can only read, and a second one, which never runs it,
  stores the images and writes the comment (`scripts/pr-shots.mjs`).

## Code of conduct

This project follows the [Contributor Covenant 2.1](CODE_OF_CONDUCT.md). Be kind, assume good faith, keep feedback about
the work.

## Security

Found a vulnerability? Don't open a public issue: see [SECURITY.md](SECURITY.md).
