// Run: node --test scripts/selection-proof.test.mjs
// PROOF that `touched` cannot hide a real change. Selection only narrows PR feedback, so it must never select nothing for a
// file whose change could break something. The subject set is derived from `git ls-files`, not hand-listed: add a file in a
// new place and it is covered, or this fails naming it.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { plan, buildContext } from "./touched.mjs";
import { load } from "./yaml.mjs";
import fs from "node:fs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const run = (cmd, args) => spawnSync(cmd, args, { cwd: ROOT, encoding: "utf8", maxBuffer: 1 << 28, windowsHide: true });
const files = run("git", ["ls-files"]).stdout.split("\n").filter(Boolean);
const meta = JSON.parse(run("cargo", ["metadata", "--no-deps", "--format-version", "1"]).stdout);
const ctx = buildContext(ROOT, { meta });
const chosen = (p) => Object.keys(p.selected).filter((k) => p.selected[k]);

// Not built or run by the gate on purpose: agent role prompts, the factory's notes, and non-code assets.
const OUTSIDE = /^(\.claude\/agents|factory)\//;
const ASSET = /\.(md|txt|png|jpe?g|svg|gif|ico|webp|pdf|woff2?|ttf|otf|mp4|webm|zip)$/i;

/** The files `select` picks nothing for that are code (or config) and not on the allowlist above. */
export const hidden = (list, select) => list.filter((f) => !OUTSIDE.test(f) && !ASSET.test(f) && chosen(select(f)).length === 0);

test("every tracked code or config file selects at least one check when it changes", () => {
  assert.ok(files.length > 1000, `git ls-files found ${files.length} files; the scan lost the tree`);
  assert.deepEqual(hidden(files, (f) => plan([f], ctx)), []);
});

test("control: a planner that selects nothing for a code file is caught, and the allowlist lets assets through", () => {
  const none = () => plan([], ctx);
  assert.deepEqual(hidden(["crates/core/src/lib.rs", "scripts/a.mjs"], none), ["crates/core/src/lib.rs", "scripts/a.mjs"]);
  assert.deepEqual(hidden(["README.md", "site/public/x.png", ".claude/agents/a.mjs"], none), []);
});

test("every Rust source file selects the tests that run it", () => {
  const miss = [];
  for (const f of files.filter((x) => x.endsWith(".rs") && !OUTSIDE.test(x))) {
    const { selected } = plan([f], ctx);
    if (!selected[f.startsWith("app/") ? "app tests" : "rust tests"]) miss.push(f);
  }
  assert.deepEqual(miss, []);
});

test("every script and site test file selects its own tests", () => {
  const miss = files.filter((f) => /^scripts\/.*\.mjs$/.test(f)).filter((f) => !plan([f], ctx).selected["script tests"]);
  assert.deepEqual(miss, []);
  const site = files.filter((f) => /^site(-nova)?\//.test(f) && /\.(mjs|js|ts|tsx|astro|css|html|json)$/.test(f)).filter((f) => !plan([f], ctx).selected["site tests"] && !plan([f], ctx).selected["script tests"]);
  assert.deepEqual(site, []);
});

test("hiding a change from the planner is visible: no changed paths select no check, a real one does", () => {
  assert.deepEqual(chosen(plan([], ctx)), [], "an empty change set runs nothing: that is the failure a hidden change would cause");
  const sample = ["crates", "desktop", "scripts", "site"].map((d) => files.find((f) => f.startsWith(`${d}/`) && /\.(rs|mjs|ts|astro)$/.test(f))).filter(Boolean);
  assert.ok(sample.length >= 3, `sample ${sample}`);
  for (const f of sample) assert.notDeepEqual(chosen(plan([f], ctx)), [], `${f} must not be hideable`);
});

/** The manifests a workflow's required jobs run `cargo test` or `cargo nextest run` on: the one the command names, else the
 *  one of the folder it runs in. A build without a run (`--no-run`) tests nothing. */
function testedManifests(doc) {
  const required = Object.entries(doc.jobs).filter(([name]) => [doc.jobs.checks.needs].flat().includes(name));
  return new Set(required.flatMap(([, job]) => job.steps.flatMap((step) => {
    const at = step["working-directory"] ?? job.defaults?.run?.["working-directory"] ?? ".";
    const runs = (step.run ?? "").split("\n").filter((line) => /^\s*cargo (test|nextest run)\b/.test(line) && !/--no-run\b/.test(line));
    return runs.map((line) => path.posix.normalize(/--manifest-path[ =](\S+)/.exec(line)?.[1] ?? `${at}/Cargo.toml`));
  })));
}
// Changed expectation: the rule was "every package is a member of the root workspace". The native window needs a nightly and
// patched crates, so it is a workspace of its own, and what matters is that a required CI job tests it there.
test("every production Cargo package is tested in CI: with the root workspace, or by a job through its own manifest", () => {
  const ci = load(path.join(ROOT, ".github/workflows/ci.yml"));
  const members = new Set(meta.packages.map(p => path.relative(ROOT, p.manifest_path).split(path.sep).join("/")));
  const untested = (paths, doc) => {
    const own = testedManifests(doc);
    assert.ok(own.has("Cargo.toml"), "control: a required job tests the root workspace");
    return paths.filter(f => f.endsWith("/Cargo.toml") && !members.has(f) && !own.has(f));
  };
  assert.deepEqual(untested(files, ci), []);
  // Controls: a planted package neither covers; and the window's own package once nothing runs its tests, or only builds
  // them, or runs them where no verdict waits for them.
  assert.ok(files.includes("app/Cargo.toml") && !members.has("app/Cargo.toml"), "the native window is outside the root workspace");
  assert.deepEqual(untested(["tools/other/Cargo.toml", "crates/core/Cargo.toml", "app/Cargo.toml"], ci), ["tools/other/Cargo.toml"]);
  const changed = (change) => { const doc = structuredClone(ci); change(doc.jobs); return untested(["app/Cargo.toml"], doc); };
  const ran = (job) => job.steps.filter((s) => /cargo test/.test(s.run ?? ""));
  assert.deepEqual(changed((jobs) => delete jobs.app), ["app/Cargo.toml"]);
  assert.deepEqual(changed((jobs) => ran(jobs.app).forEach((s) => { s.run = "cargo test --locked --no-run"; })), ["app/Cargo.toml"]);
  assert.deepEqual(changed((jobs) => { jobs.checks.needs = jobs.checks.needs.filter((n) => n !== "app"); }), ["app/Cargo.toml"]);
});

// Every file imported by the renderer or preload takes the build and isolated launch.
const screens = files.filter((f) => f.startsWith("desktop/"));
const uncovered = (list, select) => list.filter(f => !select(f).selected["desktop tests"]);
test("every desktop source reaches the real launch", () => {
  // Changed expectation: the packaged faces ship as .woff2 (desktop/src/fonts), so that is the font type to cover.
  for (const ext of [".tsx",".css",".cjs",".woff2",".ts",".mjs",".json"]) assert.ok(screens.some(f=>f.endsWith(ext)),ext);
  assert.deepEqual(uncovered(screens,f=>plan([f],ctx)),[]);
});
test("control: dropping a renderer dependency is visible", () => {
  const omitted=screens.find(f=>f.endsWith(".tsx"));
  assert.deepEqual(uncovered(screens,f=>plan(f===omitted?[]:[f],ctx)),[omitted]);
});
test("the launcher's external dependencies select the same gate", () => {
  for(const f of ["Nova-Electron.cmd","scripts/desktop-check.mjs","docs/design/v2/GPUI-CONTRACT.md","docs/brand/v2/BRAND.md",".claude/skills/verify-nova/verify-nova.mjs"]) {
    assert.ok(fs.existsSync(path.join(ROOT,f)),f);
    assert.ok(plan([f],ctx).selected["desktop tests"],f);
  }
  assert.ok(!plan(["docs/unreferenced-selection-proof.md"],ctx).selected["desktop tests"]);
});
