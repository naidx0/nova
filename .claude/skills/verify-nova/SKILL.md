---
name: verify-nova
description: "Verify Nova changes before a PR. Run the affected Rust and Connect routes, exercise Electron with isolated fake CLIs, inspect light and dark captures and report exactly what passed."
---

# Verify Nova

Start in the repo root. Read [the feature map](features/README.md). Pick the behavior that changed and its refusal case. Reproduce a bug on the old implementation first. Commit the regression by path, record its failing assertion, then commit the fix. Do not edit tracked files during verification.

## Check the build and the scope

1. Record `git status --short`, `git rev-parse HEAD` and `git ls-remote origin refs/heads/main`. Fetch a missing base object. Use that live SHA for BASE below. Check the diff from its merge base.
2. Run `node scripts/lint-traps.mjs --strict` and `node scripts/verify.mjs touched --checks small --base BASE`. Add `--clippy` on macOS. Read the report for skipped and cached steps. The small pass omits the Rust and desktop test suites.
3. For shared Rust or desktop work, run `node scripts/verify.mjs touched --base BASE` for the affected suites. Run the route proof below for changes to device identity, ownership, approvals, transport, RPCs or sign-in. Run heavy checks one at a time on memory-constrained machines.
4. Record each actual command, OS, SHA, exit code and log location. Save full output before searching it. In PowerShell read `$LASTEXITCODE` immediately, in sh read `$?`. A timeout, empty selection or skipped platform is a gap. Inspect the first failing assertion before any cleanup errors. Reproduce once before treating a failure as intermittent.

On Windows check the shell used by the script suite. The installer fixtures require Git for Windows' `sh`, `bash` and `shasum`. If `sh` is missing or `bash` resolves to the WSL launcher, use a fresh PowerShell process with this process-local path for the verification command. Adjust the Git installation folder as needed. Keep the fake utilities ahead of the system ones inside the test.

```powershell
$env:Path = "C:/Program Files/Git/usr/bin;C:/Program Files/Git/usr/bin/core_perl;C:/Program Files/Git/mingw64/bin;" + $env:Path
node --test --test-concurrency=1 scripts/install-desktop.test.mjs scripts/release-local.test.mjs
```

## Store changes

Run the migration tests even if the store library tests passed. The small gate compares `SCHEMA_VERSION` in `crates/core/src/store.rs` with the pin in `crates/core/tests/store_migrate.rs`. Update the pin and migration history together on each bump.

```sh
cargo nextest run --locked --no-tests fail -p sequence-core --test core_suite -E 'test(/^store_migrate::/)'
```

## Rust and Connect

Use [Linked computers](features/computers.md) and [Pilots](features/pilots.md) to check both sides. Run these commands separately. Cargo nextest must be installed. Use the committed lockfile and fake agents. The device restart case also needs a Unix run to exercise the duplicate descriptor guard. A successful Windows run cannot cover it.

```sh
cargo nextest run --locked --no-fail-fast --no-tests fail -p seq-bridge
cargo nextest run --locked --no-fail-fast --no-tests fail -p seq-shell --lib -E 'test(/^(account::tests::|instance::|peers::(devices|sync|env)::|live::tests::machines::|v2_bridge::|new_project::tests::)/)'
cargo nextest run --locked --no-fail-fast --no-tests fail -p seq-peer --test peer_suite -E 'test(/^device_links::/)'
cargo nextest run --locked --no-fail-fast --no-tests fail -p seq-mcp --test mcp_suite -E 'test(/^machines_tool::/)'
cargo nextest run --locked --no-fail-fast --no-tests fail -p seq-sync
node --test --test-concurrency=1 "deploy/nova-connect/test/*.test.mjs"
```

Read the nextest summary and the actual cases run. A nonempty combined selection can still miss one module. Check for device restart, remote Pilot dispatch, offline refusal, revocation, question delivery and replay in the logs. For an absent group, inspect `cargo nextest list --locked -p seq-shell --lib` and rerun the affected group separately. Check the RPC name and payload from desktop through the bridge to the owning engine against `docs/CORE-API.md`. A shell-only pass cannot establish that a desktop action is wired.

With dependencies installed by `npm ci --prefix desktop`, run in `desktop/` and return to the repo root afterwards.

```sh
node --import tsx --test --test-concurrency=1 test/pairing.test.tsx test/connect_ui.test.tsx test/fleet_diag.test.tsx test/remote_thread.test.tsx test/pilot_live.test.tsx
```

## Launch and inspect Electron

Run `node scripts/desktop-check.mjs`. It selects this checkout's target directory, builds and tests the renderer, builds the engine pair, runs the desktop bridge tests and launches the capture. Check the last completed stage. If an earlier stage fails, record it separately. For an isolated capture after fixing a scene, rebuild first.

```sh
cargo build --locked --target-dir target -p seq-bridge -p sequence-daemon
npm run build --prefix desktop
node --test crates/seq-bridge/tests/desktop.mjs
npm run capture --prefix desktop
```

The Playwright driver in `desktop/test/capture.mjs` creates a temporary world using `.claude/skills/verify-nova/verify-nova.mjs` and fake CLIs. Keep the isolated debug profile, data directory, home, vault and ephemeral ports. Never use a personal profile, production Connect, real account, external repository or live provider. Start a fresh run after a crash. Retain the first error, failure screenshot and any partial evidence before retrying. Only clean resources that run created.

Inspect every fresh light and dark image in `target/proof/desktop/shots/`. Check the changed state, keyboard focus, blocked action and recovery. Exercise actual window widths on both sides of responsive breakpoints as well as pane widths. At 1150 and 1000 pixels check the transcript edge and composer alignment. Distinguish a rendered panel, a mocked RPC, a two-engine test and a physical device test in the report.

## Keep this skill current

Update the matching recipe and evidence when a route changes. Run `node --test .claude/skills/verify-nova/check-map.test.mjs`. The old step files under `scripts/` describe a retired UI. Keep the shared fake-world helper for Electron. Never use an old step file as proof of current behavior.
