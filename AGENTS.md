<!-- audience: public -->
# AGENTS.md: Nova

Instructions for a coding agent (and the person running it) working in this repository. Read this file, then
`docs/INDEX.md`, then `CONTRIBUTING.md`; `docs/USING.md` says what the app does for the person using it.

**What to trust:** the code and its tests first, then this file. Every other doc is reference that may be stale: check
it against the code, and fix a doc you find wrong in the same change.

## Layout

```
crates/core           event protocol, runner, approvals, store, context packing
crates/daemon         `seqd`: run, mcp-approve, mcp, accounts, usage, clis, demo
crates/seq-providers  Session trait (prompt, steer, interrupt, respond, fork, close);
                      drivers: claude.rs (stream-json), codex.rs (app-server), acp.rs (agent-client-protocol)
crates/seq-accounts   accounts per provider, isolated config homes, thread pins, sign-in status
crates/seq-usage      usage ingest, dedupe, limits, pricing, rollups
crates/seq-clis       detect the agent CLIs, install method, latest version, update and rollback
crates/seq-mcp        the MCP harness server
crates/seq-shell      the app's logic behind its windows: the Api the GPUI shell calls, its events, the runtime
crates/seq-sync       device sync of the memory op log between a person's computers; no network code of its own
crates/seq-http-bridge  Streamable HTTP MCP client for HTTP connectors (app process only)
crates/seq-corpus-net the sealed corpus channel between computers: access grants, capped search, paged reads
crates/seq-id         the optional account registry (coordination, never data); `seq-idd` serves it over HTTP
crates/seq-idd        `seq-idd`: the account registry served over HTTP on loopback
crates/seq-peer       peer group chats: signed envelopes, sessions, files, end-to-end sealing, transports
crates/seq-relay      `seq-relay`: a small self-hostable relay for peer chats (stores nothing)
crates/seq-vault      this machine's own secrets in the OS credential store; never a file, no network
crates/seq-guards     source scans that enforce the rules below
native/               the app: the GPUI shell (`sequence`), its kit, scenes and data crates
tests/fixtures        fake-agent, fake-bins/ (fake-claude, fake-codex, fake-acp), usage and http fixtures
docs/CORE-API.md      the JSON shapes and command/event names the app codes against
docs/CODEMAP.md       one line per crate, module and script
```

## Commands

A pull request to `main` must pass the `checks` job of `.github/workflows/ci.yml`. Before you push, run
`node scripts/verify.mjs touched`: only the lines below your diff reaches, one at a time, sized to the machine (on the Mac it skips clippy:
CI runs it; `--clippy` forces it). Then push
and let CI gate: a pull request runs what the change reaches, and a push to main runs everything. Each line marked
`ci:` is what one of its jobs runs; run one by hand only to chase a failure.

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

- CI also runs a secret scan (gitleaks, `.gitleaks.toml`). Never add a real key to get past it.
- A pull request's title is `type(scope): what changes` and its body follows `.github/pull_request_template.md`
  (TL;DR, Problem, Cause, Change, Scope, Before and after, Verification), with no attribution footer; the `pr` workflow
  checks both (CONTRIBUTING.md).
- Run the native tests with nextest: each test gets its own process, and the motion tests need that.
- Never `cargo fmt` under `native/`: it is hand-formatted and source-reading tests break.
- Prove a change in the real app with `.claude/skills/verify-nova/SKILL.md`: launch, doctor, drive, shots, cleanup.

## Hard rules

1. **No secrets.** Never write a key, token or password into a file, commit, fixture, log or prompt. Secrets live in
   environment variables or the OS credential store. `node scripts/public-audit.mjs` lists anything key-shaped.
2. **Never skip the hooks.** No `--no-verify`, no `HK=0`.
3. **A fix starts with a test that fails.** Write it, watch it fail, then fix. New behaviour comes with a test that
   fails without it.
4. **Never weaken a test.** Do not delete, skip, `#[ignore]` or loosen an assertion to pass. A wrong expectation is fixed
   in its own commit with a comment saying why.
5. **Fake binaries only.** Tests and captures never use a real `claude`, `codex`, account, token or network. Add
   behaviour to `tests/fixtures/fake-bins/` instead. HTTP goes through `seq_clis::Http`; tests use an in-memory fake.
6. **Vendor terms.** Plans attach only by spawning the vendor CLI. No code reads, parses, copies or sends a CLI's
   credential files, keychain items or tokens; sign-in status comes from the CLI's own status command or a file's
   existence (`crates/seq-guards/tests/tos_lint.rs`, `crates/seq-guards/tests/no_token_reads.rs`). One account per
   run; no automatic rotation across accounts. Never rewrite a CLI's own config. Never run `sudo`.
7. **Fail closed.** Unreachable UI or harness means deny. Unknown models are unpriced, never $0.
8. **Contract first.** Backend JSON follows `docs/CORE-API.md`; change the doc and the code in the same commit (core
   tests compile the doc).
9. **Keep layers apart.** `core` and every `seq-*` crate stay free of the app shell.
10. **Simplest thing that works.** Reuse before writing new; no abstraction, dependency, option or file the task did
    not need. Comments only for a short "why".
11. **UI work** follows the brand book, `docs/brand/concepts/good-company/BRAND.md`, and its tokens in
    `docs/brand/concepts/good-company/tokens.json`. `docs/design/TOKENS.md` lists every token the kit has: its name,
    its value and what it is for. Use one; never a raw colour, size or duration in a screen.
    Shoot every touched scene light and dark and look at both. No middle dot characters (U+00B7) in code, docs or
    copy; separators render as a gap.
12. **Real-app runs** use `SEQUENCE_DEBUG_PROFILE=<dir>` and an isolated `SEQUENCE_DATA`, never your own data.

## Budgets

`seqd` stays under 6 MiB (7 MiB on Windows MSVC), a hard gate (`node scripts/check-footprint.mjs`), with no network code
(`crates/seq-guards/tests/guards.rs`). Idle app memory under 70 MB, demo delegation under 250 ms, usage summary under
100 ms. Never slow a hot path to save bytes.
