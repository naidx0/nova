// Run: node --test scripts/selection-proof.test.mjs
// PROOF that `touched` cannot hide a real change. Selection only narrows PR feedback, so it must never select nothing for a
// file whose change could break something. The subject set is derived from `git ls-files`, not hand-listed: add a file in a
// new place and it is covered, or this fails naming it.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { plan, buildContext, nativeArea, scenesModule, stripLineComments } from "./touched.mjs";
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

// Known gap, stated so it cannot grow quietly: standalone crates that are members of neither Cargo workspace, so no gate step
// builds or tests them (the perf probe; the perf probe's drift is guarded by seq-guards/perf_probe_drift).
const STANDALONE = ["tools/perf/probe/"];

test("every Rust source file selects the tests that run it", () => {
  const miss = [];
  for (const f of files.filter((x) => x.endsWith(".rs") && !OUTSIDE.test(x) && !STANDALONE.some((d) => x.startsWith(d)))) {
    const p = plan([f], ctx);
    const native = f.startsWith("native/");
    if (native ? !p.selected["native tests"] : !p.selected["rust tests"]) miss.push(f);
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
  const sample = ["crates", "native", "scripts", "site"].map((d) => files.find((f) => f.startsWith(`${d}/`) && /\.(rs|mjs|ts|astro)$/.test(f))).filter(Boolean);
  assert.ok(sample.length >= 3, `sample ${sample}`);
  for (const f of sample) assert.notDeepEqual(chosen(plan([f], ctx)), [], `${f} must not be hideable`);
});

test("the standalone-crate gap is exactly what it says: each is outside both workspaces and still has a manifest", () => {
  const inWorkspace = (dir) => meta.packages.some((p) => p.manifest_path.replaceAll("\\", "/").includes(`/${dir}`));
  for (const d of STANDALONE) {
    assert.ok(files.includes(`${d}Cargo.toml`), `${d} has no Cargo.toml: drop it from STANDALONE`);
    assert.ok(!inWorkspace(d), `${d} is now in the workspace: drop it from STANDALONE so its tests are required`);
  }
});

// A scenes file outside a page area selects only the tests of the scenes files that can reach its items (touched.mjs scenesReach).
// The proof: computed here on its own from the real tree, every scenes file that names a narrowed file's module, and through a
// non-area file every file that names that one, is covered by the filter, or the file runs every scenes test.
const SCENES = files.filter((f) => f.startsWith("native/scenes/src/") && f.endsWith(".rs"));
const scenesText = new Map(SCENES.map((f) => [f, stripLineComments(fs.readFileSync(path.join(ROOT, f), "utf8"))]));
const namesModule = (g, f) => { const stem = path.posix.basename(f, ".rs"); return !g.endsWith("/src/lib.rs") && new RegExp(`\\b${stem}::|::${stem}\\b`).test(scenesText.get(g)); };
export const uncovered = (f, prefixes) => {
  const covered = (g) => prefixes.some((p) => (nativeArea(g) ?? scenesModule(g)).startsWith(p));
  const miss = [], seen = new Set([f]), queue = [f];
  while (queue.length) {
    const x = queue.shift();
    for (const g of SCENES) {
      if (seen.has(g) || !namesModule(g, x)) continue;
      seen.add(g);
      if (!covered(g)) miss.push(`${g} (names ${x})`);
      if (!nativeArea(g)) queue.push(g);
    }
  }
  return miss;
};

test("a narrowed scenes change covers every scenes file that can reach it", () => {
  assert.ok(SCENES.length > 150, `${SCENES.length} scenes files: the scan lost the tree`);
  let narrowed = 0;
  const miss = [];
  for (const f of SCENES) {
    const p = plan([f], ctx);
    if (p.run.nativePkgs.has("nova-scenes") || nativeArea(f)) continue;
    narrowed++;
    miss.push(...uncovered(f, [...p.run.nativeAreas]).map((m) => `${f}: ${m}`));
  }
  assert.ok(narrowed >= 10, `only ${narrowed} scenes files narrowed: the walk stopped narrowing`);
  assert.deepEqual(miss, []);
});

test("control: a filter that drops a reaching file is caught", () => {
  const f = "native/scenes/src/registry.rs", prefixes = [...plan([f], ctx).run.nativeAreas];
  assert.deepEqual(uncovered(f, prefixes), []);
  assert.ok(uncovered(f, prefixes.filter((p) => !p.startsWith("pages::home::"))).length > 0, "pages::home names registry; leaving it out must show");
});

test("a source-relative native include selects the native tests that compile it", () => {
  for (const f of ["assets/marks/bodies/book.json", "docs/brand/concepts/good-company/logo/nova-eyes.svg", "docs/brand/concepts/good-company/BRAND.md"]) {
    const p = plan([f], ctx);
    assert.ok(p.selected["native tests"], `${f} is compiled into a native crate`);
  }
  assert.ok(!plan(["docs/unreferenced-selection-proof.md"], ctx).selected["native tests"], "an unrelated doc still does not widen to native tests");
});
