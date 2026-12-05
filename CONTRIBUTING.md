# Contributing to Nova

Thanks for helping. This page is the process; `AGENTS.md` has the commands and the rules your coding agent follows, and
they apply to you too.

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
You need Rust through rustup, Node 20 or newer and Python 3.10 or newer; on Windows the setup script installs them.
Keep the checkout out of OneDrive, whose sync locks `target`.

## Make the change

Branch from `main`, follow `AGENTS.md` (a fix starts with a failing test; tests use the fake CLIs in
`tests/fixtures/fake-bins/`), and run the lines of its command list that cover your change. A check is green only at
exit 0. `.github/workflows/ci.yml` is the record of what runs on a pull request and when a job is skipped
(`scripts/ci-changes.mjs` decides that from the tree).

Not run on GitHub, each by name:

- `tools/anatomy`'s test imports a kit that is not in this tree.
- `tools/poke`'s tests skip everywhere but macOS: `node --test tools/poke/*.test.mjs` on a Mac.
- The site's `browser.test.mjs` reads parts of the landing that load late on the slower runner. It passes on a Mac:
  `node --test site/tests/browser.test.mjs` after the build.

A local test run never touches your own keychain: test builds keep secrets in a throwaway store, and a release build
refuses to compile with that switch (`crates/seq-guards/tests/vault_isolation.rs`, `scripts/test-switch-check.mjs`).
On macOS, `node scripts/keychain-probe.mjs -- cargo nextest run ...` fails, naming the test, on any Keychain call.
A debug build of the app opens only a throwaway profile (`SEQUENCE_DEBUG_PROFILE`); a release build runs against your
own profile and keychain.

## Commits and pull requests

- Small commits, each one buildable, with a message that says what changed and why in plain words. Stage files by name.
- Comments, docs, commit messages and pull request text describe the behaviour and its reason, never who asked; sample
  people and workspaces get invented names.
- Title a pull request `type(scope): what changes, in plain words` and fill in `.github/pull_request_template.md`. The
  `pr` workflow (`scripts/pr-shape.mjs`) checks the title, the sections and the names, and says what is missing.
- Keep the branch current with `main` and resolve conflicts on your side. A maintainer merges once `checks` is green
  and the review is done.

## Screenshots

CI makes a pull request's screenshots; nobody uploads images by hand. In the "Before and after" section, name what to
shoot in a fenced block marked `shots`, one per line, at most 8:

```shots
101
i-onboarding-name
tests/fixtures/shots/home.txt
```

A line is a scene id (what `sequence --scene` takes) or a real-app script: a `.txt` file holding the steps
`native/app/src/script.rs` lists, without a `theme` step. CI renders each at the base and the head, light and dark, and
posts one before and after comment that it updates on every push (`scripts/pr-shots.mjs`). The `shots` check is not
required to merge; it renders on GitHub's Windows runner, so glyph edges differ a little from a Mac's.

## Code of conduct

This project follows the [Contributor Covenant 2.1](CODE_OF_CONDUCT.md). Be kind, assume good faith, keep feedback about
the work.

## Security

Found a vulnerability? Don't open a public issue: see [SECURITY.md](SECURITY.md).
