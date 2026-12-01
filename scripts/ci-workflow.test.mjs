// Run: node --test scripts/ci-workflow.test.mjs
// The CI workflows (.github/workflows/*.yml) checked as data, since actionlint is not installed here: each file parses (PyYAML:
// on Windows the python on PATH has it; on macOS and Linux sh scripts/setup-dev.sh puts it in .venv-dev), has only keys the workflow syntax knows, pins every action to a commit, never
// puts an event field straight into a shell line, and ci.yml holds the tiers docs/WORKFLOW.md describes. Also the two helpers
// the workflow runs: scripts/audit-gate.mjs (fail on high or critical only) and scripts/ci-summary.mjs (failures first).
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { cvss3Score, severityOf, gate } from "./audit-gate.mjs";
import { failedSteps, summary } from "./ci-summary.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const WF = path.join(ROOT, ".github", "workflows");
const PY = "import sys, json, yaml\nprint(json.dumps(yaml.safe_load(open(sys.argv[1], encoding='utf-8')), default=str))";
function load(file) {
  const r = spawnSync(process.platform === "win32" ? "python" : "python3", ["-I", "-c", PY, file], { encoding: "utf8", windowsHide: true });
  assert.equal(r.status, 0, `${file} must parse as YAML (PyYAML: python -m pip install pyyaml, or sh scripts/setup-dev.sh off Windows): ${r.stderr}`);
  const doc = JSON.parse(r.stdout);
  if ("true" in doc && !("on" in doc)) { doc.on = doc.true; delete doc.true; } // YAML 1.1 reads the key `on` as true
  return doc;
}
// The public repository's own workflows live in public/.github/workflows here (scripts/public-tree.mjs puts them in place); there they
// are in .github/workflows. Either way they are checked like the rest.
const PUBLIC_WF = path.join(ROOT, "public", ".github", "workflows");
const wfPath = (f) => (fs.existsSync(path.join(WF, f)) ? path.join(WF, f) : path.join(PUBLIC_WF, f));
const files = [...new Set([WF, PUBLIC_WF].filter((d) => fs.existsSync(d)).flatMap((d) => fs.readdirSync(d)).filter((f) => /\.ya?ml$/.test(f)))];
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

test("ci.yml: T1 on pull requests and pushes, T2 nightly, security always, never signed or published", () => {
  const doc = load(path.join(WF, "ci.yml"));
  // Changed contract (owner, Oct 31 2026: no paid GitHub Actions): the workflow runs only by hand; the tiers run locally.
  assert.deepEqual(Object.keys(doc.on), ["workflow_dispatch"], "manual only: no push, pull request or schedule trigger");
  assert.deepEqual(doc.on.workflow_dispatch.inputs.run.options, ["nightly"]);
  const run = (job) => doc.jobs[job].steps.map((s) => s.run ?? "").join("\n");
  const t = doc.jobs.touched;
  assert.match(t.if, /pull_request/); assert.match(t.if, /push/);
  assert.match(run("touched"), /cargo fmt --all -- --check/);
  assert.match(run("touched"), /scripts\/verify\.mjs touched --base/);
  assert.match(t.steps.find((s) => s.id === "base").run, /origin\/\$BASE_REF/, "a pull request against its target branch");
  assert.match(t.steps.find((s) => s.id === "base").run, /\$BEFORE/, "a push against the previous main");
  for (const job of ["nightly", "nightly-linux"]) assert.match(doc.jobs[job].if, /schedule/);
  assert.match(run("nightly"), /scripts\/verify\.mjs all/, "the full suite");
  for (const job of ["touched", "nightly"]) assert.ok(doc.jobs[job].steps.some((s) => s.if === "always()" && /ci-summary/.test(s.run ?? "")), `${job} summarises failures on the run page`);
  assert.equal(doc.jobs.security.if, undefined, "security runs on every event");
  assert.match(run("security"), /cargo audit/); assert.match(run("security"), /npm audit --omit=dev/); assert.match(run("security"), /audit-gate\.mjs/);
  assert.ok(doc.jobs.security.steps.some((s) => /gitleaks\/gitleaks-action@/.test(s.uses ?? "")), "a secret scan");
  assert.match(run("security"), /cargo test -p seq-guards/); assert.match(run("security"), /command -v "\$c"/);
  assert.equal(doc.jobs.installer, undefined, "no installer job: the old shell is retired, the native bundle job is native-macos.yml");
  const all = fs.readFileSync(path.join(WF, "ci.yml"), "utf8");
  for (const bad of [/action-gh-release/, /gh release/, /signtool/i, /TAURI_SIGNING_PRIVATE_KEY/, /contents:\s*write/, /npm publish/, /cargo publish/]) assert.doesNotMatch(all, bad, `ci.yml never signs or publishes (${bad})`);
  assert.deepEqual(doc.permissions, { contents: "read" });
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
  assert.ok(gated.some((g) => g.f === "release.yml") && gated.some((g) => g.f === "ci.yml"), `found the release build and the nightly: ${gated.map((g) => g.f + " " + g.name)}`);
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

test("every uploaded artifact path is free of . and .. segments (upload-artifact rejects them, so the report was never kept)", () => {
  let uploads = 0;
  for (const f of files) {
    for (const { job, i, s } of steps(load(wfPath(f)))) {
      if (!/actions\/upload-artifact@/.test(s.uses ?? "")) continue;
      uploads++;
      for (const p of String(s.with?.path ?? "").split("\n").filter(Boolean)) assert.doesNotMatch(p, /(^|[\\/])\.\.?([\\/]|$)/, `${f} ${job} step ${i + 1}: ${p}`);
    }
  }
  assert.ok(uploads >= 3, "found the uploads (ci.yml reports, ci-linux.yml report, native-macos.yml app)");
});

test("native-macos.yml checks and zips the app bundle_macos.py makes", () => {
  const app = fs.readFileSync(path.join(ROOT, "native", "tools", "bundle_macos.py"), "utf8").match(/^APP = "([^"]+\.app)"/m)?.[1];
  assert.ok(app, "bundle_macos.py names its APP");
  const text = fs.readFileSync(wfPath("native-macos.yml"), "utf8");
  const named = [...text.matchAll(/dist-native\/([\w.-]+\.app)\b/g)].map((m) => m[1]);
  assert.ok(named.length >= 3, "the bundle step reads the app");
  for (const n of named) assert.equal(n, app, `native-macos.yml reads dist-native/${n}, bundle_macos.py writes ${app}`);
  // cargo test runs the native tests as threads of one process; the motion tests then share a clock and 50 of them went red.
  const tests = load(wfPath("native-macos.yml")).jobs.app.steps.map((s) => s.run ?? "").join("\n");
  assert.match(tests, /cargo nextest run --locked --manifest-path native\/Cargo\.toml/);
  assert.doesNotMatch(tests, /cargo test [^\n]*native\/Cargo\.toml/);
  // The macOS runner image has Reduce motion on, which the kit reads: 33 motion tests went red until it was turned off.
  for (const f of ["native-macos.yml", "pr.yml"]) {
    const job = Object.values(load(wfPath(f)).jobs).find((j) => j.steps.some((s) => /nextest run[^\n]*native\/Cargo\.toml/.test(s.run ?? "")));
    const at = (re) => job.steps.findIndex((s) => re.test(s.run ?? ""));
    assert.ok(at(/reduceMotion -bool false/) >= 0 && at(/reduceMotion -bool false/) < at(/nextest run[^\n]*native/), `${f}: Reduce motion off before the native tests`);
  }
});

test("the public pull request check: on every pull request and push to main, fmt, clippy, tests, scripts and the native app, one required job", () => {
  // Owner, Dec 1 2026: "you should do all the checks out there as well" -- on the public repository Actions are free, so its PR check
  // runs on GitHub; codeforge's own workflows stay manual (ci.yml above).
  const doc = load(wfPath("pr.yml"));
  assert.deepEqual(Object.keys(doc.on).sort(), ["pull_request", "push"]);
  assert.deepEqual(doc.on.push.branches, ["main"]);
  assert.deepEqual(doc.permissions, { contents: "read" });
  const run = (job) => doc.jobs[job].steps.map((s) => s.run ?? "").join("\n");
  assert.match(run("lint"), /cargo fmt --all -- --check/);
  assert.match(run("lint"), /cargo clippy --workspace --all-targets --locked -- -D warnings/);
  assert.match(run("lint"), /libdbus-1-dev/, "keyring's dbus headers, or clippy cannot build on Linux");
  assert.match(run("rust"), /cargo nextest run --workspace --locked/, "a process per test, as the private gate runs them");
  assert.match(run("scripts"), /node --test scripts\/\*\.test\.mjs/); assert.match(run("scripts"), /pyyaml/);
  assert.match(run("native"), /cargo build --locked --manifest-path native\/Cargo\.toml/);
  assert.match(run("native"), /cargo nextest run --locked --manifest-path native\/Cargo\.toml/, "the motion tests need a process each");
  for (const job of ["lint", "rust", "native"]) assert.ok(doc.jobs[job].steps.some((s) => /Swatinem\/rust-cache@/.test(s.uses ?? "")), `${job} caches with rust-cache`);
  const others = Object.keys(doc.jobs).filter((j) => j !== "checks");
  assert.deepEqual([doc.jobs.checks.needs].flat().sort(), others.sort(), "the required job waits on every other job");
  assert.equal(doc.jobs.checks.if, "always()", "a failed or skipped job turns it red, not skipped");
});

/** The allowlists of a gitleaks config that would let a pattern through anywhere: a regex not tied to a path, or one with no AND. */
function repoWideAllows(toml) {
  return toml.split(/^\[\[allowlists\]\]\s*$/m).slice(1).filter((b) => /^\s*(regexes|stopwords)\s*=/m.test(b) && !(/^\s*paths\s*=/m.test(b) && /^\s*condition\s*=\s*"AND"/m.test(b)));
}

test("the secret scan's allowlist names fixture files and frozen commits only, never a pattern repo-wide", () => {
  const cfg = [path.join(ROOT, ".gitleaks.toml"), path.join(ROOT, "public", ".gitleaks.toml")].find((p) => fs.existsSync(p));
  assert.ok(cfg, "a .gitleaks.toml (public/ here, the root in the public tree)");
  const toml = fs.readFileSync(cfg, "utf8");
  assert.match(toml, /^useDefault = true$/m, "on top of gitleaks' own rules");
  // gitleaks-action runs 8.24.3 by default, which ignores [[allowlists]] (a run of it found all 22 fixtures); 8.26 and later read them.
  const scan = steps(load(wfPath("ci.yml"))).find(({ s }) => /gitleaks\/gitleaks-action@/.test(s.uses ?? ""));
  const [maj, min] = String(scan.s.env?.GITLEAKS_VERSION ?? "").split(".").map(Number);
  assert.ok(maj > 8 || (maj === 8 && min >= 26), `the secret scan pins GITLEAKS_VERSION to 8.26 or later: ${scan.s.env?.GITLEAKS_VERSION}`);
  assert.deepEqual(repoWideAllows(toml), []);
  // Planted: a bare regex allow, and one with a path but no AND (gitleaks reads that as either), are caught.
  assert.equal(repoWideAllows('[[allowlists]]\nregexes = ["AKIA"]\n').length, 1);
  assert.equal(repoWideAllows('[[allowlists]]\npaths = ["a"]\nregexes = ["AKIA"]\n').length, 1);
  // A whole-file allow (no AND with a value) is for a test or fixture file only.
  for (const b of toml.split(/^\[\[allowlists\]\]\s*$/m).slice(1).filter((b) => !/condition\s*=\s*"AND"/.test(b))) {
    for (const p of b.match(/^paths = \[(.*)\]$/m)?.[1].split(",") ?? []) assert.match(p, /tests|fixtures/, `a whole-file allow is a test or fixture: ${p}`);
  }
});
