// Run: node --test scripts/verify-cache.test.mjs
// The result cache of `verify touched` on a throwaway repository: a check whose inputs are unchanged since its last green run is
// skipped; a changed input (committed, staged, modified or new) runs it again; a change outside its inputs does not; a failed run
// is never stored; a different command or tool version is a different key.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fingerprint, gateInputKey, openCache, withCache } from "./verify-cache.mjs";
import { buildContext, gateCacheInputs } from "./touched.mjs";

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "verify-cache-"));
fs.writeFileSync(path.join(tmp, "gitconfig"), "");
const ENV = { ...process.env, GIT_AUTHOR_NAME: "t", GIT_AUTHOR_EMAIL: "t@example.com", GIT_COMMITTER_NAME: "t", GIT_COMMITTER_EMAIL: "t@example.com", GIT_CONFIG_GLOBAL: path.join(tmp, "gitconfig"), GIT_CONFIG_NOSYSTEM: "1" };
const repo = path.join(tmp, "repo");
const git = (...args) => { const r = spawnSync("git", ["-C", repo, "-c", "core.autocrlf=false", ...args], { encoding: "utf8", windowsHide: true, env: ENV }); assert.equal(r.status, 0, r.stderr); return r.stdout; };
const put = (rel, text) => { const f = path.join(repo, rel); fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, text); };
test.after(() => fs.rmSync(tmp, { recursive: true, force: true }));

test("setup", () => {
  fs.mkdirSync(repo); git("init", "-q", "-b", "main");
  put("crates/a/src/lib.rs", "pub fn f() {}\n"); put("docs/x.md", "# x\n"); put("Cargo.lock", "# lock\n");
  git("add", "-A"); git("-c", "commit.gpgsign=false", "commit", "-q", "-m", "base");
});

test("the fingerprint follows the content of the inputs, not of other paths, staged or not", () => {
  const inputs = ["crates", "Cargo.lock"];
  const a = fingerprint(repo, inputs);
  assert.equal(fingerprint(repo, inputs), a, "stable");
  put("docs/x.md", "# y\n");
  assert.equal(fingerprint(repo, inputs), a, "a docs change is not an input");
  put("crates/a/src/lib.rs", "pub fn f() { }\n");
  const b = fingerprint(repo, inputs);
  assert.notEqual(b, a, "a modified input changes it");
  git("add", "crates/a/src/lib.rs");
  assert.equal(fingerprint(repo, inputs), b, "staging the same content changes nothing");
  put("crates/a/src/new.rs", "pub fn g() {}\n");
  assert.notEqual(fingerprint(repo, inputs), b, "an untracked file under an input counts");
  fs.rmSync(path.join(repo, "crates/a/src/new.rs"));
  assert.equal(fingerprint(repo, inputs), b, "and leaves with it");
  git("checkout", "-q", "--", "."); git("reset", "-q", "--hard");
  assert.equal(fingerprint(repo, inputs), a, "back to the committed content, back to the first print");
});

test("a green check is skipped while its inputs are unchanged and runs again when one changes", async () => {
  const cache = openCache(repo, path.join(tmp, "cache"), { tools: { node: "v1" } });
  let runs = 0;
  const check = async (ok = true) => { runs++; return { ok, report: `r${runs}` }; };
  const key = () => cache.key({ check: "rust tests", cmd: "cargo", args: ["test", "-p", "a"], inputs: ["crates", "Cargo.lock"] });
  assert.equal((await withCache(cache, key(), check)).cached, false);
  assert.equal(runs, 1);
  const hit = await withCache(cache, key(), check);
  assert.equal(hit.cached, true, "same inputs: cached");
  assert.equal(hit.hit.report, "r1", "the hit names the report where it was green");
  assert.equal(runs, 1);
  put("docs/x.md", "# z\n");
  assert.equal((await withCache(cache, key(), check)).cached, true, "a path outside the inputs does not run it");
  put("crates/a/src/lib.rs", "pub fn f() { let _ = 1; }\n");
  assert.equal((await withCache(cache, key(), check)).cached, false, "a changed input runs it again");
  assert.equal(runs, 2);
  assert.equal((await withCache(cache, key(), check)).cached, true, "and that green run is cached in turn");
  git("checkout", "-q", "--", ".");
});

test("a failed run is not stored; another command or another tool version is another key", async () => {
  const cache = openCache(repo, path.join(tmp, "cache2"), { tools: { node: "v1" } });
  let runs = 0;
  const red = async () => { runs++; return { ok: false }; };
  const k = cache.key({ check: "ui e2e", cmd: "node", args: ["--test", "a.e2e.test.mjs"], inputs: ["crates"] });
  await withCache(cache, k, red); await withCache(cache, k, red);
  assert.equal(runs, 2, "red twice: run twice");
  assert.notEqual(cache.key({ check: "ui e2e", cmd: "node", args: ["--test", "b.e2e.test.mjs"], inputs: ["crates"] }), k);
  const other = openCache(repo, path.join(tmp, "cache2"), { tools: { node: "v2" } });
  assert.notEqual(other.key({ check: "ui e2e", cmd: "node", args: ["--test", "a.e2e.test.mjs"], inputs: ["crates"] }), k, "a new node is a new key");
  assert.equal(withCache(null, k, async () => ({ ok: true })) instanceof Promise, true, "no cache (--no-cache): always runs");
});

test("the whole-gate key ignores a merged change outside the selected inputs and turns red inside them", () => {
  const plan = {
    changed: ["crates/a/src/lib.rs"],
    rules: [{ path: "crates/a/src/lib.rs", rule: "rust-crate" }],
    selected: { clippy: ["crate"], "rust tests": ["crate"] },
    run: { fmt: ["crates/a/src/lib.rs"], fmtAll: false, clippy: new Set(["a"]), test: new Set(["a"]), depCheck: false, guards: false, scriptTests: false, scripts: new Set(), formal: false, siteTests: false, tools: false, desktop: false },
    inputs: { rust: ["crates", "Cargo.lock"], scripts: ["scripts"], site: ["site"] },
  };
  const tools = { node: "v1", cargo: "c1", rustc: "r1" };
  const first = gateInputKey(repo, plan, { tools });
  put("docs/x.md", "# moved main\n");
  const moved = { ...plan, changed: [...plan.changed, "docs/x.md"] };
  assert.equal(gateInputKey(repo, moved, { tools }), first, "docs are outside this lane's selected inputs: an earlier green stands even when the merge adds one to the diff");
  put("crates/a/src/lib.rs", "pub fn f() { let _ = 2; }\n");
  assert.notEqual(gateInputKey(repo, plan, { tools }), first, "a merged change inside the inputs invalidates the green");
  git("checkout", "-q", "--", ".");
});

test("the desktop whole-gate key closes over the linked crates, brand files, fixtures and script-test reads", () => {
  const root = path.join(tmp, "desktop-closure-repo");
  fs.mkdirSync(root, { recursive: true });
  const git2 = (...args) => { const r = spawnSync("git", ["-C", root, ...args], { encoding: "utf8", windowsHide: true, env: ENV }); assert.equal(r.status, 0, `${args.join(" ")}: ${r.stderr}`); return r.stdout; };
  const write = (rel, text) => { const f = path.join(root, rel); fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, text); };
  write("crates/a/Cargo.toml", '[package]\nname = "seq-bridge"\nversion = "0.1.0"\nedition = "2021"\n');
  write("crates/a/src/lib.rs", "pub fn a() {}\n");
  write("crates/c/Cargo.toml", '[package]\nname = "c"\nversion = "0.1.0"\nedition = "2021"\n');
  write("crates/c/src/lib.rs", "pub fn c() {}\n");
  write("crates/b/Cargo.toml", '[package]\nname = "b"\nversion = "0.1.0"\nedition = "2021"\n');
  write("crates/b/src/lib.rs", "pub fn b() {}\n");
  write("crates/g/Cargo.toml", '[package]\nname = "seq-guards"\nversion = "0.1.0"\nedition = "2021"\n');
  write("crates/g/tests/agents.rs", 'use std::path::PathBuf;\nfn root() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..") }\n#[test] fn t() { let _ = root().join("AGENTS.md"); let _ = root().join(".github/workflows"); let _ = root().join("assets/icons"); let _ = root().join("tools/perf/probe"); }\n');
  write("AGENTS.md", "agents\n");
  write(".github/workflows/x.yml", "on: push\n");
  write("assets/icons/x.svg", "<svg/>\n");
  write("tools/perf/probe/x.rs", "fn x() {}\n");
  write("crates/d/Cargo.toml", '[package]\nname = "sequence-daemon"\nversion = "0.1.0"\nedition = "2021"\n');
  write("crates/d/src/main.rs", "fn main() {}\n");
  write("desktop/src/app.tsx", "export {};\n");
  write("docs/brand/concepts/good-company/tokens.json", "{}\n");
  write("tests/fixtures/fake-bins/fake-claude", "#!/bin/sh\n");
  write("scripts/helper.mjs", "export const x = 1;\n");
  write("scripts/x.test.mjs", 'import { x } from "./helper.mjs";\n');
  write("docs/x.md", "unrelated\n");
  git2("init", "-q", "-b", "main"); git2("add", "-A"); git2("-c", "commit.gpgsign=false", "commit", "-q", "-m", "base");
  const manifest = path.join(root, "crates/a/Cargo.toml");
  const meta = { workspace_root: root, workspace_members: ["a", "b", "c", "d", "g"], packages: [
    { id: "a", name: "seq-bridge", manifest_path: manifest, dependencies: [{ name: "c" }] },
    { id: "b", name: "b", manifest_path: path.join(root, "crates/b/Cargo.toml"), dependencies: [] },
    { id: "c", name: "c", manifest_path: path.join(root, "crates/c/Cargo.toml"), dependencies: [] },
    { id: "d", name: "sequence-daemon", manifest_path: path.join(root, "crates/d/Cargo.toml"), dependencies: [] },
    { id: "g", name: "seq-guards", manifest_path: path.join(root, "crates/g/Cargo.toml"), dependencies: [] },
  ] };
  const inputs = buildContext(root, { meta }).inputs();
  const tools = { node: "v1", cargo: "c1", rustc: "r1" };
  const desktopPlan = {
    changed: ["desktop/src/app.tsx"], selected: { "desktop tests": ["desktop"] },
    run: { desktop: true, fmt: [], clippy: new Set(), test: new Set(), scripts: new Set() }, inputs,
  };
  const scriptPlan = {
    changed: ["scripts/helper.mjs"], selected: { "script tests": ["imports helper"] },
    run: { scriptTests: true, scripts: new Set(["scripts/x.test.mjs"]), fmt: [], clippy: new Set(), test: new Set(), desktop: false }, inputs,
  };
  const rustPlan = {
    changed: ["crates/a/src/lib.rs"], selected: { clippy: ["crate"], "rust tests": ["crate"] },
    run: { fmt: [], clippy: new Set(["seq-bridge"]), test: new Set(["seq-bridge"]), scripts: new Set(), desktop: false }, inputs,
  };
  const guardPlan = {
    changed: ["AGENTS.md"], selected: { guards: ["guard scan"] },
    run: { guards: true, fmt: [], clippy: new Set(), test: new Set(), scripts: new Set(), desktop: false }, inputs,
  };
  const guardKey = gateInputKey(root, guardPlan, { tools });
  const desktopKey = gateInputKey(root, desktopPlan, { tools });
  const scriptKey = gateInputKey(root, scriptPlan, { tools });
  const rustKey = gateInputKey(root, rustPlan, { tools });
  assert.ok(gateCacheInputs(desktopPlan).some((p) => p.startsWith("crates/a")), `desktop inputs: ${gateCacheInputs(desktopPlan)}`);
  const keyAfter = (rel, text, plan, before) => {
    const f = path.join(root, rel), old = fs.readFileSync(f, "utf8");
    fs.writeFileSync(f, text);
    const key = gateInputKey(root, plan, { tools });
    fs.writeFileSync(f, old);
    assert.notEqual(key, before, `${rel} is an input`);
  };
  keyAfter("crates/a/src/lib.rs", "pub fn a() { let _ = 1; }\n", desktopPlan, desktopKey);
  keyAfter("crates/a/src/lib.rs", "pub fn a() { let _ = 2; }\n", rustPlan, rustKey);
  keyAfter("crates/c/src/lib.rs", "pub fn c() { let _ = 1; }\n", rustPlan, rustKey);
  keyAfter("crates/c/src/lib.rs", "pub fn c() { let _ = 2; }\n", desktopPlan, desktopKey);
  keyAfter("crates/d/src/main.rs", "fn main() { let _ = 1; }\n", desktopPlan, desktopKey);
  keyAfter("desktop/src/app.tsx", "export const x = 1;\n", desktopPlan, desktopKey);
  keyAfter("docs/brand/concepts/good-company/tokens.json", '{"x":1}\n', desktopPlan, desktopKey);
  keyAfter("tests/fixtures/fake-bins/fake-claude", "#!/bin/sh\nexit 1\n", desktopPlan, desktopKey);
  keyAfter("scripts/helper.mjs", "export const x = 2;\n", scriptPlan, scriptKey);
  keyAfter("AGENTS.md", "agents changed\n", guardPlan, guardKey);
  keyAfter(".github/workflows/x.yml", "on: pull_request\n", guardPlan, guardKey);
  keyAfter("assets/icons/x.svg", "<svg></svg>\n", guardPlan, guardKey);
  keyAfter("tools/perf/probe/x.rs", "fn x() { let _ = 1; }\n", guardPlan, guardKey);
  const before = fs.readFileSync(path.join(root, "docs/x.md"), "utf8");
  fs.writeFileSync(path.join(root, "docs/x.md"), "still unrelated\n");
  assert.equal(gateInputKey(root, desktopPlan, { tools }), desktopKey, "an unrelated doc stays outside the desktop inputs");
  fs.writeFileSync(path.join(root, "docs/x.md"), before);
  const b = path.join(root, "crates/b/src/lib.rs"), oldB = fs.readFileSync(b, "utf8");
  fs.writeFileSync(b, "pub fn b() { let _ = 1; }\n");
  assert.equal(gateInputKey(root, rustPlan, { tools }), rustKey, "an unrelated crate stays outside the selected package closure");
  fs.writeFileSync(b, oldB);
});

test("a Rust cache closure that cannot be derived falls back to the whole tree", () => {
  const p = {
    selected: { clippy: ["cargo metadata unavailable"] },
    run: { clippy: new Set(["a"]), test: new Set(), workspace: true },
    inputs: { rust: ["crates"], rustFor: () => null },
  };
  assert.deepEqual(gateCacheInputs(p), ["."]);
});
