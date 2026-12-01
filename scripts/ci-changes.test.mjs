// Run: node --test scripts/ci-changes.test.mjs
// scripts/ci-changes.mjs: a pull request skips the native app's jobs only when nothing it changes reaches them, the set
// of what reaches them is derived (cargo metadata, the sources' own path strings), and any doubt runs the jobs.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { crateClosure, literals, nativeInputs, touching, verdict } from "./ci-changes.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SCRIPT = path.join(ROOT, "scripts", "ci-changes.mjs");

// A planted repository: a native workspace (one app crate) beside a root workspace of five crates.
//   app -> a -> b      linked into the app
//   app -(dev)-> t     the app's tests link it
//   a -(dev)-> d       only a's own tests link it: the app never builds it
//   c                  nothing links it
function repo() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ci-changes-"));
  const git = (...a) => {
    const r = spawnSync("git", ["-C", dir, ...a], { encoding: "utf8", windowsHide: true, env: { ...process.env, GIT_AUTHOR_NAME: "t", GIT_AUTHOR_EMAIL: "t@mail.test", GIT_COMMITTER_NAME: "t", GIT_COMMITTER_EMAIL: "t@mail.test" } });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  const write = (f, s) => { fs.mkdirSync(path.dirname(path.join(dir, f)), { recursive: true }); fs.writeFileSync(path.join(dir, f), s); };
  const crate = (at, name, deps = "", dev = "") => {
    write(`${at}/Cargo.toml`, `[package]\nname = "${name}"\nversion = "0.0.0"\nedition = "2021"\n\n[dependencies]\n${deps}\n[dev-dependencies]\n${dev}`);
    write(`${at}/src/lib.rs`, "");
  };
  git("init", "-q");
  write("Cargo.toml", '[workspace]\nresolver = "2"\nmembers = ["crates/a", "crates/b", "crates/c", "crates/d", "crates/t"]\n');
  crate("crates/a", "a", 'b = { path = "../b" }\n', 'd = { path = "../d" }\n');
  for (const n of ["b", "c", "d", "t"]) crate(`crates/${n}`, n);
  write("native/Cargo.toml", '[workspace]\nresolver = "2"\nmembers = ["app"]\n');
  crate("native/app", "app", 'a = { path = "../../crates/a" }\n', 't = { path = "../../crates/t" }\n');
  // What the app's sources name: a folder glued to the crate's own folder, a file a test finds from the repository
  // root, one included beside the source file. A path in a comment, a bare word and a URL name nothing.
  write("native/app/src/lib.rs", [
    'pub const ICONS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/icons");',
    'pub const BRAND: &str = "docs/brand/BRAND.md";',
    'pub const PAGE: &str = include_str!("../../../fixtures/page.json");',
    '// see "docs/guide.md"',
    'pub const LABEL: &str = "docs";',
    'pub const SITE: &str = "https://example.test/docs/guide.md";',
    "",
  ].join("\n"));
  // A crate below the app: its src compiles into the app, its tests never run there.
  write("crates/b/src/lib.rs", 'pub const API: &str = include_str!("../../../docs/API.md");\n');
  write("crates/b/tests/t.rs", 'const F: &str = "tests/fixtures/only-b.json";\n');
  for (const f of ["assets/icons/a.svg", "assets/other/b.svg", "docs/brand/BRAND.md", "docs/guide.md", "docs/API.md", "fixtures/page.json", "tests/fixtures/only-b.json", "README.md", "scripts/used.mjs", "scripts/unused.mjs"]) write(f, "x\n");
  write(".github/workflows/ci.yml", "jobs:\n  a:\n    steps:\n      - run: node scripts/used.mjs\n");
  git("add", "-A");
  git("commit", "-q", "-m", "base");
  return { dir, git, write };
}
const cli = (cwd, args, env = {}) => spawnSync(process.execPath, [SCRIPT, ...args], { cwd, encoding: "utf8", windowsHide: true, env: { ...process.env, GITHUB_OUTPUT: "", ...env } });

test("the crates the native app links come from cargo metadata: dependencies all the way down, dev-dependencies of its own crates only", () => {
  const r = repo();
  try {
    const c = crateClosure(r.dir);
    assert.equal(c.root, "native");
    assert.deepEqual(c.members, ["native/app"]);
    assert.deepEqual(c.crates, ["crates/a", "crates/b", "crates/t"], "a and b are linked, t by the app's tests; c by nothing, d only by a's tests");
    assert.deepEqual(c.manifests, ["Cargo.toml"], "the workspace those crates inherit from");
  } finally { fs.rmSync(r.dir, { recursive: true, force: true }); }
});

test("a path a source names in a string reaches the app; a comment, a bare word, a URL and a lower crate's tests do not", () => {
  assert.deepEqual(literals('let a = "x/y"; // "and/this"\n  // "not/this"\nlet b = "q\\"r";'), ["x/y", "and/this", 'q\\"r'], "whole-line comments are left out; a trailing one only adds paths, which is the safe side");
  const r = repo();
  try {
    const i = nativeInputs(r.dir);
    assert.deepEqual(i.named, ["assets/icons", "docs/API.md", "docs/brand/BRAND.md", "fixtures/page.json"]);
    const reach = (f) => touching(i, [f]).length > 0;
    for (const f of ["native/app/src/lib.rs", "native/Cargo.toml", "crates/a/src/lib.rs", "crates/b/tests/t.rs", "crates/t/Cargo.toml", "Cargo.toml", "assets/icons/new.svg", "docs/brand/BRAND.md", "docs/API.md", "fixtures/page.json", ".github/workflows/ci.yml", ".github/workflows/new.yml", "scripts/used.mjs"]) assert.ok(reach(f), `${f} reaches the native app`);
    for (const f of ["README.md", "docs/guide.md", "docs/brand/other.md", "assets/other/b.svg", "crates/c/src/lib.rs", "crates/d/src/lib.rs", "tests/fixtures/only-b.json", "scripts/unused.mjs", "native-notes.md", "crates/abc/src/lib.rs"]) assert.ok(!reach(f), `${f} does not reach the native app`);
  } finally { fs.rmSync(r.dir, { recursive: true, force: true }); }
});

test("the command: a docs-only change skips the native jobs, a change to a linked crate runs them, and any doubt runs them", () => {
  const r = repo();
  try {
    const base = r.git("rev-parse", "HEAD");
    const commit = (f) => { r.write(f, "changed\n"); r.git("add", "-A"); r.git("commit", "-q", "-m", f); return r.git("rev-parse", "HEAD"); };
    const out = path.join(r.dir, "..", `${path.basename(r.dir)}.out`);
    const say = (args) => {
      fs.writeFileSync(out, "");
      const p = cli(r.dir, args, { GITHUB_OUTPUT: out });
      assert.equal(p.status, 0, p.stderr);
      const line = fs.readFileSync(out, "utf8");
      assert.match(line, /^native=(true|false)\n$/, "one line for the job's output");
      assert.ok(p.stdout.startsWith(line.trim()), "the log says the same, and why");
      return { native: line.trim() === "native=true", log: p.stdout };
    };
    const docs = commit("docs/guide.md");
    assert.deepEqual(say(["native", base, docs]).native, false, "docs only: skipped");
    const unlinked = commit("crates/c/src/lib.rs");
    assert.equal(say(["native", base, unlinked]).native, false, "docs and a crate the app never links: skipped");
    const linked = commit("crates/b/src/lib.rs");
    const hit = say(["native", base, linked]);
    assert.equal(hit.native, true, "a crate the app links: runs");
    assert.match(hit.log, /1 of 3 changed files reach the native app: crates\/b\/src\/lib\.rs/);
    assert.equal(say(["native", linked, linked]).native, false, "nothing changed");
    // Doubt: no pull request to compare, a base git does not have, a manifest cargo cannot read.
    assert.match(say(["native"]).log, /^native=true \(not a pull request/);
    assert.match(say(["native", "0".repeat(40), linked]).log, /^native=true \(could not tell/);
    r.write("native/Cargo.toml", "not toml [");
    assert.match(say(["native", base, docs]).log, /^native=true \(could not tell/);
    fs.rmSync(out, { force: true });
    assert.equal(cli(r.dir, []).status, 2, "no command is a usage error");
  } finally { fs.rmSync(r.dir, { recursive: true, force: true }); }
});

test("the verdict: every job passed; a native job may be skipped only when the changes job passed and said false", () => {
  const needs = (over = {}) => ({ changes: { result: "success", outputs: { native: "true" } }, lint: { result: "success", outputs: {} }, macos: { result: "success", outputs: {} }, windows: { result: "success", outputs: {} }, ...over });
  const skip = ["macos", "windows"];
  const skipped = { macos: { result: "skipped", outputs: {} }, windows: { result: "skipped", outputs: {} } };
  const no = { changes: { result: "success", outputs: { native: "false" } } };
  assert.deepEqual(verdict(needs(), skip), { ok: true, bad: [] });
  assert.deepEqual(verdict(needs({ ...no, ...skipped }), skip), { ok: true, bad: [] }, "skipped because nothing reaches them");
  assert.deepEqual(verdict(needs(skipped), skip).bad, ["macos skipped", "windows skipped"], "skipped though the change reaches them");
  assert.equal(verdict(needs({ ...skipped, changes: { result: "failure", outputs: {} } }), skip).ok, false, "the changes job failed: its skips count as red");
  assert.equal(verdict(needs({ ...skipped, changes: { result: "success", outputs: {} } }), skip).ok, false, "no answer is not false");
  assert.deepEqual(verdict(needs({ ...no, lint: { result: "skipped", outputs: {} } }), skip).bad, ["lint skipped"], "only the native jobs may be skipped");
  for (const result of ["failure", "cancelled"]) assert.deepEqual(verdict(needs({ ...no, macos: { result, outputs: {} } }), skip).bad, [`macos ${result}`]);
  assert.equal(verdict({}, skip).ok, false, "no jobs is not a pass");
  // The command the `checks` job runs.
  const run = (n, s = "macos windows") => cli(ROOT, ["verdict"], { NEEDS: JSON.stringify(n), SKIPPABLE: s });
  assert.equal(run(needs()).status, 0);
  assert.equal(run(needs({ ...no, ...skipped })).status, 0);
  const red = run(needs(skipped));
  assert.equal(red.status, 1);
  assert.match(red.stdout, /not green: macos skipped, windows skipped/);
  assert.equal(run(needs({ ...no, ...skipped }), "").status, 1, "nothing is skippable unless the workflow names it");
  assert.equal(cli(ROOT, ["verdict"], { NEEDS: "" }).status, 1);
});

test("this repository: the app links the core and the shell crates, reads the brand book and the fixtures, and a docs page skips it", () => {
  const i = nativeInputs(ROOT);
  assert.equal(i.root, "native");
  for (const d of i.crates) assert.ok(fs.existsSync(path.join(ROOT, d, "Cargo.toml")), `${d} is a crate`);
  const reach = (f) => touching(i, [f]).length > 0;
  for (const f of ["native/kit/src/lib.rs", "crates/core/src/approval.rs", "crates/seq-shell/src/live.rs", "Cargo.toml", ".github/workflows/ci.yml", "scripts/ci-changes.mjs", "scripts/ci-mtimes.mjs", "assets/icons/more-h.svg", "docs/brand/concepts/good-company/BRAND.md", "tests/fixtures/fake-bins/fake-claude"]) assert.ok(reach(f), `${f} reaches the native app`);
  for (const f of ["README.md", "CONTRIBUTING.md", "docs/USING.md", "docs/CODEMAP.md", "scripts/ci-changes.test.mjs", "crates/seq-guards/src/lib.rs", "crates/daemon/src/main.rs"]) assert.ok(!reach(f), `${f} does not reach the native app`);
});
