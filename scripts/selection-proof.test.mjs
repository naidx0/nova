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
    if (!plan([f], ctx).selected["rust tests"]) miss.push(f);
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

test("every production Cargo package belongs to the tested workspace", () => {
  const members = new Set(meta.packages.map(p => path.relative(ROOT, p.manifest_path).split(path.sep).join("/")));
  const outside = paths => paths.filter(f => f.endsWith("/Cargo.toml") && !members.has(f));
  assert.deepEqual(outside(files), []);
  assert.deepEqual(outside(["tools/other/Cargo.toml", "crates/core/Cargo.toml"]), ["tools/other/Cargo.toml"]);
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
  for(const f of ["Nova-Electron.cmd","scripts/desktop-check.mjs","docs/design/v2/GPUI-CONTRACT.md","docs/brand/concepts/good-company/BRAND.md",".claude/skills/verify-nova/verify-nova.mjs"]) {
    assert.ok(fs.existsSync(path.join(ROOT,f)),f);
    assert.ok(plan([f],ctx).selected["desktop tests"],f);
  }
  assert.ok(!plan(["docs/unreferenced-selection-proof.md"],ctx).selected["desktop tests"]);
});
