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
crates/seq-shell      the app's logic behind its windows: the Api the desktop bridge calls, its events, the runtime
crates/seq-sync       device sync of the memory op log between a person's computers; no network code of its own
crates/seq-http-bridge  Streamable HTTP MCP client for HTTP connectors (app process only)
crates/seq-corpus-net the sealed corpus channel between computers: access grants, capped search, paged reads
crates/seq-id         the optional account registry (coordination, never data); `seq-idd` serves it over HTTP
crates/seq-idd        `seq-idd`: the account registry served over HTTP on loopback
crates/nova-model     what the native window shows and can ask for; plain types, no window, no network
crates/nova-link      starts or joins the engine for the native window and speaks nova-model's types
app/                  the native window (StencilKit, its own workspace on a pinned nightly); rules in app/DESIGN.md
crates/seq-peer       peer group chats: signed envelopes, sessions, files, end-to-end sealing, transports
crates/seq-relay      `seq-relay`: a small self-hostable relay for peer chats (stores nothing)
crates/seq-remote   the phone page's encrypted link; desktop/go
crates/seq-vault      this machine's own secrets in the OS credential store; never a file, no network
crates/seq-guards     source scans that enforce the rules below
crates/seq-bridge     authenticated desktop WebSocket and Rust engine startup
desktop/              Electron host and sandboxed React client; desktop/src/theme.css holds every UI token
docs/brand/v2/        the app's brand book (BRAND.md) and its tokens (tokens.json, equal to theme.css)
tests/fixtures        fake-agent, fake-bins/ (fake-claude, fake-codex, fake-acp), usage and http fixtures
docs/CORE-API.md      the JSON shapes and command/event names the app codes against
docs/CODEMAP.md       one line per crate, module and script
```

## Commands

Before pushing, commit and run `node scripts/lint-traps.mjs --strict` and
`node scripts/verify.mjs touched --checks small --base <verified-main-sha>` (verify with `git ls-remote origin refs/heads/main`).
This includes affected guards. Omit `--checks small` to include affected Rust and desktop suites. On macOS add
`--clippy` for local clippy. PRs must pass `checks` in `.github/workflows/ci.yml` for affected jobs. Main runs all jobs.

```
sh scripts/setup-dev.sh                                               # once per checkout
cargo fmt --all -- --check                                            # ci: lint
cargo clippy --workspace --all-targets --locked -- -D warnings        # ci: lint; and rust-macos, rust-windows
node --test 'scripts/*.test.mjs'                                      # ci: scripts (Python with pyyaml and pillow)
node --test 'deploy/nova-connect/test/*.test.mjs'                     # ci: scripts (the Nova Connect Worker)
npm ci --prefix site && npm run build --prefix site                   # ci: site, then node --test site/tests site-nova/tests
TLA2TOOLS=<tla2tools.jar> node scripts/formal-check.mjs               # ci: formal
node scripts/deps-check.mjs                                           # deps.yml (not required)
cargo nextest run --workspace --locked                                # ci: rust; and rust-macos (cargo test --workspace also works)
cargo build --locked -p seq-bridge -p sequence-daemon                  # the engine pair the desktop app starts
npm ci --prefix desktop && npm run build --prefix desktop && npm test --prefix desktop  # ci: electron-windows
node scripts/desktop-check.mjs                                        # ci: electron-macos (install, build, tests, bridge, capture)
npm run capture --prefix desktop                                      # isolated light and dark launch
npm start --prefix desktop                                            # Windows also has Nova-Electron.cmd
```

- CI also runs a secret scan (gitleaks, `.gitleaks.toml`). Never add a real key to get past it.
- A pull request's title is `type(scope): what changes` and its body follows `.github/pull_request_template.md`
  (TL;DR, Problem, Cause, Change, Scope, Before and after, Verification), with no attribution footer; the `pr` workflow
  checks both (CONTRIBUTING.md).
- Before opening a PR, set `PR_TITLE` and `PR_BODY` and run `node scripts/pr-shape.mjs` to check the 100-character
  title limit and required sections.
- In Node tests, canonicalize temporary directories with `realpathSync` when creating them. On macOS `/var` resolves
  to `/private/var`.
- The desktop proof uses the isolated world from `.claude/skills/verify-nova/`. Inspect every image under `target/proof/desktop/shots/`.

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
11. **UI work** follows the v2 brand book, `docs/brand/v2/BRAND.md` (Geist and Geist Mono, neutral light and dark
    surfaces, violet only for what needs a person, the ten Pilot shapes and three colours, motion and spacing), and
    `.claude/skills/nova-design/SKILL.md`. Use the CSS tokens in `desktop/src/theme.css`, never a raw value;
    `docs/brand/v2/tokens.json` mirrors them (`scripts/brand-v2.test.mjs`). The site follows the same v2 brand; its
    own tokens are `site/src/brand/brand.css`, whose neutral steps `site/tests/brand.test.mjs` keeps equal to the app's.
    Shoot every touched scene light and dark and look at both. No middle dot characters (U+00B7) in code, docs or
    copy; separators render as a gap.
12. **Real-app runs** use `SEQUENCE_DEBUG_PROFILE=<dir>` and an isolated `SEQUENCE_DATA`, never your own data.

## Budgets

`seqd` stays under 6 MiB (9 MiB on Windows MSVC), a hard gate (`node scripts/check-footprint.mjs`), with no network code
(`crates/seq-guards/tests/guards.rs`). Idle memory reference on Windows is about 177 MB for Electron's Chromium
processes and 6.3 MB for the Rust bridge. Measure both separately. Keep demo delegation under 250 ms and usage
summary under 100 ms. Never slow a hot path to save bytes.

## Desktop checks

Desktop checks and the Windows debug launcher build into this checkout's `target/debug`, where both the
headless tests and Electron look for the bridge. Other Cargo steps can use `CARGO_TARGET_DIR`.

```sh
cargo nextest run --locked -p seq-bridge --no-run
cargo nextest run --locked -p seq-bridge
node scripts/desktop-check.mjs
```

`npm run build --prefix desktop` runs `tsc --noEmit` and fails when the launch chunk passes its 380 KB budget
(`desktop/vite.config.ts`).
