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
import { RENDERED_ON } from "./pr-shots.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const WF = path.join(ROOT, ".github", "workflows");
const PY = "import sys, json, yaml\nprint(json.dumps(yaml.safe_load(open(sys.argv[1], encoding='utf-8')), default=str))";
function load(file, python = process.platform === "win32" ? "python" : "python3") {
  const r = spawnSync(python, ["-I", "-c", PY, file], { encoding: "utf8", windowsHide: true });
  const fix = process.platform === "win32" ? "python -m pip install pyyaml" : "run sh scripts/setup-dev.sh, then . .venv-dev/bin/activate in this shell";
  assert.equal(r.status, 0, `${file} must parse as YAML, which needs PyYAML (${fix}): ${r.stderr}`);
  const doc = JSON.parse(r.stdout);
  if ("true" in doc && !("on" in doc)) { doc.on = doc.true; delete doc.true; } // YAML 1.1 reads the key `on` as true
  return doc;
}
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

test("the public repository's CI is one workflow, ci.yml, beside windows-tests.yml, which never blocks, release.yml and linux-app.yml, which run by hand, caches.yml, which tidies main's caches, deps.yml, which never blocks, the two shots workflows and pr.yml", () => {
  // One CI, on every pull request and every push to main. The nightly suite, the Linux gate and the bundle run stay private.
  // shots.yml and shots-publish.yml make a pull request's screenshots; neither is a required check. pr.yml checks a pull
  // request's title and sections (scripts/pr-shape.mjs) and runs again on an edit, which ci.yml must not (an edit would
  // cancel its run).
  assert.deepEqual([...PUB.keys()].sort(), ["caches.yml", "ci.yml", "deps.yml", "linux-app.yml", "pr.yml", "release.yml", "shots-publish.yml", "shots.yml", "windows-tests.yml"]);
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
  // The Linux app is not checked on pull requests while Nova ships on macOS and Windows: linux-app.yml builds and tests it,
  // and lints its Linux code paths, by hand. It builds cold: nothing saves or restores a Linux native target.
  const lin = loadPublic("linux-app.yml");
  assert.deepEqual(Object.keys(lin.on), ["workflow_dispatch"], "the Linux app is checked by hand");
  assert.deepEqual(lin.permissions, { contents: "read" });
  const linRun = Object.values(lin.jobs).flatMap((j) => j.steps.map((st) => st.run ?? "")).join("\n");
  assert.match(linRun, /cargo nextest run --locked --manifest-path native\/Cargo\.toml --workspace --no-run\n\s*test -x native\/target\/debug\/sequence/);
  assert.match(linRun, /cargo nextest run --locked --manifest-path native\/Cargo\.toml --workspace --no-fail-fast -E "not \(\$LINUX_SKIP\)"$/m);
  assert.match(linRun, /cargo clippy --locked --manifest-path native\/Cargo\.toml --workspace --all-targets -- -D warnings/);
  assert.match(linRun, /xdg-user-dirs-update\n\s*test -d "\$\(xdg-user-dir DOCUMENTS\)"/, "a Linux home has its Documents folder");
  assert.ok(!/actions\/cache|rust-cache/.test(JSON.stringify(lin)), "no Linux native target or registry cached");
  // Linux leaves out only tests named one by one, each with its reason beside it; nothing by pattern.
  const linText = fs.readFileSync(PUB.get("linux-app.yml"), "utf8");
  for (const term of String(Object.values(lin.jobs)[0].env.LINUX_SKIP).trim().split(/\s*\|\s*/)) {
    const name = /^test\(=(?:[\w]+::)*(\w+)\)$/.exec(term)?.[1];
    assert.ok(name, `LINUX_SKIP names a test exactly: ${term}`);
    assert.match(linText, new RegExp(`#\\s+${name}: \\S`), `${name}: its reason is written beside it`);
  }
  // Every binary a release packs is checked for seq-vault's test switch after it is built and before it is packed.
  const rel = loadPublic("release.yml");
  for (const [j, bins] of [["build", ["seqd", "sequence"]], ["node", ["seq-node"]]]) {
    const steps = rel.jobs[j].steps;
    const at = (re) => steps.findIndex((st) => re.test(st.run ?? ""));
    const check = at(/node scripts\/test-switch-check\.mjs/);
    assert.ok(check > steps.findLastIndex((st) => /cargo build --locked --release/.test(st.run ?? "")) && check < steps.findIndex((st) => st.name === "Pack"), `${j}: checked between build and pack`);
    for (const b of bins) assert.match(steps[check].run, new RegExp(`release/${b}`), `${j}: ${b} is checked`);
  }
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

test("shots: the workflow that runs a pull request's code only reads; the one job that writes never runs that code", () => {
  // A fork's pull request must not be able to push, comment or read a secret. shots.yml builds and runs its code, so its
  // token reads only and it hands its PNGs over as an artifact. shots-publish.yml runs after it, from the default
  // branch, and is the only place a token may write.
  assert.deepEqual([mayWrite(undefined), mayWrite("write-all"), mayWrite({ contents: "write" }), mayWrite({ contents: "read" }), mayWrite({}), mayWrite("read-all")], [true, true, true, false, false, false]);
  const shots = loadPublic("shots.yml"), pub = loadPublic("shots-publish.yml");
  const text = (f) => fs.readFileSync(PUB.get(f), "utf8");
  // Every job of every workflow a pull request or a push starts: which may write?
  const writers = ["ci.yml", "windows-tests.yml", "linux-app.yml", "pr.yml", "shots.yml", "shots-publish.yml"].flatMap((f) => {
    const doc = loadPublic(f);
    return Object.entries(doc.jobs).filter(([, j]) => mayWrite(j.permissions ?? doc.permissions)).map(([name]) => `${f} ${name}`);
  });
  assert.deepEqual(writers, ["shots-publish.yml publish"], "only the workflow_run job may write");
  for (const f of ["ci.yml", "pr.yml", "shots.yml", "shots-publish.yml"]) {
    assert.doesNotMatch(text(f), /pull_request_target/, `${f}: never the event that hands a pull request a writing token`);
    assert.doesNotMatch(text(f).replace(/secrets\.GITHUB_TOKEN/g, ""), /\bsecrets\./, `${f}: no secret`);
  }

  // shots.yml: on a pull request, also when its body is edited (the block) and when it closes (the ref is pruned).
  assert.deepEqual(Object.keys(shots.on), ["pull_request"]);
  assert.deepEqual([...shots.on.pull_request.types].sort(), ["closed", "edited", "opened", "reopened", "synchronize"]);
  assert.deepEqual(shots.permissions, { contents: "read" });
  for (const [name, j] of Object.entries(shots.jobs)) assert.equal(j.permissions, undefined, `shots.yml ${name}: the workflow's read-only token`);
  const plan = shots.jobs.plan.steps.find((s) => s.id === "plan");
  assert.match(String(shots.jobs.plan["runs-on"]), /ubuntu/);
  assert.equal(plan.run, "node scripts/pr-shots.mjs plan");
  assert.deepEqual(plan.env, { PR_BODY: "${{ github.event.pull_request.body }}", ACTION: "${{ github.event.action }}", BODY_EDITED: "${{ github.event.changes.body != null }}", OLD_BODY: "${{ github.event.changes.body.from }}" }, "the author's text goes through the environment");
  const render = shots.jobs.render;
  assert.equal(render.if, "needs.plan.outputs.render == 'true'", "no block, no Windows runner");
  // The comment says where the shots were rendered: the runner and the words move together.
  assert.match(String(render["runs-on"]), /windows/);
  assert.match(RENDERED_ON, /Windows runner/);
  assert.equal(render.concurrency["cancel-in-progress"], true);
  assert.match(render.concurrency.group, /github\.event\.pull_request\.number/, "a new render replaces the one under way, per pull request");
  assert.equal(shots.concurrency, undefined, "an edit that renders nothing must not cancel a render");
  const runs = render.steps.map((s) => s.run ?? "").join("\n");
  // The target stamp vouches for the workspace test build, not the shot feature variants. Backdating path sources here
  // could make an old shot variant look fresh; registry and git dependencies keep their package-id fingerprints.
  assert.doesNotMatch(runs, /node scripts\/ci-mtimes\.mjs restore/, "shots never backdate local sources for another feature build");
  assert.match(runs, /node scripts\/ci-mtimes\.mjs cap native\/target 20(?:\s|$)/, "shots caps the restored target before compiling shot variants");
  // A debug build's scene render overflows the 1 MiB main-thread stack the Windows linker gives: both builds reserve 8.
  assert.equal(runs.split("cargo rustc --locked --manifest-path native/Cargo.toml -p sequence --bin sequence --features shot -- -C link-arg=/STACK:8388608").length - 1, 2, "the after and the before, built alike");
  assert.ok(runs.indexOf("render head") < runs.indexOf("git checkout --quiet --force --detach HEAD^1") && runs.indexOf("HEAD^1") < runs.indexOf("render base"), "the after from the merge commit, then the before from its first parent");
  // Git re-reads the sources before the forced checkout, so only files that differ between head and base are written.
  assert.match(runs, /git update-index -q --refresh \|\| true\n\s*git checkout --quiet --force --detach HEAD\^1/, "the index is refreshed before the checkout to the base");
  // The runner's screen is smaller than the app's window, and Windows clamps a window to its screen: a scene's tiles
  // came out with black bands between them. A step before the first render sets a screen the window fits, and fails
  // the job if the screen stayed small.
  const units = fs.readFileSync(path.join(ROOT, "native", "kit", "src", "units.rs"), "utf8");
  const [w, h] = ["W", "H"].map((d) => Number(new RegExp(`pub const WINDOW_${d}: f32 = (\\d+)`).exec(units)[1]));
  const screen = render.steps.find((s) => /Set-DisplayResolution/.test(s.run ?? ""));
  assert.ok(screen, "the render job sets the screen's size");
  const [, sw, sh] = /Set-DisplayResolution -Width (\d+) -Height (\d+) -Force/.exec(screen.run).map(Number);
  assert.ok(sw > w && sh > h, `a ${w} by ${h} window and its frame fit a ${sw} by ${sh} screen`);
  assert.ok(screen.run.includes(`-lt ${sw}`) && screen.run.includes(`-lt ${sh}`) && /\bthrow\b/.test(screen.run), "a screen that stayed small fails the job");
  assert.ok(render.steps.indexOf(screen) < render.steps.findIndex((s) => /render head/.test(s.run ?? "")), "before the first render");
  assert.equal(render.steps.find((s) => /actions\/checkout@/.test(s.uses ?? "")).with["fetch-depth"], 2);
  // It restores caches and never saves one: a pull request's cache would crowd out main's.
  assert.ok(!render.steps.some((s) => /actions\/cache\/save@|actions\/cache@/.test(s.uses ?? "")));
  assert.equal(String(render.steps.find((s) => /Swatinem\/rust-cache@/.test(s.uses ?? "")).with["save-if"]), "false");
  const upload = render.steps.find((s) => /actions\/upload-artifact@/.test(s.uses ?? ""));
  assert.deepEqual([upload.with.name, upload.with.path], ["shots", "${{ runner.temp }}/shots"]);

  // shots-publish.yml: after shots, from the default branch.
  assert.deepEqual(pub.on, { workflow_run: { workflows: [shots.name], types: ["completed"] } });
  assert.deepEqual(pub.permissions, {}, "nothing unless a job asks");
  assert.deepEqual(Object.keys(pub.jobs), ["publish"]);
  const job = pub.jobs.publish;
  assert.deepEqual(job.permissions, { actions: "read", contents: "write", "pull-requests": "write" }, "the artifact, the ref and the comment: nothing more");
  assert.equal(job.if, "github.event.workflow_run.event == 'pull_request'");
  // It never checks out or runs the pull request's code: one checkout, of the default branch (no ref, no repository),
  // of the one script, without leaving the token in the checkout; no other action; and what it runs is that script.
  const uses = job.steps.filter((s) => s.uses);
  assert.equal(uses.length, 1);
  assert.match(uses[0].uses, /^actions\/checkout@/);
  assert.deepEqual(uses[0].with, { "sparse-checkout": "scripts/pr-shots.mjs", "sparse-checkout-cone-mode": false, "persist-credentials": false });
  const ran = job.steps.filter((s) => s.run).map((s) => s.run.trim());
  assert.deepEqual(ran, ['gh run download "$RUN_ID" --repo "$GITHUB_REPOSITORY" --name shots --dir "$RUNNER_TEMP/shots" || echo "no shots in that run"', 'node scripts/pr-shots.mjs publish "$RUNNER_TEMP/shots"']);
  for (const s of job.steps) for (const v of Object.values(s.env ?? {})) assert.match(v, /^\$\{\{ github\.(token|repository|event\.workflow_run\.(id|head_sha|head_branch|head_repository\.owner\.login)) \}\}$/, `${s.name}: ${v}`);
  assert.doesNotMatch(text("shots-publish.yml"), /cargo|npm |pip |\bsh |bash /, "it builds and installs nothing");
});

test("ci.yml: every pull request and push to main runs lint, scripts, the Rust tests, the app on Windows and macOS (when the change reaches it) and the secret scan; `checks` needs them all but the Windows tests, which cannot fail", () => {
  // The product ships on macOS and Windows. A pull request that reaches the app builds it on both and runs its tests on
  // macOS, the one platform where every native test passes today.
  const doc = loadPublic("ci.yml");
  assert.deepEqual(Object.keys(doc.on).sort(), ["pull_request", "push"]);
  assert.deepEqual(doc.on.push.branches, ["main"]);
  assert.deepEqual(doc.permissions, { contents: "read" });
  // A new push cancels the pull request run it replaces. A run of main finishes: it saves the cached targets, and a
  // merge landing during it would otherwise leave every pull request without one.
  assert.equal(doc.concurrency["cancel-in-progress"], "${{ github.ref != 'refs/heads/main' }}");
  assert.match(doc.concurrency.group, /github\.ref/);
  // The Windows native tests run in a workflow of their own, windows-tests.yml (see its test below), read here beside ci.yml's jobs.
  const wt = loadPublic("windows-tests.yml");
  const job = (j) => doc.jobs[j] ?? wt.jobs[j] ?? assert.fail(`no ${j} job`);
  const run = (j) => job(j).steps.map((s) => s.run ?? "").join("\n");
  const runner = (j) => String(job(j)["runs-on"]);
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
  // A typical pull request's checks finish in 7 minutes, a contributor's included. The account runs 5 macOS jobs at once and
  // 20 Linux ones, and pull requests queued for macOS: the root workspace's tests run on Linux, split over runners; macOS
  // runs the app, which ships there, and the root workspace only for a change to its macOS-only code.
  assert.match(runner("rust"), /ubuntu/); assert.match(run("rust"), /cargo nextest run --workspace --locked/, "a process per test");
  assert.match(run("rust"), /--partition count:\$\{\{ matrix\.part \}\}\//, "the root tests split over runners");
  assert.ok(!job("macos").strategy, "the macOS app is one job: macOS runners are the scarce ones");
  // The root tests that need a desktop (a browser that starts, the OS keyring, the hub's asks) run on macOS and only there:
  // one filter, MACOS_TESTS, picks them for macOS and leaves them out on Linux, so every test runs on one of the two.
  assert.match(String(doc.env.MACOS_TESTS ?? ""), /browser::/);
  assert.match(run("rust"), /-E "not \(\$MACOS_TESTS\)"/, "Linux leaves out exactly the macOS ones");
  assert.match(runner("rust-macos"), /macos/);
  assert.match(run("rust-macos"), /cargo nextest run --workspace --locked --no-fail-fast -E "\$MACOS_TESTS"/, "macOS runs them");
  // And every other root test and the lint, as the Mac's local gate did: the code under a macOS cfg, and the macOS branch
  // of a cfg!, run and are linted nowhere else.
  assert.match(run("rust-macos"), /cargo nextest run --workspace --locked --no-run/, "the whole root workspace is built");
  // Contract change: a pull request runs the root tests its macOS-only changes reach (ci-changes.mjs osTests); Linux ran
  // the whole suite, and a push to main, with no filter, runs every one.
  assert.match(run("rust-macos"), /cargo nextest run --workspace --locked --profile ci --no-fail-fast -E "\(\$TESTS\) & not \(\$MACOS_TESTS\)"/, "every other root test the change reaches runs on macOS too");
  const macTest = job("rust-macos").steps.find((st) => /\$TESTS/.test(st.run ?? ""));
  assert.equal(macTest.env.TESTS, "${{ needs.changes.outputs.desktop-tests || 'all()' }}", "the filter comes from the changes job, every test without one");
  assert.equal(job("changes").outputs["desktop-tests"], "${{ steps.reach.outputs.desktop-tests }}", "the changes job passes it on");
  // And the native tests on macOS: a change all in native/ runs the local selection's tests (ci-changes.mjs nativeTests).
  const nativeTest = job("macos").steps.find((st) => /native\/Cargo\.toml --workspace --profile ci --no-fail-fast/.test(st.run ?? ""));
  assert.match(nativeTest.run, /-E "\$TESTS"/, "the native test step takes the filter");
  assert.equal(nativeTest.env?.TESTS, "${{ needs.changes.outputs.native-tests || 'all()' }}", "from the changes job, every test without one");
  assert.ok(run("rust-macos").includes(run("lint").match(/cargo clippy [^\n]*/)[0]), "the lint job's clippy, on macOS");
  // And on Windows, as the PC's local gate did: the root tests built and the lint here, and the tests (every one but the
  // macOS ones) in windows-tests.yml, which shows their reds without blocking until they are fixed.
  assert.match(runner("rust-windows"), /windows/);
  assert.match(run("rust-windows"), /cargo nextest run --workspace --locked --no-run/);
  assert.ok(run("rust-windows").includes(run("lint").match(/cargo clippy [^\n]*/)[0]), "the lint job's clippy, on Windows");
  const rwt = wt.jobs["rust-windows-tests"];
  assert.match(rwt["runs-on"], /windows/);
  assert.equal(rwt.if, "needs.changes.outputs.windows-root == 'true'", "the Windows root tests run on the Windows root job's answer");
  const rwtTests = rwt.steps.find((st) => /cargo nextest run --workspace --locked --no-fail-fast -E "not \(\$MACOS_TESTS\)"/.test(st.run ?? ""));
  assert.ok(rwtTests, "windows-tests runs every root test but the macOS ones");
  assert.equal(rwtTests.shell, "bash", "the filter is read by bash, not PowerShell");
  for (const st of rwt.steps) if (st["continue-on-error"]) assert.equal(st, rwtTests, `rust-windows-tests: only the tests may continue on error: "${st.name}"`);
  assert.equal(wt.jobs.changes.outputs["windows-root"], "${{ steps.reach.outputs.windows-root }}", "windows-tests has the answer");
  assert.equal(wt.env.MACOS_TESTS, doc.env.MACOS_TESTS, "windows-tests leaves out the same macOS tests as ci.yml");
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
  // The required Windows job builds the app and the tests once, as the other native jobs do, and runs no test: its tests
  // could not fail it, and waiting for them held `checks`. windows-tests builds on the target it saves and runs them.
  assert.ok(!job("windows").strategy, "the required Windows job is one job");
  const winBuild = job("windows").steps.find((s) => s.id === "build");
  assert.deepEqual(winBuild.run.trim().split("\n"), ["cargo nextest run --locked --manifest-path native/Cargo.toml --workspace --no-run", "test -f native/target/debug/sequence.exe", "node scripts/ci-mtimes.mjs stamp native/target"], "windows: one build, the app checked, the stamp");
  for (const st of job("windows").steps) for (const line of (st.run ?? "").split("\n")) {
    assert.ok(!(/cargo nextest run/.test(line) && !/--no-run/.test(line)) && !/cargo test/.test(line), `windows: "${st.name}" runs no test: ${line}`);
  }
  for (const [j, re] of [["macos", /macos/], ["windows", /windows/], ["windows-tests", /windows/]]) {
    assert.match(runner(j), re);
    const at = (r) => job(j).steps.findIndex((s) => r.test(s.run ?? ""));
    // One build for the app and the tests: a separate `cargo build` built gpui with another feature set, and the test step
    // compiled it and every crate above it again. The same step checks the app binary is there.
    const build = at(/cargo nextest run --locked --manifest-path native\/Cargo\.toml --workspace --no-run/);
    assert.ok(build >= 0, `${j}: builds the app and the test binaries in one invocation`);
    assert.match(job(j).steps[build].run, /test -[xf] native\/target\/debug\/sequence/, `${j}: the app binary is built`);
    assert.ok(!job(j).steps.some((s) => /cargo (build|check)\b/.test(s.run ?? "")), `${j}: no second build with another feature set`);
    if (j === "windows") continue;
    const tests = job(j).steps.findIndex((s) => /cargo nextest run --locked --manifest-path native\/Cargo\.toml --workspace/.test(s.run ?? "") && !/--no-run/.test(s.run));
    assert.ok(build < tests, `${j}: the tests run on that build`);
    assert.ok(tests >= 0, `${j}: the native tests, a process each (the motion tests read one clock)`);
    // The runners turn the OS's reduce-motion setting on and the kit reads it: 33 motion tests went red on macOS until it was off.
    const motion = at(j === "macos" ? /reduceMotion -bool false/ : /SystemParametersInfo\(0x1043/);
    assert.ok(motion >= 0 && motion < tests, `${j}: motion back on before the native tests`);
  }
  assert.match(run("macos"), /bundle_macos_test\.py/, "the bundle layout");
  // Nova ships on macOS and Windows; Linux comes later. No job of this workflow builds the native app for Linux: it runs on
  // every pull request and push. linux-app.yml builds and tests it by hand.
  // The jobs that only run on a Linux machine check code every platform uses: their names say what they check, not "Linux".
  for (const j of Object.keys(doc.jobs)) assert.doesNotMatch(String(job(j).name), /Linux/, `${j}: its name says what it checks`);
  const buildsNative = (j) => run(j).includes("--manifest-path native/Cargo.toml") || /(^|\s)cd native\b/m.test(run(j)) || job(j).steps.some((st) => /^native\b/.test(st["working-directory"] ?? "") && /\bcargo /.test(st.run ?? ""));
  for (const j of Object.keys(doc.jobs)) assert.ok(!(/ubuntu/.test(runner(j)) && buildsNative(j)), `${j}: no Linux build of the native app in ci.yml`);
  // Every pull request that reaches the native app runs its tests in a required job that can fail, on a platform Nova
  // ships on: the macOS job, on the native answer. (The Windows tests join when their reds are fixed.)
  const blockingTests = [doc.jobs.checks.needs].flat().filter((j) => !job(j)["continue-on-error"] && job(j).if === "needs.changes.outputs.native == 'true'" && job(j).steps.some((st) => !st["continue-on-error"] && /cargo nextest run --locked --manifest-path native\/Cargo\.toml --workspace/.test(st.run ?? "") && !/--no-run/.test(st.run)));
  assert.ok(blockingTests.length > 0, "a required job runs the native tests on every pull request that reaches the app");
  // The native workspace's clippy blocks a pull request, on Windows, in a job of its own beside the build (the build sets
  // the wall time of a pull request that does not reach macOS-only code). It restores the windows job's target, which main's
  // windows job lints before it saves, and saves nothing.
  const nativeClippyLine = /cargo clippy --locked --manifest-path native\/Cargo\.toml --workspace --all-targets -- -D warnings/;
  const linters = [doc.jobs.checks.needs].flat().filter((j) => job(j).steps.some((st) => nativeClippyLine.test(st.run ?? "") && !/refs\/heads\/main/.test(st.if ?? "")));
  assert.deepEqual(linters, ["native-clippy"], "the native clippy runs on every pull request in a required job");
  assert.match(runner("native-clippy"), /windows/);
  const restoreOf = (j) => job(j).steps.find((st) => /actions\/cache\/restore@/.test(st.uses ?? "")).with;
  assert.deepEqual(restoreOf("native-clippy"), restoreOf("windows"), "native-clippy restores the windows job's target");
  assert.ok(!job("native-clippy").steps.some((st) => /actions\/cache\/save@/.test(st.uses ?? "")), "native-clippy saves nothing");
  const winSteps = job("windows").steps;
  const mainLint = winSteps.findIndex((st) => nativeClippyLine.test(st.run ?? ""));
  assert.ok(mainLint > winSteps.findIndex((st) => st.id === "build") && mainLint < winSteps.findIndex((st) => /actions\/cache\/save@/.test(st.uses ?? "")), "windows: main lints after the build and before the save");
  assert.equal(winSteps[mainLint].if, "github.ref == 'refs/heads/main' && steps.build.outcome == 'success'", "windows: only main lints, so its saved target carries clippy's build");
  for (const j of ["windows", "native-clippy"]) assert.ok(job(j).steps.some((st) => /dtolnay\/rust-toolchain@/.test(st.uses ?? "") && /clippy/.test(st.with?.components ?? "")), `${j}: the toolchain has clippy`);
  for (const j of ["windows", "native-clippy", "windows-tests"]) {
    const steps = job(j).steps;
    const cap = steps.findIndex((st) => /node scripts\/ci-mtimes\.mjs cap native\/target 20(?:\s|$)/.test(st.run ?? ""));
    const dates = steps.findIndex((st) => /node scripts\/ci-mtimes\.mjs restore native\/target/.test(st.run ?? ""));
    assert.ok(cap >= 0 && dates > cap, `${j}: an oversized target goes cold before dep-info can backdate its sources`);
  }
  // The failing cache restored about 5.21 GB compressed into a 25 GB dynamic dev drive. Its own log gives the real
  // extracted size and free space; main's post-build measurement is before the save, including native clippy.
  assert.ok(job("windows").steps.some((st) => /Get-PSDrive -Name C,D,E/.test(st.run ?? "")));
  const saved = winSteps.findIndex((st) => /actions\/cache\/save@/.test(st.uses ?? ""));
  const measured = winSteps.findIndex((st) => /du -sh native\/target/.test(st.run ?? ""));
  assert.ok(measured > mainLint && measured < saved, "windows: the final target size is logged after clippy and before save");
  // Every job stops at 15 minutes instead of dragging; no debuginfo (most of the link time and of the cache); a run that fails still leaves its
  // build in the cache, so the next run does not start cold.
  assert.equal(doc.env.CARGO_INCREMENTAL, "0");
  assert.equal(doc.env.CARGO_PROFILE_DEV_DEBUG, "0");
  assert.equal(doc.env.CARGO_PROFILE_TEST_DEBUG, "0");
  // Every job stops at 15 minutes, but the native ones: with no cached target they build for 19 minutes on macOS and 20
  // on Windows before 7 of tests, and a job cut off there fails the pull request for a cache it could not have. They
  // keep 35 until a pull request has been seen to restore main's target; then they go to 15.
  // rust-macos builds, tests and lints the whole root workspace, cold when main's target is not cached: 30.
  // rust-windows: the same on a Windows runner, which built the native app for 20 minutes cold: 35.
  const slow = { "native-clippy": 35, macos: 35, windows: 35, "windows-tests": 35, "rust-macos": 30, "rust-windows": 35, "rust-windows-tests": 35 };
  // Both workflows that build on a pull request are held to the same cache rules: ci.yml and windows-tests.yml.
  const built = [...Object.entries(doc.jobs), ...Object.entries(wt.jobs).filter(([j]) => j !== "changes")];
  for (const [j, d] of built) {
    assert.ok(Number(d["timeout-minutes"]) <= (slow[j] ?? 15), `${j}: timeout-minutes ${d["timeout-minutes"]} is over ${slow[j] ?? 15}`);
    for (const st of d.steps) if (/Swatinem\/rust-cache@/.test(st.uses ?? "")) assert.equal(String(st.with?.["cache-on-failure"]), "true", `${j}: rust-cache keeps a failed run's build`);
  }
  // The cached target dirs. Only main saves one, and only after its build finished; a pull request restores main's and
  // never saves. The repository's caches are capped at 10 GB: with a gigabyte saved per pull request GitHub evicted
  // main's newest macOS target, and every pull request built cold (19 minutes) until its job was cut off.
  for (const j of ["rust", "rust-macos", "rust-windows", "macos", "windows"]) {
    const st = job(j).steps;
    const build = st.find((s) => s.id === "build");
    assert.match(build.run, /--no-run/, `${j}: the build step builds the tests`);
    assert.match(build.run.trim().split("\n").at(-1), /^node scripts\/ci-mtimes\.mjs stamp /, `${j}: the stamp is written after the build, in the same step`);
    const first = job(j).strategy ? "matrix.part == 1 && " : "";
    assert.equal(st.find((s) => /actions\/cache\/save@/.test(s.uses ?? "")).if, `always() && ${first}github.ref == 'refs/heads/main' && steps.build.outcome == 'success'`, `${j}: when the target is saved`);
  }
  // No step of a pull request's run saves any cache: the registry caches rust-cache keeps are main's to save too.
  for (const [j, st] of built.flatMap(([j, d]) => d.steps.map((st) => [j, st]))) {
    if (/Swatinem\/rust-cache@/.test(st.uses ?? "")) assert.equal(st.with["save-if"], ["windows-tests", "rust-windows-tests", "native-clippy"].includes(j) ? false : "${{ github.ref == 'refs/heads/main' }}", `${j}: rust-cache saves on main only, and windows-tests never`);
    if (/actions\/cache@/.test(st.uses ?? "")) assert.fail(`${j}: actions/cache saves on every ref; use cache/restore and a main-only cache/save`);
    if (/actions\/cache\/save@/.test(st.uses ?? "")) assert.match(st.if, /github\.ref == 'refs\/heads\/main'/, `${j}: only main saves`);
  }
  // No step of this workflow reports without failing its job: a red anywhere turns `checks` red. (The Windows native tests,
  // which may, run in windows-tests.yml.)
  for (const [j, s] of Object.entries(doc.jobs).flatMap(([j, d]) => (d.steps ?? []).map((s) => [j, s]))) {
    if (!s["continue-on-error"]) continue;
    assert.fail(`${j}: "${s.name}" may not continue on error`);
  }
  const scan = job("secrets").steps.find((s) => /gitleaks\/gitleaks-action@/.test(s.uses ?? ""));
  assert.ok(scan, "a secret scan");
  // gitleaks-action runs 8.24.3 by default, which ignores [[allowlists]] (a run of it found all 22 fixtures); 8.26 and later read them.
  const [maj, min] = String(scan.env?.GITLEAKS_VERSION ?? "").split(".").map(Number);
  assert.ok(maj > 8 || (maj === 8 && min >= 26), `GITLEAKS_VERSION 8.26 or later: ${scan.env?.GITLEAKS_VERSION}`);
  for (const j of ["lint", "rust", "macos", "windows", "windows-tests", "native-clippy"]) assert.ok(job(j).steps.some((s) => /Swatinem\/rust-cache@/.test(s.uses ?? "")), `${j} caches with rust-cache`);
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
  // The one required job waits on every other job of this workflow, so the run ends when the required jobs end and a red one
  // can be re-run at once. The Windows tests cannot fail their job, so they run in windows-tests.yml.
  // Inside this workflow they held a red required job's re-run until they ended, since GitHub re-runs a job only once its run
  // has ended. Their checks still show on the pull request; a failing test shows in its step's log, the check stays green.
  const required = others;
  assert.deepEqual([doc.jobs.checks.needs].flat().sort(), required.sort(), "no job outside checks.needs sits in the checks' workflow");
  assert.ok(!job("windows-tests").steps.some((s) => /actions\/cache\/save@/.test(s.uses ?? "")), "windows-tests saves nothing: the required windows job saves the target");
  // rust-cache names its entry after the job unless given a shared key: windows-tests shares the windows job's registry
  // entry, so main does not keep a second copy of the same registry.
  const sharedKey = (j) => job(j).steps.find((s) => /Swatinem\/rust-cache@/.test(s.uses ?? "")).with["shared-key"];
  for (const j of ["windows-tests", "native-clippy"]) assert.equal(sharedKey(j), "windows", `${j} saves no registry of its own`);
  assert.equal(sharedKey("windows"), undefined, "the windows job keeps the key it has");
  assert.equal(doc.jobs.checks.if, "always()", "a failed or skipped job turns it red, never skipped");
  // A pull request skips a long job when it reaches nothing that job builds or reads, and only these jobs: the ones that
  // build the native workspace (answer `native`), the one that tests the desktop package on macOS (answer `desktop`), and
  // the jobs named after an answer that is a set of folders (site, fidelity, formal), each running what those folders hold.
  // The changes job decides (scripts/ci-changes.mjs, from the pull request's own diff), a push to main runs everything,
  // and `checks` takes a skip as a pass only on that job's word (scripts/ci-changes.test.mjs).
  const answer = Object.fromEntries(others.flatMap((j) => {
    if (run(j).includes(`--manifest-path ${TARGETS.native.manifest}`)) return [[j, "native"]];
    if (/cargo nextest run --workspace --locked/.test(run(j)) && !run(j).includes("--manifest-path")) {
      if (/macos/.test(runner(j))) return [[j, "desktop"]];
      if (/windows/.test(runner(j))) return [[j, "windows-root"]];
    }
    if (TARGETS[j]?.dirs) return [[j, j]];
    return [];
  }));
  assert.deepEqual(answer, { "rust-macos": "desktop", "rust-windows": "windows-root", "native-clippy": "native", macos: "native", windows: "native", site: "site", fidelity: "fidelity", formal: "formal" });
  for (const t of ["site", "fidelity", "formal"]) for (const d of TARGETS[t].dirs) assert.ok(run(t).includes(d), `the ${t} job runs what ${d} holds`);
  // Each runs the command the local gate ran (verify.mjs), and every download is checked against its sha256 before use.
  assert.match(run("site"), /npm ci --prefix site[\s\S]*npm run build --prefix site[\s\S]*files="\$\(ls site\/tests\/\*\.test\.mjs \| grep -v '\/browser\\\.test\\\.mjs\$'\)"[\s\S]*node --test --test-reporter=tap \$files site-nova\/tests\/\*\.test\.mjs/);
  // Every site test the step finds runs: the colour test is back, the site's night and the app's glass are the book's.
  assert.ok(!/--test-skip-pattern|--test-name-pattern/.test(run("site")), "the site job skips no test by name");
  assert.match(run("fidelity"), /python -m pytest tools\/fidelity\/tests -q/);
  assert.match(run("formal"), /TLA2TOOLS="\$RUNNER_TEMP\/tla2tools\.jar" node scripts\/formal-check\.mjs/);
  const fetches = [...run("formal").matchAll(/^\s*fetch (\S+) (https:\S+) ([0-9a-f]{64})$/gm)];
  assert.equal(fetches.length, 2, "the TLA+ jar and elan, each with its hash");
  assert.match(run("formal"), /fetch\(\) \{ curl [^\n]*-o "\$t\/\$1" "\$2" [^\n]*; echo "\$3  \$t\/\$1" \| sha256sum -c -; \}/, "fetch checks the hash right after the download");
  assert.ok(TARGETS.desktop.mac && !TARGETS.native.mac, "the desktop tests take only macOS-only code; the app takes all of it");
  assert.ok(TARGETS.desktop.manifest === "Cargo.toml" && !TARGETS.desktop.packages, "the desktop job takes the whole root workspace");
  assert.match(String(doc.env.MACOS_TESTS), /^package\(seq-shell\) & /, "the macOS-only tests are one package's (ci-changes reads it from there)");
  for (const j of others) {
    assert.equal(job(j).if, answer[j] ? `needs.changes.outputs.${answer[j]} == 'true'` : undefined, `${j}: only these jobs may be skipped`);
    if (answer[j]) assert.deepEqual([job(j).needs].flat(), ["changes"], `${j} waits for the changes job`);
  }
  assert.match(runner("changes"), /ubuntu/);
  // Contract change: an output per answer, and the macOS root job's test filter beside its answer.
  const outputs = [...Object.keys(TARGETS), "desktop-tests", "native-tests"];
  assert.deepEqual(job("changes").outputs, Object.fromEntries(outputs.map((t) => [t, `\${{ steps.reach.outputs.${t} }}`])));
  assert.deepEqual(Object.keys(job("changes").outputs).sort(), outputs.sort(), "an output per answer");
  const diff = job("changes").steps.find((s) => s.id === "reach");
  assert.match(diff.run, /"\$EVENT" = pull_request \]; then node scripts\/ci-changes\.mjs reach HEAD\^1 HEAD; else node scripts\/ci-changes\.mjs reach; fi/, "the merge commit against its first parent, main; any other event runs everything");
  assert.equal(diff.env.EVENT, "${{ github.event_name }}");
  assert.equal(job("changes").steps.find((s) => /actions\/checkout@/.test(s.uses ?? "")).with["fetch-depth"], 2, "the merge commit and its parents");
  const verdict = job("checks").steps.find((s) => s.run);
  assert.equal(verdict.run.trim(), "node scripts/ci-changes.mjs verdict");
  // The verdict's sparse checkout holds ci-changes.mjs and every script it imports, read from its source: a missing one
  // fails the import and turns `checks` red on every pull request.
  const imports = [...fs.readFileSync(path.join(ROOT, "scripts/ci-changes.mjs"), "utf8").matchAll(/^import .* from "\.\/([\w.-]+)";$/gm)].map((m) => `scripts/${m[1]}`);
  assert.ok(imports.length > 0, "control: ci-changes.mjs's own imports are read");
  for (const j of ["checks", "fast-gate"]) {
    const sparse = String(job(j).steps.find((s) => /actions\/checkout@/.test(s.uses ?? "")).with["sparse-checkout"]).split(/\s+/).filter(Boolean);
    for (const f of ["scripts/ci-changes.mjs", ...imports]) assert.ok(sparse.includes(f), `the ${j} job checks out ${f}`);
  }
  assert.equal(verdict.env.NEEDS, "${{ toJSON(needs) }}");
  const requiredAnswer = Object.fromEntries(Object.entries(answer).filter(([j]) => required.includes(j)));
  assert.deepEqual(Object.fromEntries(verdict.env.SKIPPABLE.split(" ").map((s) => s.split(":"))), requiredAnswer, "the verdict may take a skip for exactly these jobs, each on its own answer");
  // The app embeds its build commit; one fixed name in CI keeps a new commit from rebuilding the app crate. 12 hex digits,
  // as a checkout's own build embeds (native/app/src/main.rs a_build_from_a_checkout_names_its_commit).
  assert.match(String(doc.env.NOVA_BUILD_COMMIT), /^[0-9a-f]{12}$/);
  // windows-tests.yml: on every pull request and push to main, the same answer as ci.yml's changes job decides whether the
  // native app is reached; it restores the target main's windows job saves, saves nothing and its tests may not fail it.
  assert.deepEqual(Object.keys(wt.on).sort(), ["pull_request", "push"]);
  assert.deepEqual(wt.on.push.branches, ["main"]);
  assert.deepEqual(wt.permissions, { contents: "read" });
  assert.equal(wt.concurrency["cancel-in-progress"], doc.concurrency["cancel-in-progress"], "a new push cancels the run it replaces, as in ci.yml");
  assert.match(wt.concurrency.group, /github\.ref/);
  assert.notEqual(wt.concurrency.group, doc.concurrency.group, "its own group: a shared one would cancel ci.yml's run");
  assert.deepEqual(wt.jobs.changes, doc.jobs.changes, "the same changes job as ci.yml");
  assert.deepEqual(Object.keys(wt.jobs).sort(), ["changes", "rust-windows-tests", "windows-tests"]);
  assert.equal(wt.jobs["windows-tests"].if, "needs.changes.outputs.native == 'true'");
  assert.deepEqual([wt.jobs["windows-tests"].needs].flat(), ["changes"]);
  assert.ok(Number(wt.jobs["windows-tests"]["timeout-minutes"]) <= 35);
  assert.deepEqual(restoreOf("windows-tests"), restoreOf("windows"), "windows-tests restores the windows job's target");
  for (const st of wt.jobs["windows-tests"].steps) {
    if (/Swatinem\/rust-cache@/.test(st.uses ?? "")) assert.equal(st.with["save-if"], false, "windows-tests saves no registry");
    if (st["continue-on-error"]) assert.match(st.run ?? "", /cargo nextest run --locked --manifest-path native\/Cargo\.toml --workspace -j 4 --no-fail-fast --partition/, `windows-tests: only the tests may continue on error: "${st.name}"`);
  }
  assert.ok(wt.jobs["windows-tests"].steps.some((st) => st["continue-on-error"]), "the Windows tests show their reds without failing the job");
  assert.deepEqual(wt.env, doc.env, "the same build settings as ci.yml, so the restored target is not rebuilt");
  const text = fs.readFileSync(PUB.get("ci.yml"), "utf8");
  for (const bad of [/action-gh-release/, /gh release/, /signtool/i, /contents:\s*write/, /npm publish/, /cargo publish/]) assert.doesNotMatch(text, bad, `ci.yml never signs or publishes (${bad})`);
});

test("AGENTS.md and CONTRIBUTING.md name the `checks` job and the commands its jobs run", () => {
  const doc = (f) => fs.readFileSync(fs.existsSync(path.join(PUBLIC, f)) ? path.join(PUBLIC, f) : path.join(ROOT, f), "utf8");
  const ci = fs.readFileSync(PUB.get("ci.yml"), "utf8");
  for (const f of ["AGENTS.md", "CONTRIBUTING.md"]) {
    const text = doc(f);
    assert.match(text, /`checks`/, `${f} says a pull request must pass checks`);
    for (const cmd of ["cargo fmt --all -- --check", "cargo clippy --workspace --all-targets --locked -- -D warnings", "node --test 'scripts/*.test.mjs'", "cargo nextest run --workspace --locked", "cargo nextest run --locked --manifest-path native/Cargo.toml --workspace --no-run", "cargo nextest run --locked --manifest-path native/Cargo.toml --workspace", "cargo clippy --locked --manifest-path native/Cargo.toml --workspace --all-targets -- -D warnings", "native/tools/bundle_macos_test.py"]) {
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
      return spawnSync("bash", ["--noprofile", "--norc", "-eo", "pipefail", "step.sh"], { cwd: dir, encoding: "utf8", windowsHide: true, env: { ...process.env, PATH: `${path.join(dir, "bin")}${path.delimiter}${process.env.PATH}`, RUNNER_TEMP: path.join(dir, "tmp") } });
    } finally { fs.rmSync(dir, { recursive: true, force: true }); }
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
  assert.ok(found.length >= 6, `control: the Dev Drive steps are found by their action (${found.length})`);
  for (const { f, p } of all) assert.deepEqual(small(load(p)), [], `${f}: every Dev Drive has at least ${MIN_GB} GB`);
  const planted = { jobs: { j: { steps: [{ uses: "samypr100/setup-dev-drive@abc", with: { "drive-size": "25GB" } }] } } };
  assert.deepEqual(small(planted), ["j: drive-size 25GB"], "control: a 25 GB Dev Drive is caught");
  assert.deepEqual(small({ jobs: { j: { steps: [{ uses: "samypr100/setup-dev-drive@abc", with: {} }] } } }), ["j: drive-size undefined"], "control: the 2 GB default is caught");
  assert.deepEqual(small({ jobs: { j: { steps: [{ uses: "samypr100/setup-dev-drive@abc", with: { "drive-size": `${MIN_GB}GB` } }] } } }), [], "control: the minimum passes");
});
