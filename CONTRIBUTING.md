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

It makes a project-local Python venv for the script tests, builds `seqd` once and installs the git hooks (`hk.pkl`).
Build and run commands are in `README.md` and `RUN.md`.

## Make the change

1. Branch from `main`: `git switch -c fix/<what>`.
2. **A fix starts with a test that fails.** Write it, run it, see it fail for the reason you expect, then make the
   smallest change that turns it green. New behaviour comes with a test that fails without it.
3. Never weaken a test to get green: no deleting, skipping, `#[ignore]` or loosening an assertion. If a test is wrong,
   fix its expectation in its own commit and say why.
4. Tests use the fake CLIs in `tests/fixtures/fake-bins/`. Never a real `claude`, `codex`, account, token or network.
5. Touching UI? Render the scene light and dark and look at both before you ask for review:
   `sequence --scene <id> --theme light --shot light.png` (built with `--features shot`). Attach the shots to the PR.

## Run the gates

The gate picks the checks your diff needs and names every check it skipped:

```sh
node scripts/verify.mjs touched --base "$(git merge-base HEAD origin/main)"
```

For a quicker loop while you work:

```sh
node scripts/verify.mjs test <package> [test name]   # one package's tests
node --test scripts/<name>.test.mjs                  # one script's tests
```

`git push` runs the same gate through the pre-push hook. Do not skip it (`--no-verify`, `HK=0`): a pull request whose
gate was skipped is closed. Native code under `native/` is formatted by hand; never run `cargo fmt` there.

Read the exit code. A gate is green only at exit 0.

## Commits and pull requests

- Small commits, each one buildable, with a message that says what changed and why in plain words.
- Stage files by name. Keep unrelated files, generated output and local config out of the commit.
- No secrets anywhere: keys and tokens live in environment variables or the OS credential store, never in a file, a
  commit, a log or a fixture. `node scripts/public-audit.mjs` lists anything that looks like one.
- The pull request says what changed, why, how you tested it (the gate command and its result), and what a reviewer
  should look at first. UI changes carry light and dark shots.
- Keep the branch current with `main` and resolve conflicts on your side. A maintainer merges once the gate is green
  and the review is done.

## Code of conduct

This project follows the [Contributor Covenant 2.1](https://www.contributor-covenant.org/version/2/1/code_of_conduct/).
Be kind, assume good faith, keep feedback about the work. Report a problem to the maintainers through a private GitHub
security advisory on this repository or by opening an issue that asks for a private contact.

## Security

Found a vulnerability? Do not open a public issue. Use GitHub's private vulnerability reporting on this repository.
