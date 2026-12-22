// Run: node --test scripts/ci-workflow.test.mjs
// The CI workflows (.github/workflows/*.yml) checked as data, since actionlint is not installed here: each file parses (PyYAML:
// on Windows the python on PATH has it; on macOS and Linux sh scripts/setup-dev.sh puts it in .venv-dev), has only keys the
// workflow syntax knows, pins every action to a commit and never puts an event field straight into a shell line. The public
// repository's CI is one workflow, ci.yml, on every pull request and push to main, with one `checks` job to require; release.yml
// runs by hand. Also the two helpers scripts/audit-gate.mjs (fail on high or critical only) and scripts/ci-summary.mjs.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { cvss3Score, severityOf, gate } from "./audit-gate.mjs";
import { failedSteps, summary } from "./ci-summary.mjs";
import { TARGETS } from "./ci-changes.mjs";
import { load } from "./yaml.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const WF = path.join(ROOT, ".github", "workflows");
test("a workflow test run without PyYAML names the commands that give it", () => {
  assert.throws(() => load(path.join(WF, "ci.yml"), process.execPath), (e) => {
    assert.match(e.message, process.platform === "win32" ? /python -m pip install pyyaml/ : /run sh scripts\/setup-dev\.sh, then \. \.venv-dev\/bin\/activate/);
    return true;
  });
});
// Here, in the private repository, the public tree's workflows are derived as scripts/public-tree.mjs writes them: the files
// under public/.github/workflows replace their path, and public/tree.json leaves some out. In the public tree itself (no
// public/ folder) they are just .github/workflows.
const PUBLIC = path.join(ROOT, "public");
const PUBLIC_WF = path.join(PUBLIC, ".github", "workflows");
const yml = (d) => (fs.existsSync(d) ? fs.readdirSync(d).filter((f) => /\.ya?ml$/.test(f)) : []);
function publicWorkflows() {
  if (!fs.existsSync(PUBLIC)) return new Map(yml(WF).map((f) => [f, path.join(WF, f)]));
  const out = (JSON.parse(fs.readFileSync(path.join(PUBLIC, "tree.json"), "utf8")).exclude ?? []).map((e) => e.path);
  const m = new Map(yml(WF).filter((f) => !out.includes(`.github/workflows/${f}`)).map((f) => [f, path.join(WF, f)]));
  for (const f of yml(PUBLIC_WF)) m.set(f, path.join(PUBLIC_WF, f));
  return m;
}
const PUB = publicWorkflows();
/** A public workflow as the public tree has it: here, with public/tree.json's public-only edits of that file applied. */
function loadPublic(f) {
  const file = PUB.get(f);
  if (!fs.existsSync(PUBLIC) || file.startsWith(PUBLIC_WF)) return load(file);
  let text = fs.readFileSync(file, "utf8");
  for (const e of JSON.parse(fs.readFileSync(path.join(PUBLIC, "tree.json"), "utf8")).edits ?? []) {
    if (e.file !== `.github/workflows/${f}` || e.from === undefined) continue;
    assert.ok(text.includes(e.from), `tree.json edit of ${f} still matches`);
    text = text.replace(e.from, e.to);
  }
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "ci-workflow-"));
  try { fs.writeFileSync(path.join(tmp, f), text); return load(path.join(tmp, f)); } finally { fs.rmSync(tmp, { recursive: true, force: true }); }
}
// Every workflow file this checkout holds: its own and, here, the public ones.
const all = [...yml(WF).map((f) => ({ f, p: path.join(WF, f) })), ...yml(PUBLIC_WF).map((f) => ({ f: `public/${f}`, p: path.join(PUBLIC_WF, f) }))];
const files = all.map((x) => x.f);
const wfPath = (f) => all.find((x) => x.f === f).p;
const TOP = new Set(["name", "run-name", "on", "permissions", "env", "defaults", "concurrency", "jobs"]);
const JOB = new Set(["name", "needs", "if", "runs-on", "permissions", "environment", "concurrency", "outputs", "env", "defaults", "steps", "timeout-minutes", "strategy", "continue-on-error", "container", "services", "uses", "with", "secrets"]);
const STEP = new Set(["id", "if", "name", "uses", "run", "working-directory", "shell", "with", "env", "continue-on-error", "timeout-minutes"]);
const steps = (doc) => Object.entries(doc.jobs).flatMap(([job, j]) => (j.steps ?? []).map((s, i) => ({ job, i, s })));

test("every workflow parses and uses only the keys of the workflow syntax", () => {
  assert.ok(files.length >= 2, "ci.yml and release.yml");
  for (const f of files) {
    const doc = load(wfPath(f));
    for (const k of Object.keys(doc)) assert.ok(TOP.has(k), `${f}: unknown top-level key ${k}`);
    assert.ok(doc.on && doc.jobs, `${f}: on and jobs`);
    for (const [name, j] of Object.entries(doc.jobs)) {
      for (const k of Object.keys(j)) assert.ok(JOB.has(k), `${f} ${name}: unknown job key ${k}`);
      assert.ok(j["runs-on"] && Array.isArray(j.steps) && j.steps.length, `${f} ${name}: runs-on and steps`);
      for (const n of [j.needs ?? []].flat()) assert.ok(doc.jobs[n], `${f} ${name}: needs ${n}, which is not a job`);
    }
    for (const { job, i, s } of steps(doc)) {
      for (const k of Object.keys(s)) assert.ok(STEP.has(k), `${f} ${job} step ${i + 1}: unknown step key ${k}`);
      assert.ok(!!s.uses !== !!s.run, `${f} ${job} step ${i + 1}: exactly one of uses and run`);
      if (s.uses && !s.uses.startsWith("./")) assert.match(s.uses, /@[0-9a-f]{40}$/, `${f} ${job} step ${i + 1}: ${s.uses} is pinned to a commit`);
      // Script injection: an event field (a branch name, a title) goes through env, never straight into a shell line.
      if (s.run) assert.doesNotMatch(s.run, /\$\{\{\s*github\.(event|head_ref|base_ref)/, `${f} ${job} step ${i + 1}: an event field in a run line`);
    }
    // Expressions are balanced.
    const text = fs.readFileSync(wfPath(f), "utf8");
    assert.equal((text.match(/\$\{\{/g) ?? []).length, (text.match(/\}\}/g) ?? []).length, `${f}: every \${{ is closed`);
  }
});

test("the public repository's CI is one workflow, ci.yml, beside release.yml, which runs by hand, caches.yml, which tidies main's caches, deps.yml, which never blocks, phone-page.yml, which publishes the phone page by hand, and pr.yml", () => {
  // One CI, on every pull request and every push to main. pr.yml checks a pull request's title and sections
  // (scripts/pr-shape.mjs) and runs again on an edit, which ci.yml must not (an edit would cancel its run). Contract
  // change: the GPUI app's workflows (windows-tests.yml, linux-app.yml and the two shots workflows) went with native/.
  // Contract change: v2-fast.yml duplicated ci.yml's lint, Rust, desktop and formal jobs on every pull request; it is gone.
  const pubKeys = [...PUB.keys()].sort();
  assert.deepEqual(pubKeys, ["caches.yml", "ci.yml", "deps.yml", "phone-page.yml", "pr.yml", "release.yml"], "the workflow set");
  // Contract change: phone-page.yml is new. A pull request builds the page with a read-only token; only a run by hand on
  // main may publish it, and only that job may write.
  const phone = loadPublic("phone-page.yml");
  assert.deepEqual(Object.keys(phone.on).sort(), ["pull_request", "workflow_dispatch"]);
  assert.deepEqual(phone.permissions, {});
  assert.deepEqual(phone.jobs.build.permissions, { contents: "read" });
  assert.deepEqual(phone.jobs.publish.permissions, { pages: "write", "id-token": "write" });
  assert.equal(phone.jobs.publish.if, "github.event_name == 'workflow_dispatch' && github.ref == 'refs/heads/main'");
  // caches.yml tidies main's caches after each CI run of main: the one job that may write, and only to the caches. It
  // runs from the default branch after the run, never on a pull request's code.
  const caches = loadPublic("caches.yml");
  assert.deepEqual(caches.on, { workflow_run: { workflows: [loadPublic("ci.yml").name], types: ["completed"] } });
  assert.deepEqual(caches.permissions, {});
  assert.deepEqual(caches.jobs.prune.permissions, { actions: "write", contents: "read" });
  assert.equal(caches.jobs.prune.if, "github.event.workflow_run.event == 'push' && github.event.workflow_run.head_branch == 'main'");
  assert.deepEqual(caches.jobs.prune.steps.filter((s) => s.run).map((s) => s.run), ["node scripts/ci-caches.mjs prune"]);
  assert.deepEqual(caches.jobs.prune.steps.find((s) => s.uses).with, { "sparse-checkout": "scripts/ci-caches.mjs", "sparse-checkout-cone-mode": false, "persist-credentials": false });
  assert.deepEqual(Object.keys(loadPublic("release.yml").on), ["workflow_dispatch"], "a release is published by hand");
  // deps.yml: the dependency check, never required. Advisories are news from outside the repository: they run every day
  // on main, by hand, and on a pull request that changes what the check reads; a tool that did not run fails it.
  const deps = loadPublic("deps.yml");
  assert.deepEqual(Object.keys(deps.on).sort(), ["pull_request", "schedule", "workflow_dispatch"]);
  assert.deepEqual(deps.on.pull_request.paths, ["**/Cargo.toml", "**/Cargo.lock", "**/deny.toml", "scripts/deps-check.mjs", "scripts/deps-baseline.txt"]);
  assert.deepEqual(deps.permissions, { contents: "read" });
  const depSteps = deps.jobs.deps.steps;
  assert.match(depSteps.find((st) => /install-action@/.test(st.uses ?? "")).with.tool, /^cargo-machete@\d+\.\d+\.\d+,cargo-deny@\d+\.\d+\.\d+$/, "the tools are pinned");
  assert.match(depSteps.map((st) => st.run ?? "").join("\n"), /node scripts\/deps-check\.mjs[\s\S]*grep -q '\^SKIP'[\s\S]*exit 1/);
  // Every binary a release packs is checked for seq-vault's test switch after it is built and before it is packed.
  const rel = loadPublic("release.yml");
  for (const [j, bins] of [["build", ["seqd", "seq-bridge"]], ["node", ["seq-node"]]]) {
    const steps = rel.jobs[j].steps;
    const at = (re) => steps.findIndex((st) => re.test(st.run ?? ""));
    const check = at(/node scripts\/test-switch-check\.mjs/);
    assert.ok(check > steps.findLastIndex((st) => /cargo build --locked --release/.test(st.run ?? "")) && check < steps.findIndex((st) => st.name === "Pack"), `${j}: checked between build and pack`);
    for (const b of bins) assert.match(steps[check].run, new RegExp(`release/${b}`), `${j}: ${b} is checked`);
  }
});

test("release checks the shipped seqd against its platform cap immediately after the test switch", () => {
  const { steps } = loadPublic("release.yml").jobs.build;
  const check = steps.findIndex((step) => step.run?.includes("node scripts/test-switch-check.mjs"));
  assert.ok(check >= 0);
  const gate = steps[check + 1];
  assert.equal(gate.if, undefined);
  assert.equal(gate["continue-on-error"], undefined);
  assert.equal(gate.shell, "bash");
  assert.equal(gate.run.trim(), [
    'ext=""; if [ "${{ runner.os }}" = "Windows" ]; then ext=".exe"; fi',
    'node scripts/check-footprint.mjs "target/${{ matrix.triple }}/release/seqd$ext"',
  ].join("\n"));
});

/**
 * The release builds in `doc` (a step that runs `cargo build --locked --release`) that would ship build paths: neither the
 * step itself nor an earlier step of its job sets RUSTFLAGS with a --remap-path-prefix to each of nova, cargo and rust.
 */
function unmappedReleaseBuilds(doc) {
  const remaps = (run) => /RUSTFLAGS/.test(run) && ["nova", "cargo", "rust"].every((to) => new RegExp(`--remap-path-prefix=[^\\n]*?=${to}\\b`).test(run));
  const found = [];
  for (const [job, j] of Object.entries(doc.jobs)) {
    j.steps.forEach((st, i) => {
      if (!/cargo build --locked --release/.test(st.run ?? "")) return;
      if (!j.steps.slice(0, i + 1).some((e) => remaps(e.run ?? ""))) found.push(`${job}: ${st.name ?? i + 1}`);
    });
  }
  return found;
}

test("release: every release build remaps its build paths, so no binary carries the build machine's user name", () => {
  const rel = loadPublic("release.yml");
  const builds = Object.values(rel.jobs).flatMap((j) => j.steps).filter((st) => /cargo build --locked --release/.test(st.run ?? ""));
  assert.ok(builds.length >= 3, `found the release builds: ${builds.length}`);
  assert.deepEqual(unmappedReleaseBuilds(rel), [], "each release build sets RUSTFLAGS with --remap-path-prefix");
  // RUSTFLAGS replaces .cargo/config.toml's target rustflags, so the Windows job repeats them.
  const cfg = fs.readFileSync(path.join(ROOT, ".cargo", "config.toml"), "utf8");
  const win = /\[target\.x86_64-pc-windows-msvc\][^[]*?rustflags = \["([^"]+)"\]/.exec(cfg)?.[1];
  assert.ok(win, "the config's Windows rustflags");
  assert.ok(rel.jobs.build.steps.some((st) => /RUSTFLAGS/.test(st.run ?? "") && (st.run ?? "").includes(win)), `the build job keeps ${win}`);
  const mac = /\[target\.aarch64-apple-darwin\][^[]*?rustflags = (\[[^\]]+\])/.exec(cfg)?.[1];
  assert.ok(mac, "the config's Apple Silicon size flags");
  const flags = JSON.parse(mac);
  assert.ok(flags.includes("-Cllvm-args=--homogeneous-prolog-epilog"));
  assert.ok(flags.includes("-Cllvm-args=--enable-machine-outliner=always"));
  assert.ok(flags.includes("-Cllvm-args=--machine-outliner-reruns=1"));
  const local = fs.readFileSync(path.join(ROOT, "scripts", "release-local.sh"), "utf8");
  for (const script of [local, rel.jobs.build.steps.find((s) => s.run?.includes("RUSTFLAGS=")).run]) {
    assert.ok(script.includes(flags.join(" ")), `release keeps ${mac} when remapping paths`);
  }
  // Negative controls: the same check goes red on a workflow without the flag, and on one whose build comes first.
  const copy = () => JSON.parse(JSON.stringify(rel));
  const bare = copy();
  for (const j of Object.values(bare.jobs)) for (const st of j.steps) if (st.run) st.run = st.run.replaceAll("--remap-path-prefix", "--cfg");
  assert.ok(unmappedReleaseBuilds(bare).length >= 3, "no remap flag: every build is reported");
  const late = copy();
  late.jobs.build.steps.sort((a, b) => /cargo build/.test(a.run ?? "") - /cargo build/.test(b.run ?? ""));
  late.jobs.build.steps.reverse();
  assert.ok(unmappedReleaseBuilds(late).some((x) => x.startsWith("build:")), "a remap set after the build does not count");
  const noRustflags = copy();
  for (const j of Object.values(noRustflags.jobs)) for (const st of j.steps) if (st.run) st.run = st.run.replaceAll("RUSTFLAGS", "FLAGS");
  assert.ok(unmappedReleaseBuilds(noRustflags).length >= 3, "a flag that is not RUSTFLAGS does not count");
});

/** Whether a `permissions` value lets a token write. None given is the repository's default, which may. */
const mayWrite = (perms) => perms === undefined || perms === "write-all" || (typeof perms === "object" && Object.values(perms).some((v) => v === "write"));

test("no workflow a pull request or a push starts may write, take a secret or run on pull_request_target", () => {
  // A fork's pull request must not be able to push, comment or read a secret.
  assert.deepEqual([mayWrite(undefined), mayWrite("write-all"), mayWrite({ contents: "write" }), mayWrite({ contents: "read" }), mayWrite({}), mayWrite("read-all")], [true, true, true, false, false, false]);
  const text = (f) => fs.readFileSync(PUB.get(f), "utf8");
  const started = ["ci.yml", "pr.yml"];
  const writers = started.flatMap((f) => {
    const doc = loadPublic(f);
    return Object.entries(doc.jobs).filter(([, j]) => mayWrite(j.permissions ?? doc.permissions)).map(([name]) => `${f} ${name}`);
  });
  assert.deepEqual(writers, [], "every job reads only");
  for (const f of started) {
    assert.doesNotMatch(text(f), /pull_request_target/, `${f}: never the event that hands a pull request a writing token`);
    assert.doesNotMatch(text(f).replace(/secrets\.GITHUB_TOKEN/g, ""), /\bsecrets\./, `${f}: no secret`);
  }
});

test("ci.yml: every pull request and push to main runs lint, scripts, the Rust tests, the Electron desktop on Windows and macOS (when the change reaches it) and the secret scan; `checks` needs them all", () => {
  // The product ships on macOS and Windows. A pull request that reaches the Electron desktop checks it on both and runs
  // the bridge's tests and the isolated capture on macOS. Contract change: the GPUI app's jobs (macos, windows,
  // native-clippy) and windows-tests.yml went with native/; the bridge's clippy is the lint jobs' workspace clippy.
  const doc = loadPublic("ci.yml");
  assert.deepEqual(Object.keys(doc.on).sort(), ["pull_request", "push"]);
  assert.deepEqual(doc.on.push.branches, ["main"]);
  assert.deepEqual(doc.permissions, { contents: "read" });
  // A new push cancels the pull request run it replaces. A run of main finishes: it saves the cached targets, and a
  // merge landing during it would otherwise leave every pull request without one.
  assert.equal(doc.concurrency["cancel-in-progress"], "${{ github.ref != 'refs/heads/main' }}");
  assert.match(doc.concurrency.group, /github\.ref/);
  const job = (j) => doc.jobs[j] ?? assert.fail(`no ${j} job`);
  const run = (j) => job(j).steps.map((s) => s.run ?? "").join("\n");
  const runner = (j) => String(job(j)["runs-on"]);
  assert.doesNotMatch(fs.readFileSync(PUB.get("ci.yml"), "utf8"), /native\/|tools\/fidelity/, "nothing reads the retired GPUI workspace or its scorer");
  assert.match(runner("lint"), /ubuntu/); assert.match(run("lint"), /cargo fmt --all -- --check/);
  assert.match(run("lint"), /cargo clippy --workspace --all-targets --locked -- -D warnings/);
  assert.match(run("lint"), /libdbus-1-dev/, "the keyring's dbus headers, or clippy cannot build on Linux");
  // System packages go through scripts/ci-apt.sh (a time limit on each apt call, a second try, a sentence naming what stuck:
  // one run sat 28 minutes in apt), and its step has a time limit of its own. Every Linux job that builds Rust installs them.
  const steps = Object.entries(doc.jobs).flatMap(([j, d]) => d.steps.map((st) => [j, st]));
  for (const [j, st] of steps) assert.doesNotMatch(st.run ?? "", /\bapt(-get)?(\s|\\|$)|\bdpkg\s+(.*\s)?(-i|--install)\b/m, `${j}: "${st.name}" installs through scripts/ci-apt.sh, not apt itself`);
  const apt = steps.filter(([, st]) => /^\s*sh scripts\/ci-apt\.sh \S/m.test(st.run ?? ""));
  for (const [j, st] of apt) assert.ok(Number(st["timeout-minutes"]) > 0 && Number(st["timeout-minutes"]) <= 12, `${j}: "${st.name}" has a time limit of 12 minutes at most`);
  const builders = Object.keys(doc.jobs).filter((j) => /ubuntu/.test(runner(j)) && /\bcargo /.test(run(j)));
  assert.ok(builders.length >= 2, `the Linux jobs that build Rust (lint and the root tests), found ${builders}`);
  assert.deepEqual([...new Set(apt.map(([j]) => j))].sort(), builders.sort(), "every Linux job that builds Rust installs through scripts/ci-apt.sh");
  assert.match(runner("scripts"), /ubuntu/); assert.match(run("scripts"), /node --test 'scripts\/\*\.test\.mjs'/); assert.match(run("scripts"), /pyyaml/);
  assert.match(run("scripts"), /node --test 'deploy\/nova-connect\/test\/\*\.test\.mjs'/, "the Nova Connect Worker's tests run on every pull request");
  // The root workspace's tests run on Linux, split over runners; macOS runs the Electron desktop, which ships there, and
  // the root workspace only for a change to its macOS-only code.
  assert.match(runner("rust"), /ubuntu/); assert.match(run("rust"), /cargo nextest run --workspace --locked/, "a process per test");
  assert.match(run("rust"), /--partition count:\$\{\{ matrix\.part \}\}\//, "the root tests split over runners");
  assert.ok(!job("electron-macos").strategy, "the macOS desktop is one job: macOS runners are the scarce ones");
  // The root tests that need a desktop (a browser that starts, the OS keyring) run on macOS and only there: one filter,
  // MACOS_TESTS, picks them for macOS and leaves them out on Linux, so every test runs on one of the two.
  assert.match(String(doc.env.MACOS_TESTS ?? ""), /browser::/);
  assert.match(run("rust"), /-E "not \(\$MACOS_TESTS\)"/, "Linux leaves out exactly the macOS ones");
  assert.match(runner("rust-macos"), /macos/);
  assert.match(run("rust-macos"), /cargo nextest run --workspace --locked --no-fail-fast -E "\$MACOS_TESTS"/, "macOS runs them");
  assert.match(run("rust-macos"), /cargo nextest run --workspace --locked --no-run/, "the whole root workspace is built");
  // A pull request runs the root tests its macOS-only changes reach (ci-changes.mjs osTests); a push to main, with no
  // filter, runs every one.
  assert.match(run("rust-macos"), /cargo nextest run --workspace --locked --profile ci --no-fail-fast -E "\(\$TESTS\) & not \(\$MACOS_TESTS\)"/, "every other root test the change reaches runs on macOS too");
  const macTest = job("rust-macos").steps.find((st) => /\$TESTS/.test(st.run ?? ""));
  assert.equal(macTest.env.TESTS, "${{ needs.changes.outputs.desktop-tests || 'all()' }}", "the filter comes from the changes job, every test without one");
  assert.equal(job("changes").outputs["desktop-tests"], "${{ steps.reach.outputs.desktop-tests }}", "the changes job passes it on");
  assert.ok(run("rust-macos").includes(run("lint").match(/cargo clippy [^\n]*/)[0]), "the lint job's clippy, on macOS");
  // And on Windows: the root tests built and the lint, on the Windows code paths.
  assert.match(runner("rust-windows"), /windows/);
  assert.match(run("rust-windows"), /cargo nextest run --workspace --locked --no-run/);
  assert.ok(run("rust-windows").includes(run("lint").match(/cargo clippy [^\n]*/)[0]), "the lint job's clippy, on Windows");
  // A red test run still lets the others report: each step after the first test run runs once the build passed.
  const after = job("rust-macos").steps.filter((s) => /cargo (nextest run|clippy)/.test(s.run ?? "") && s.id !== "build").slice(1);
  assert.equal(after.length, 2, "the keyring tests and clippy");
  for (const st of after) assert.equal(st.if, "${{ !cancelled() && steps.build.outcome == 'success' }}", `${st.name} runs after a red test run`);
  // There they run against the real OS keyring on purpose, asked for by name; every other test run keeps its secrets in a
  // throwaway store (seq-vault's test switch), so a local run never reaches the person's keychain.
  const macTests = job("rust-macos").steps.find((s) => /-E "\$MACOS_TESTS"/.test(s.run ?? ""));
  assert.equal(macTests?.env?.SEQUENCE_TEST_OS_KEYRING, "1", "the macOS tests ask for the real keyring");
  for (const name of Object.keys(doc.jobs).filter((n) => n !== "rust-macos")) {
    assert.ok(!JSON.stringify(job(name)).includes("SEQUENCE_TEST_OS_KEYRING"), `${name} keeps the throwaway store`);
  }
  assert.ok(!JSON.stringify(doc.env ?? {}).includes("SEQUENCE_TEST_OS_KEYRING"), "no workflow-wide ask for the real keyring");
  // The Electron desktop on both platforms: the bridge and its test binaries in one build, the binary checked.
  for (const [j, re] of [["electron-macos", /macos/], ["electron-windows", /windows/]]) {
    assert.match(runner(j), re);
    const at = (r) => job(j).steps.findIndex((s) => r.test(s.run ?? ""));
    const build = at(/cargo nextest run --locked -p seq-bridge --no-run/);
    assert.ok(build >= 0, `${j}: builds the bridge and its test binaries in one invocation`);
    assert.match(job(j).steps[build].run, /test -[xf] target\/debug\/seq-bridge/, `${j}: the bridge binary is built`);
    assert.ok(!job(j).steps.some((s) => /cargo (build|check)\b/.test(s.run ?? "")), `${j}: no second build with another feature set`);
    assert.ok(!job(j).steps.some((s) => /junit|ci-test-report/.test(JSON.stringify(s))), `${j}: no test report of the retired native run`);
  }
  // macOS: the bridge's tests on that build, then the desk's own desktop check (install, typecheck and build within the
  // launch budget, component tests, the bridge end to end and the isolated capture).
  const macSteps = job("electron-macos").steps;
  const bridgeTests = macSteps.findIndex((s) => /cargo nextest run --locked -p seq-bridge/.test(s.run ?? "") && !/--no-run/.test(s.run));
  assert.ok(bridgeTests > macSteps.findIndex((s) => s.id === "build"), "electron-macos: the bridge's tests run on that build");
  assert.ok(macSteps.findIndex((s) => /node scripts\/desktop-check\.mjs/.test(s.run ?? "")) > bridgeTests, "electron-macos: the desktop check");
  // Windows: the renderer installed, typechecked, tested and built within its launch budget; no cargo test runs there.
  const winRun = run("electron-windows");
  for (const cmd of [/npm ci --prefix desktop/, /npx tsc --noEmit/, /npm test --prefix desktop/, /npm run build --prefix desktop/]) assert.match(winRun, cmd, `electron-windows: ${cmd}`);
  // Electron 43 downloads its binary on first use; the stamping test needs the real electron.exe before it runs.
  const winSteps = job("electron-windows").steps;
  // CI and local tests now use the same bounded installer. Keep the explicit preflight before the stamping test.
  const pretest = JSON.parse(fs.readFileSync(path.join(ROOT, "desktop", "package.json"), "utf8")).scripts.pretest;
  assert.equal(pretest, "node install-electron.mjs");
  const electron = winSteps.findIndex((s) => s.run?.trim() === pretest &&
    s["working-directory"] === "${{ env.DEV_DRIVE_WORKSPACE }}/desktop");
  assert.ok(electron > winSteps.findIndex((s) => /npm ci --prefix desktop/.test(s.run ?? "")), "electron-windows: Electron's binary after the install");
  assert.ok(electron < winSteps.findIndex((s) => /npm test --prefix desktop/.test(s.run ?? "")), "electron-windows: and before the tests");
  assert.equal(winSteps[electron].id, "electron");
  assert.equal(winSteps.find(s => s.run === "npm test --prefix desktop").if,
    "${{ !cancelled() && steps.electron.outcome == 'success' }}", "a failed download must not start another pretest");
  for (const line of winRun.split("\n")) assert.ok(!(/cargo nextest run/.test(line) && !/--no-run/.test(line)) && !/cargo test/.test(line), `electron-windows runs no cargo test: ${line}`);
  // The launch budget is the production build's own: vite.config.ts fails a build whose launch chunk passes it.
  const vite = fs.readFileSync(path.join(ROOT, "desktop", "vite.config.ts"), "utf8");
  assert.match(vite, /plugins: \[[^\]]*launchBudget\([\d_]+\)/, "the build holds the launch chunk to its budget");
  assert.match(JSON.parse(fs.readFileSync(path.join(ROOT, "desktop", "package.json"), "utf8")).scripts.build, /tsc --noEmit && vite build/);
  // A required job runs the bridge's tests, on the electron answer, and may not continue on error.
  const blockingTests = [doc.jobs.checks.needs].flat().filter((j) => job(j).if === "needs.changes.outputs.electron == 'true'" && job(j).steps.some((st) => /cargo nextest run --locked -p seq-bridge/.test(st.run ?? "") && !/--no-run/.test(st.run)));
  assert.deepEqual(blockingTests, ["electron-macos"], "a required job runs the bridge's tests on every pull request that reaches the desktop");
  // The native window, a workspace of its own on a nightly only its folder names: every step runs there, on both systems it
  // ships on. Its tests, the program without them (a build has failed that the tests hid), fmt, and clippy with and
  // without the harness.
  const app = job("app");
  assert.deepEqual([...app.strategy.matrix.os].sort(), ["macos-15", "windows-latest"]);
  assert.equal(runner("app"), "${{ matrix.os }}");
  assert.equal(app.strategy["fail-fast"], false, "a red on one system still lets the other answer");
  assert.equal(app.defaults.run["working-directory"], path.posix.dirname(TARGETS.app.manifest));
  assert.ok(!app.steps.some((s) => s["working-directory"] || /--manifest-path/.test(s.run ?? "")), "app: no step leaves the folder that names the toolchain");
  assert.match(fs.readFileSync(path.join(ROOT, "app/rust-toolchain.toml"), "utf8"), /^channel = "nightly-\d{4}-\d{2}-\d{2}"$/m, "one nightly, by date");
  assert.deepEqual(app.steps.filter((s) => s.run).map((s) => s.run.trim()), [
    "rustup toolchain install", "cargo test --locked --no-run", "cargo test --locked", "cargo build --locked", "cargo fmt -- --check",
    "cargo clippy --locked --all-targets -- -D warnings", "cargo clippy --locked --all-targets --features harness -- -D warnings",
  ]);
  // An oversized restored target goes cold before dep-info can backdate its sources.
  const steps2 = job("electron-windows").steps;
  const cap = steps2.findIndex((st) => /node scripts\/ci-mtimes\.mjs cap target 20(?:\s|$)/.test(st.run ?? ""));
  const dates = steps2.findIndex((st) => /node scripts\/ci-mtimes\.mjs restore target/.test(st.run ?? ""));
  assert.ok(cap >= 0 && dates > cap, "electron-windows: an oversized target goes cold before dep-info can backdate its sources");
  // Every job stops at 15 minutes instead of dragging; no debuginfo (most of the link time and of the cache); a run that
  // fails still leaves its build in the cache, so the next run does not start cold.
  assert.equal(doc.env.CARGO_INCREMENTAL, "0");
  assert.equal(doc.env.CARGO_PROFILE_DEV_DEBUG, "0");
  assert.equal(doc.env.CARGO_PROFILE_TEST_DEBUG, "0");
  // Every job stops at 15 minutes, but those that build the bridge or the whole root workspace on macOS or Windows from a
  // cold target: 35 (30 for rust-macos), and the native window, whose toolkit is several hundred crates: 45.
  const slow = { app: 45, "electron-macos": 35, "electron-windows": 35, "rust-macos": 30, "rust-windows": 35 };
  const built = Object.entries(doc.jobs);
  for (const [j, d] of built) {
    assert.ok(Number(d["timeout-minutes"]) <= (slow[j] ?? 15), `${j}: timeout-minutes ${d["timeout-minutes"]} is over ${slow[j] ?? 15}`);
    for (const st of d.steps) if (/Swatinem\/rust-cache@/.test(st.uses ?? "")) assert.equal(String(st.with?.["cache-on-failure"]), "true", `${j}: rust-cache keeps a failed run's build`);
  }
  // The cached target dirs. Only main saves one, and only after its build finished; a pull request restores main's and
  // never saves. The repository's caches are capped at 10 GB.
  for (const j of ["rust", "rust-macos", "rust-windows", "electron-macos", "electron-windows"]) {
    const st = job(j).steps;
    const build = st.find((s) => s.id === "build");
    assert.match(build.run, /--no-run/, `${j}: the build step builds the tests`);
    assert.match(build.run.trim().split("\n").at(-1), /^node scripts\/ci-mtimes\.mjs stamp /, `${j}: the stamp is written after the build, in the same step`);
    const first = job(j).strategy ? "matrix.part == 1 && " : "";
    assert.equal(st.find((s) => /actions\/cache\/save@/.test(s.uses ?? "")).if, `always() && ${first}github.ref == 'refs/heads/main' && steps.build.outcome == 'success'`, `${j}: when the target is saved`);
  }
  // The Electron targets are their own cache family (ci-caches.mjs keeps one per family on main; native- is retired).
  for (const j of ["electron-macos", "electron-windows"]) assert.match(job(j).steps.find((st) => /actions\/cache\/restore@/.test(st.uses ?? "")).with.key, /^electron-\$\{\{ runner\.os \}\}-/);
  // No step of a pull request's run saves any cache: the registry caches rust-cache keeps are main's to save too.
  for (const [j, st] of built.flatMap(([j, d]) => d.steps.map((st) => [j, st]))) {
    if (/Swatinem\/rust-cache@/.test(st.uses ?? "")) assert.equal(st.with["save-if"], "${{ github.ref == 'refs/heads/main' }}", `${j}: rust-cache saves on main only`);
    if (/actions\/cache@/.test(st.uses ?? "")) assert.fail(`${j}: actions/cache saves on every ref; use cache/restore and a main-only cache/save`);
    if (/actions\/cache\/save@/.test(st.uses ?? "")) assert.match(st.if, /github\.ref == 'refs\/heads\/main'/, `${j}: only main saves`);
  }
  // No step of this workflow reports without failing its job: a red anywhere turns `checks` red.
  for (const [j, s] of Object.entries(doc.jobs).flatMap(([j, d]) => (d.steps ?? []).map((s) => [j, s]))) {
    if (!s["continue-on-error"]) continue;
    assert.fail(`${j}: "${s.name}" may not continue on error`);
  }
  const scan = job("secrets").steps.find((s) => /gitleaks\/gitleaks-action@/.test(s.uses ?? ""));
  assert.ok(scan, "a secret scan");
  // gitleaks-action runs 8.24.3 by default, which ignores [[allowlists]] (a run of it found all 22 fixtures); 8.26 and later read them.
  const [maj, min] = String(scan.env?.GITLEAKS_VERSION ?? "").split(".").map(Number);
  assert.ok(maj > 8 || (maj === 8 && min >= 26), `GITLEAKS_VERSION 8.26 or later: ${scan.env?.GITLEAKS_VERSION}`);
  for (const j of ["lint", "rust", "electron-macos", "electron-windows", "app"]) assert.ok(job(j).steps.some((s) => /Swatinem\/rust-cache@/.test(s.uses ?? "")), `${j} caches with rust-cache`);
  // The fast gate is the first answer: the same verdict over every job that runs on Linux, so it ends minutes before the
  // macOS and Windows jobs do. It is not one of the jobs `checks` waits on; it is a verdict over some of them.
  const fast = doc.jobs["fast-gate"];
  const linux = Object.keys(doc.jobs).filter((j) => !["checks", "fast-gate"].includes(j) && /ubuntu/.test(runner(j)));
  assert.ok(linux.includes("rust") && linux.includes("lint"), "control: the Linux jobs are read from the workflow");
  assert.deepEqual([fast.needs].flat().sort(), linux.sort(), "the fast gate waits on every Linux job and nothing else");
  assert.equal(fast.if, "always()");
  const fastVerdict = fast.steps.find((s) => s.run);
  assert.equal(fastVerdict.run.trim(), "node scripts/ci-changes.mjs verdict");
  const others = Object.keys(doc.jobs).filter((j) => j !== "checks" && j !== "fast-gate");
  // The one required job waits on every other job of this workflow, so the run ends when the required jobs end and a red
  // one can be re-run at once.
  const required = others;
  assert.deepEqual([doc.jobs.checks.needs].flat().sort(), required.sort(), "no job outside checks.needs sits in the checks' workflow");
  assert.equal(doc.jobs.checks.if, "always()", "a failed or skipped job turns it red, never skipped");
  // A pull request skips a long job when it reaches nothing that job builds or reads, and only these jobs: the ones that
  // build the bridge and the Electron renderer (answer `electron`), the one that tests the root workspace on macOS (answer
  // `desktop`), the one on Windows (`windows-root`), the native window's (`app`), and the jobs named after an answer that is a set of folders (site,
  // formal). The changes job decides (scripts/ci-changes.mjs), a push to main runs everything, and `checks` takes a skip
  // as a pass only on that job's word (scripts/ci-changes.test.mjs).
  const answer = Object.fromEntries(others.flatMap((j) => {
    if (run(j).includes("-p seq-bridge")) return [[j, "electron"]];
    if (/cargo nextest run --workspace --locked/.test(run(j)) && !run(j).includes("--manifest-path")) {
      if (/macos/.test(runner(j))) return [[j, "desktop"]];
      if (/windows/.test(runner(j))) return [[j, "windows-root"]];
    }
    if (TARGETS[j]) return [[j, j]];
    return [];
  }));
  assert.deepEqual(answer, { "rust-macos": "desktop", "rust-windows": "windows-root", "electron-macos": "electron", "electron-windows": "electron", app: "app", site: "site", formal: "formal" });
  for (const t of ["site", "formal"]) for (const d of TARGETS[t].dirs) assert.ok(run(t).includes(d), `the ${t} job runs what ${d} holds`);
  // Each runs the command the local gate ran (verify.mjs), and every download is checked against its sha256 before use.
  assert.match(run("site"), /npm ci --prefix site[\s\S]*npm run build --prefix site[\s\S]*files="\$\(ls site\/tests\/\*\.test\.mjs \| grep -v '\/browser\\\.test\\\.mjs\$'\)"[\s\S]*node --test --test-reporter=tap \$files site-nova\/tests\/\*\.test\.mjs/);
  // Every site test the step finds runs: the colour test is back, the site's night and the app's glass are the book's.
  assert.ok(!/--test-skip-pattern|--test-name-pattern/.test(run("site")), "the site job skips no test by name");
  assert.match(run("formal"), /TLA2TOOLS="\$RUNNER_TEMP\/tla2tools\.jar" node scripts\/formal-check\.mjs/);
  const fetches = [...run("formal").matchAll(/^\s*fetch (\S+) (https:\S+) ([0-9a-f]{64})$/gm)];
  assert.equal(fetches.length, 2, "the TLA+ jar and elan, each with its hash");
  assert.match(run("formal"), /fetch\(\) \{ curl [^\n]*-o "\$t\/\$1" "\$2" [^\n]*; echo "\$3  \$t\/\$1" \| sha256sum -c -; \}/, "fetch checks the hash right after the download");
  assert.ok(TARGETS.desktop.mac && !TARGETS.electron.mac, "the desktop tests take only macOS-only code; the Electron jobs take all of what they read");
  assert.ok(TARGETS.desktop.manifest === "Cargo.toml" && !TARGETS.desktop.packages, "the desktop job takes the whole root workspace");
  assert.match(String(doc.env.MACOS_TESTS), /^package\(seq-shell\) & /, "the macOS-only tests are one package's (ci-changes reads it from there)");
  for (const j of others) {
    assert.equal(job(j).if, answer[j] ? `needs.changes.outputs.${answer[j]} == 'true'` : undefined, `${j}: only these jobs may be skipped`);
    if (answer[j]) assert.deepEqual([job(j).needs].flat(), ["changes"], `${j} waits for the changes job`);
  }
  assert.match(runner("changes"), /ubuntu/);
  // An output per answer, and the macOS root job's test filter beside its answer.
  const outputs = [...Object.keys(TARGETS), "desktop-tests"];
  assert.deepEqual(job("changes").outputs, Object.fromEntries(outputs.map((t) => [t, `\${{ steps.reach.outputs.${t} }}`])));
  const diff = job("changes").steps.find((s) => s.id === "reach");
  assert.match(diff.run, /"\$EVENT" = pull_request \]; then node scripts\/ci-changes\.mjs reach HEAD\^1 HEAD; else node scripts\/ci-changes\.mjs reach; fi/, "the merge commit against its first parent, main; any other event runs everything");
  assert.equal(diff.env.EVENT, "${{ github.event_name }}");
  assert.equal(job("changes").steps.find((s) => /actions\/checkout@/.test(s.uses ?? "")).with["fetch-depth"], 2, "the merge commit and its parents");
  const verdict = job("checks").steps.find((s) => s.run);
  assert.equal(verdict.run.trim(), "node scripts/ci-changes.mjs verdict");
  // The verdict's sparse checkout holds ci-changes.mjs and every script it imports, read from its source: a missing one
  // fails the import and turns `checks` red on every pull request.
  const localImports = (src) => [...src.matchAll(/^import .* from "\.\/([\w.-]+)";$/gm)].map((m) => `scripts/${m[1]}`);
  assert.deepEqual(localImports('import fs from "node:fs";\nimport { x } from "./touched.mjs";\n'), ["scripts/touched.mjs"], "control: a local import is read");
  const imports = localImports(fs.readFileSync(path.join(ROOT, "scripts/ci-changes.mjs"), "utf8"));
  for (const j of ["checks", "fast-gate"]) {
    const sparse = String(job(j).steps.find((s) => /actions\/checkout@/.test(s.uses ?? "")).with["sparse-checkout"]).split(/\s+/).filter(Boolean);
    for (const f of ["scripts/ci-changes.mjs", ...imports]) assert.ok(sparse.includes(f), `the ${j} job checks out ${f}`);
  }
  assert.equal(verdict.env.NEEDS, "${{ toJSON(needs) }}");
  const requiredAnswer = Object.fromEntries(Object.entries(answer).filter(([j]) => required.includes(j)));
  assert.deepEqual(Object.fromEntries(verdict.env.SKIPPABLE.split(" ").map((s) => s.split(":"))), requiredAnswer, "the verdict may take a skip for exactly these jobs, each on its own answer");
  const text = fs.readFileSync(PUB.get("ci.yml"), "utf8");
  for (const bad of [/action-gh-release/, /gh release/, /signtool/i, /contents:\s*write/, /npm publish/, /cargo publish/]) assert.doesNotMatch(text, bad, `ci.yml never signs or publishes (${bad})`);
});

test("AGENTS.md and CONTRIBUTING.md name the `checks` job and the commands its jobs run", () => {
  const doc = (f) => fs.readFileSync(fs.existsSync(path.join(PUBLIC, f)) ? path.join(PUBLIC, f) : path.join(ROOT, f), "utf8");
  const ci = fs.readFileSync(PUB.get("ci.yml"), "utf8");
  for (const f of ["AGENTS.md", "CONTRIBUTING.md"]) {
    const text = doc(f);
    assert.match(text, /`checks`/, `${f} says a pull request must pass checks`);
    for (const cmd of ["cargo fmt --all -- --check", "cargo clippy --workspace --all-targets --locked -- -D warnings", "node --test 'scripts/*.test.mjs'", "node --test 'deploy/nova-connect/test/*.test.mjs'", "cargo nextest run --workspace --locked", "cargo nextest run --locked -p seq-bridge --no-run", "cargo nextest run --locked -p seq-bridge", "node scripts/desktop-check.mjs", "npm run build --prefix desktop"]) {
      assert.ok(ci.includes(cmd), `ci.yml runs ${cmd}`);
      assert.ok(text.includes(cmd), `${f} gives the local command ${cmd}`);
    }
  }
});

test("audit gate: CVSS 3.1 scores, high or critical fails, lower findings and unscored ones are reported only", () => {
  assert.equal(cvss3Score("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"), 9.8);
  assert.equal(cvss3Score("CVSS:3.1/AV:N/AC:L/PR:N/UI:R/S:C/C:L/I:L/A:N"), 6.1);
  assert.equal(cvss3Score("CVSS:3.1/AV:L/AC:L/PR:L/UI:N/S:U/C:H/I:N/A:N"), 5.5);
  assert.equal(cvss3Score("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:N/I:N/A:H"), 7.5);
  assert.equal(cvss3Score("CVSS:3.0/AV:N/AC:L/PR:L/UI:N/S:C/C:H/I:H/A:H"), 9.9);
  assert.equal(cvss3Score("CVSS:4.0/AV:N/AC:L/AT:N/PR:N/UI:N/VC:H/VI:H/VA:H/SC:N/SI:N/SA:N"), null, "v4 is not scored here");
  assert.equal(severityOf(7), "high"); assert.equal(severityOf(6.9), "medium"); assert.equal(severityOf(null), "unscored");
  const vuln = (cvss) => ({ vulnerabilities: { list: [{ advisory: { id: "RUSTSEC-0000-0001", title: "t", cvss }, package: { name: "x", version: "1.0.0" } }] }, warnings: { unmaintained: [{ advisory: { id: "RUSTSEC-0000-0002" }, package: { name: "y", version: "0.1.0" } }] } });
  assert.equal(gate(vuln("CVSS:3.1/AV:N/AC:L/PR:N/UI:N/S:U/C:H/I:H/A:H"), null).fail, true, "critical fails");
  const medium = gate(vuln("CVSS:3.1/AV:L/AC:L/PR:L/UI:N/S:U/C:H/I:N/A:N"), null);
  assert.equal(medium.fail, false, "medium is reported only"); assert.match(medium.markdown, /RUSTSEC-0000-0001 x 1\.0\.0/); assert.match(medium.markdown, /unmaintained/);
  assert.equal(gate(vuln(null), null).fail, false, "unscored is reported, not failed");
  const npm = (high) => ({ metadata: { vulnerabilities: { low: 1, moderate: 2, high, critical: 0, total: 3 + high } }, vulnerabilities: high ? { vite: { severity: "high", range: "<6.0.1" } } : {} });
  assert.equal(gate(null, npm(0)).fail, false); assert.equal(gate(null, npm(1)).fail, true);
  assert.match(gate(null, npm(1)).markdown, /vite: high/);
});

test("CI summary: failing steps first, then the whole report", () => {
  const md = "# Verify report: touched, FAIL\n\n## Steps\n\n| # | Step | Exit | Time | Result | Log |\n|---|---|---|---|---|---|\n| 01 | guards (seq-guards) | 0 | 3.1 s | pass | [log](a) |\n| 02 | ui e2e (3 files) | 1 | 80.2 s | FAIL | [log](b) |\n";
  assert.deepEqual(failedSteps(md), [{ n: "02", step: "ui e2e (3 files)", result: "FAIL" }]);
  const s = summary(md);
  assert.match(s, /^## Verify report: touched, FAIL/);
  assert.ok(s.indexOf("step 02 ui e2e") < s.indexOf("<details>"), "failures before the report");
  assert.deepEqual(failedSteps(md.replace("| FAIL |", "| pass |")), []);
});

test("a job that gates the binary size pins an exact Rust version, so CI measures what was measured locally (#1168)", () => {
  // The size cap's margin is about 1.3 MB; a new stable rustc can move the binary by that much. Derive the jobs from the
  // steps that run the size check (directly, or through the verify.mjs modes that run it), do not hand-list them.
  const verify = fs.readFileSync(path.join(ROOT, "scripts", "verify.mjs"), "utf8");
  const sizing = ["rust", "all"].filter((m) => (m === "all" ? /\ball: async[^\n]*MODES\.rust/ : /check-footprint\.mjs/).test(verify));
  assert.deepEqual(sizing, ["rust", "all"], "verify.mjs rust runs check-footprint and all runs rust");
  const runsSize = new RegExp(`check-footprint|verify\\.mjs\\s+(${sizing.join("|")})\\b`);
  const gated = files.flatMap((f) => {
    const doc = load(wfPath(f));
    return Object.entries(doc.jobs).filter(([, j]) => (j.steps ?? []).some((s) => runsSize.test(s.run ?? ""))).map(([name, j]) => ({ f, name, j, env: doc.env ?? {} }));
  });
  assert.ok(gated.some((g) => g.f === "release.yml"), `found the release build: ${gated.map((g) => g.f + " " + g.name)}`);
  for (const { f, name, j, env } of gated) {
    const rust = j.steps.filter((s) => /dtolnay\/rust-toolchain/.test(s.uses ?? ""));
    assert.ok(rust.length >= 1, `${f} ${name}: installs Rust with dtolnay/rust-toolchain`);
    for (const s of rust) assert.match(String(s.with?.toolchain ?? ""), /^\d+\.\d+\.\d+$/, `${f} ${name}: toolchain pinned to an exact version, not stable`);
    const pin = String(rust[0].with.toolchain);
    // The installer's `rustup default` is continue-on-error upstream: RUSTUP_TOOLCHAIN makes every cargo call use the pin.
    assert.equal(String(j.env?.RUSTUP_TOOLCHAIN ?? env.RUSTUP_TOOLCHAIN ?? ""), pin, `${f} ${name}: RUSTUP_TOOLCHAIN equals the pinned ${pin}`);
    for (const s of j.steps) assert.doesNotMatch(s.run ?? "", /cargo\s+\+|rustup\s+(default|override)/, `${f} ${name}: no step switches toolchain`);
  }
});

/** The allowlists of a gitleaks config that would let a pattern through anywhere: a regex not tied to a path, or one with no AND. */
function repoWideAllows(toml) {
  return toml.split(/^\[\[allowlists\]\]\s*$/m).slice(1).filter((b) => /^\s*(regexes|stopwords)\s*=/m.test(b) && !(/^\s*paths\s*=/m.test(b) && /^\s*condition\s*=\s*"AND"/m.test(b)));
}

test("the secret scan's allowlist names fixture files and fake values only, never a pattern repo-wide", () => {
  const cfg = [path.join(ROOT, ".gitleaks.toml"), path.join(ROOT, "public", ".gitleaks.toml")].find((p) => fs.existsSync(p));
  assert.ok(cfg, "a .gitleaks.toml (public/ here, the root in the public tree)");
  const toml = fs.readFileSync(cfg, "utf8");
  assert.match(toml, /^useDefault = true$/m, "on top of gitleaks' own rules");
  assert.deepEqual(repoWideAllows(toml), []);
  // Planted: a bare regex allow, and one with a path but no AND (gitleaks reads that as either), are caught.
  assert.equal(repoWideAllows('[[allowlists]]\nregexes = ["AKIA"]\n').length, 1);
  assert.equal(repoWideAllows('[[allowlists]]\npaths = ["a"]\nregexes = ["AKIA"]\n').length, 1);
  // A whole-file allow (no AND with a value) is for a test or fixture file only.
  for (const b of toml.split(/^\[\[allowlists\]\]\s*$/m).slice(1).filter((b) => !/condition\s*=\s*"AND"/.test(b))) {
    for (const p of b.match(/^paths = \[(.*)\]$/m)?.[1].split(",") ?? []) assert.match(p, /tests|fixtures/, `a whole-file allow is a test or fixture: ${p}`);
  }
});

test("no workflow step loses an exit code through a pipe: a step that pipes runs under bash with pipefail", () => {
  // A step with no shell runs as `bash -e {0}`, without pipefail: the pipe's status is its last command's, so a check
  // piped into tee or grep passes when it fails. GitHub's `shell: bash` is `bash --noprofile --norc -eo pipefail {0}`.
  const pipes = (run) => /(^|[^|])\|(?!\|)/.test(run.replace(/'[^'\n]*'|"(?:[^"\\\n]|\\.)*"/g, ""));
  const losing = (doc) => Object.entries(doc.jobs ?? {}).flatMap(([j, job]) => (job.steps ?? [])
    .filter((st) => st.run && pipes(st.run) && (st.shell ?? job.defaults?.run?.shell ?? doc.defaults?.run?.shell) !== "bash" && !/^\s*set -[a-z]*o pipefail/m.test(st.run))
    .map((st) => `${j}: ${st.name ?? st.run.split("\n")[0]}`));
  const all = [...PUB.keys()].flatMap((f) => losing(loadPublic(f)).map((x) => `${f} ${x}`));
  assert.deepEqual(all, []);
  const planted = { jobs: { j: { steps: [{ name: "planted", run: "node scripts/deps-check.mjs | tee out.log" }] } } };
  assert.deepEqual(losing(planted), ["j: planted"], "control: a check piped into tee is caught");
  assert.deepEqual(losing({ jobs: { j: { steps: [{ name: "or", run: "a || b" }] } } }), [], "`||` is not a pipe");
  // The site's test step fails when it ran no test: run as GitHub runs it (bash, pipefail) in a planted folder, with a
  // stand-in node that prints the TAP summary a run would.
  const site = loadPublic("ci.yml").jobs.site.steps.find((st) => st.name === "tests");
  assert.equal(site.shell, "bash");
  const runSite = ({ files = ["a.test.mjs"], pass = 3, nova = true } = {}) => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "site-step-"));
    try {
      for (const d of ["site/tests", "site-nova/tests", "bin", "tmp"]) fs.mkdirSync(path.join(dir, d), { recursive: true });
      for (const f of files) fs.writeFileSync(path.join(dir, "site/tests", f), "");
      if (nova) fs.writeFileSync(path.join(dir, "site-nova/tests/b.test.mjs"), "");
      fs.writeFileSync(path.join(dir, "bin/node"), `#!/bin/sh\necho "# tests ${pass}"\necho "# pass ${pass}"\n`, { mode: 0o755 });
      fs.writeFileSync(path.join(dir, "step.sh"), site.run);
      const gitBash = process.platform === "win32" ? "C:/Program Files/Git/bin/bash.exe" : "bash";
      const bash = process.platform === "win32" && fs.existsSync(gitBash) ? gitBash : "bash";
      const runnerTemp = path.join(dir, "tmp").split(path.sep).join("/");
      return spawnSync(bash, ["--noprofile", "--norc", "-eo", "pipefail", "step.sh"], { cwd: dir, encoding: "utf8", windowsHide: true, env: { ...process.env, PATH: `${path.join(dir, "bin").split(path.sep).join("/")}${path.delimiter}${process.env.PATH}`, RUNNER_TEMP: runnerTemp } });
    } finally {
      for (let i = 0; i < 8; i++) {
        try { fs.rmSync(dir, { recursive: true, force: true }); break; } catch (e) {
          if (e?.code !== "EPERM" && e?.code !== "EBUSY") throw e;
          Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 40);
        }
      }
    }
  };
  assert.equal(runSite().status, 0, "control: a run with passing tests passes");
  assert.notEqual(runSite({ pass: 0 }).status, 0, "no test passed");
  assert.notEqual(runSite({ files: [] }).status, 0, "no test file matched");
  assert.notEqual(runSite({ files: ["browser.test.mjs"] }).status, 0, "only the file left out by name");
  assert.notEqual(runSite({ nova: false }).status, 0, "site-nova's pattern matched nothing");
});

test("every Windows Dev Drive is big enough for a restored target dir plus a full rebuild of it", () => {
  // The native target restored from main is 20.6 GB on disk, and a rebuild after a Cargo.lock or RUSTFLAGS change ends at
  // 25.2 GB (E: 27.3 GB used, measured on #333). A 25 GB drive filled up there ("rustc-LLVM ERROR: IO failure on output
  // stream: no space on device", #330 and #331). The VHDX is dynamic and the runner's D: has about 150 GB, so room costs
  // nothing: 40 GB is the 27.3 GB peak plus 30% and some growth of the cached target.
  const MIN_GB = 40;
  const gb = (size) => { const m = /^(\d+)\s*GB$/i.exec(String(size)); return m ? Number(m[1]) : NaN; };
  const small = (doc) => Object.entries(doc.jobs ?? {}).flatMap(([j, job]) => (job.steps ?? [])
    .filter((st) => String(st.uses ?? "").startsWith("samypr100/setup-dev-drive@") && !(gb(st.with?.["drive-size"]) >= MIN_GB))
    .map((st) => `${j}: drive-size ${st.with?.["drive-size"]}`));
  const found = all.flatMap(({ f, p }) => {
    const doc = load(p);
    return Object.values(doc.jobs ?? {}).flatMap((job) => (job.steps ?? []).filter((st) => String(st.uses ?? "").startsWith("samypr100/setup-dev-drive@")).map(() => f));
  });
  assert.ok(found.length >= 2, `control: the Dev Drive steps are found by their action (${found.length})`);
  for (const { f, p } of all) assert.deepEqual(small(load(p)), [], `${f}: every Dev Drive has at least ${MIN_GB} GB`);
  const planted = { jobs: { j: { steps: [{ uses: "samypr100/setup-dev-drive@abc", with: { "drive-size": "25GB" } }] } } };
  assert.deepEqual(small(planted), ["j: drive-size 25GB"], "control: a 25 GB Dev Drive is caught");
  assert.deepEqual(small({ jobs: { j: { steps: [{ uses: "samypr100/setup-dev-drive@abc", with: {} }] } } }), ["j: drive-size undefined"], "control: the 2 GB default is caught");
  assert.deepEqual(small({ jobs: { j: { steps: [{ uses: "samypr100/setup-dev-drive@abc", with: { "drive-size": `${MIN_GB}GB` } }] } } }), [], "control: the minimum passes");
});

test("the desktop installer retries one interrupted Electron fetch and fails closed on other errors", (t) => {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "nova-install-")));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const desktop = path.join(ROOT, "desktop");
  const pretest = JSON.parse(fs.readFileSync(path.join(desktop, "package.json"), "utf8")).scripts.pretest;
  const [, installer] = /^node ([\w./-]+)$/.exec(pretest) ?? assert.fail("expected the desktop pretest to install Electron");
  const vendor = "node_modules/electron/install.js";
  fs.mkdirSync(path.join(dir, "node_modules", "electron"), { recursive: true });
  if (installer !== vendor) fs.copyFileSync(path.join(desktop, installer), path.join(dir, installer));
  const attempts = path.join(dir, "attempts");
  for (const [errors, status, count] of [
    [[], 0, 1],
    [["TypeError: fetch failed"], 0, 2],
    [["TypeError: fetch failed", "TypeError: fetch failed"], 7, 2],
    [["checksum mismatch"], 7, 1],
  ]) {
    fs.writeFileSync(attempts, "");
    fs.writeFileSync(path.join(dir, vendor), `
      const fs = require("node:fs");
      const error = ${JSON.stringify(errors)}[fs.statSync("attempts").size];
      fs.appendFileSync("attempts", "x");
      if (error) { console.error(error); process.exit(7); }
    `);
    const r = spawnSync(process.execPath, [installer], { cwd: dir, encoding: "utf8", windowsHide: true });
    assert.equal(r.status, status, r.stderr);
    assert.equal(fs.statSync(attempts).size, count);
    if (errors.length) assert.ok(r.stderr.includes(errors[0]));
  }
});
