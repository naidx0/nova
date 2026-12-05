<!-- audience: public -->
# AGENTS.md: Nova

Nova is a desktop app (the GPUI shell under `native/`) over Rust crates (`crates/`) that run and supervise coding-agent
CLIs. `docs/CODEMAP.md` says where each crate, module and script lives; `docs/CORE-API.md` is the JSON contract the app
codes against. Trust the code and its tests over any doc, and fix a doc you find wrong in the same change.

## Commands

A pull request to `main` must pass the `checks` job of `.github/workflows/ci.yml`. Each line marked `ci:` is what one of
its jobs runs. Run the lines that cover your change; while you work, one package or test is quicker
(`cargo nextest run -p <package> <test>`, `node --test scripts/<name>.test.mjs`).

```
sh scripts/setup-dev.sh                                               # once per checkout
cargo fmt --all -- --check                                            # ci: lint
cargo clippy --workspace --all-targets --locked -- -D warnings        # ci: lint; and rust-macos, rust-windows
node --test 'scripts/*.test.mjs'                                      # ci: scripts (Python with pyyaml and pillow)
npm ci --prefix site && npm run build --prefix site                   # ci: site, then node --test site/tests site-nova/tests
python -m pytest tools/fidelity/tests -q                              # ci: fidelity
TLA2TOOLS=<tla2tools.jar> node scripts/formal-check.mjs               # ci: formal
node scripts/deps-check.mjs                                           # deps.yml (not required)
cargo nextest run --workspace --locked                                # ci: rust; and rust-macos (cargo test --workspace also works)
cargo nextest run --locked --manifest-path native/Cargo.toml --workspace --no-run  # ci: macos, windows (the app and the tests)
cargo nextest run --locked --manifest-path native/Cargo.toml --workspace  # ci: macos; and windows-tests.yml (not required)
cargo clippy --locked --manifest-path native/Cargo.toml --workspace --all-targets -- -D warnings  # ci: native-clippy (Windows)
python3 native/tools/bundle_macos_test.py                             # ci: macos
cargo build --release -p sequence-daemon                              # target/release/seqd
SEQUENCE_DEBUG_PROFILE="$(mktemp -d)" cargo run --manifest-path native/Cargo.toml -p sequence  # dev loop (a debug build opens only a throwaway profile)
sequence --scene <id> --theme light|dark --shot <png>                 # render one screen (build with --features shot)
```

Prove a change to a screen or flow in the real app with `.claude/skills/verify-nova/SKILL.md`.

## Rules no check catches

Cite a rule by its name (`AGENTS.md "Fail closed"`), never its number.

- **Test first.** A fix starts with a test you watched fail; new behaviour comes with a test that fails without it.
  Never delete, skip or loosen an assertion to pass: a wrong expectation is fixed in its own commit saying why.
- **Fake binaries only.** Tests and captures never run a real `claude`, `codex`, account, token or network: add what
  you need to `tests/fixtures/fake-bins/`. HTTP goes through `seq_clis::Http`, faked in memory in tests.
- **Vendor terms.** Plans attach only by spawning the vendor CLI. No code reads, copies or sends a CLI's credentials,
  keychain items or tokens, or rewrites its config; sign-in status comes from the CLI itself. One account per run, never
  rotated automatically. Never run `sudo`.
- **Fail closed.** An unreachable UI or harness means deny. An unknown model is unpriced, never $0.
- **Contract first.** Backend JSON follows `docs/CORE-API.md`: change the doc in the same commit as the code.
- **Simplest thing that works.** Reuse before writing new; add no abstraction, dependency, option or file the task did
  not need. Comments say a short why.
- **UI.** Follow the brand book (`docs/brand/concepts/good-company/BRAND.md`) and use a token from
  `docs/design/TOKENS.md`, never a raw value. Shoot every touched scene light and dark and look at both.
- **Budgets.** `seqd` under 6 MiB (7 MiB on Windows MSVC; `node scripts/check-footprint.mjs`), idle app memory under
  70 MB, demo delegation under 250 ms, usage summary under 100 ms. Never slow a hot path to save bytes.

Everything else is checked for you, and a failure says how to fix it: `crates/seq-guards` (layers, secrets in the
vault, credential reads, raw UI values, middle dots, native/ is never formatted), gitleaks and the git hooks (keys,
authorship; never skip them), and the `pr` workflow (pull request title and body).
