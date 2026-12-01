// Run: node --test scripts/ci-changes.test.mjs
// scripts/ci-changes.mjs: a pull request skips a long job only when nothing it changes reaches that job, the set of
// what reaches it is derived (cargo metadata, the sources' own path strings), and any doubt runs the job.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { TARGETS, crateClosure, inputs, literals, touching, verdict } from "./ci-changes.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SCRIPT = path.join(ROOT, "scripts", "ci-changes.mjs");
// The planted repository's targets, named as the real ones are: a whole workspace, and one package of the root one.
const NATIVE = { manifest: "native/Cargo.toml" };
const SHELL = { manifest: "Cargo.toml", packages: ["seq-shell"] };

// A planted repository: a native workspace (one app crate) beside a root workspace of six crates.
//   app -> a -> b      linked into the app
//   app -(dev)-> t     the app's tests link it
//   a -(dev)-> d       only a's own tests link it: the app never builds it
//   c                  nothing links it
//   seq-shell -> b, -(dev)-> c     the package the desktop job tests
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
  write("Cargo.toml", '[workspace]\nresolver = "2"\nmembers = ["crates/a", "crates/b", "crates/c", "crates/d", "crates/t", "crates/shell"]\n');
  crate("crates/a", "a", 'b = { path = "../b" }\n', 'd = { path = "../d" }\n');
  for (const n of ["b", "c", "d", "t"]) crate(`crates/${n}`, n);
  crate("crates/shell", "seq-shell", 'b = { path = "../b" }\n', 'c = { path = "../c" }\n');
  write("crates/shell/tests/t.rs", 'const F: &str = "tests/fixtures/shell.json";\n');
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
  for (const f of ["assets/icons/a.svg", "assets/other/b.svg", "docs/brand/BRAND.md", "docs/guide.md", "docs/API.md", "fixtures/page.json", "tests/fixtures/only-b.json", "tests/fixtures/shell.json", "README.md", "scripts/used.mjs", "scripts/unused.mjs", "Cargo.lock", "native/Cargo.lock", ".config/nextest.toml"]) write(f, "x\n");
  write(".github/workflows/ci.yml", "jobs:\n  a:\n    steps:\n      - run: node scripts/used.mjs\n");
  git("add", "-A");
  git("commit", "-q", "-m", "base");
  return { dir, git, write };
}
const cli = (cwd, args, env = {}) => spawnSync(process.execPath, [SCRIPT, ...args], { cwd, encoding: "utf8", windowsHide: true, env: { ...process.env, GITHUB_OUTPUT: "", ...env } });

test("the crates a job builds come from cargo metadata: dependencies all the way down, dev-dependencies of the tested crates only", () => {
  const r = repo();
  try {
    // A whole workspace: its folder counts, and its members' tests run.
    const native = crateClosure(r.dir, NATIVE);
    assert.equal(native.folder, "native");
    assert.deepEqual(native.members, ["native/app"]);
    assert.deepEqual(native.crates, ["crates/a", "crates/b", "crates/t"], "a and b are linked, t by the app's tests; c by nothing, d only by a's tests");
    assert.deepEqual(native.files, ["Cargo.toml"], "the workspace those crates inherit from; its own lock file is in its folder");
    // One package of the root workspace: only its crates count, with the root's lock file and nextest settings.
    const shell = crateClosure(r.dir, SHELL);
    assert.equal(shell.folder, null);
    assert.deepEqual(shell.members, ["crates/shell"]);
    assert.deepEqual(shell.crates, ["crates/b", "crates/c", "crates/shell"], "b is linked, c by its own tests; a, d and t are not its to build");
    assert.deepEqual(shell.files, [".config", "Cargo.lock", "Cargo.toml"]);
    assert.throws(() => crateClosure(r.dir, { manifest: "Cargo.toml", packages: ["nope"] }), /has no package nope/);
    assert.throws(() => crateClosure(r.dir, { manifest: "Cargo.toml" }), /name its packages/, "the root workspace as a whole would be every file");
  } finally { fs.rmSync(r.dir, { recursive: true, force: true }); }
});

test("a path a source names in a string reaches the job; a comment, a bare word, a URL and a lower crate's tests do not", () => {
  assert.deepEqual(literals('let a = "x/y"; // "and/this"\n  // "not/this"\nlet b = "q\\"r";'), ["x/y", "and/this", 'q\\"r'], "whole-line comments are left out; a trailing one only adds paths, which is the safe side");
  const r = repo();
  try {
    const native = inputs(r.dir, NATIVE);
    assert.deepEqual(native.named, ["assets/icons", "docs/API.md", "docs/brand/BRAND.md", "fixtures/page.json"]);
    const reach = (i, f) => touching(i, [f]).length > 0;
    for (const f of ["native/app/src/lib.rs", "native/Cargo.toml", "native/Cargo.lock", "crates/a/src/lib.rs", "crates/b/tests/t.rs", "crates/t/Cargo.toml", "Cargo.toml", "assets/icons/new.svg", "docs/brand/BRAND.md", "docs/API.md", "fixtures/page.json", ".github/workflows/ci.yml", ".github/workflows/new.yml", "scripts/used.mjs"]) assert.ok(reach(native, f), `${f} reaches the native app`);
    for (const f of ["README.md", "docs/guide.md", "docs/brand/other.md", "assets/other/b.svg", "crates/c/src/lib.rs", "crates/d/src/lib.rs", "crates/shell/src/lib.rs", "tests/fixtures/only-b.json", "scripts/unused.mjs", "native-notes.md", "crates/abc/src/lib.rs", "Cargo.lock"]) assert.ok(!reach(native, f), `${f} does not reach the native app`);
    const shell = inputs(r.dir, SHELL);
    assert.deepEqual(shell.named, ["docs/API.md", "tests/fixtures/shell.json"], "its own tests' fixture, and what the crate below it includes");
    for (const f of ["crates/shell/tests/t.rs", "crates/b/src/lib.rs", "crates/c/src/lib.rs", "Cargo.lock", "Cargo.toml", ".config/nextest.toml", "tests/fixtures/shell.json", "docs/API.md", ".github/workflows/ci.yml", "scripts/used.mjs"]) assert.ok(reach(shell, f), `${f} reaches the package`);
    for (const f of ["native/app/src/lib.rs", "native/Cargo.lock", "crates/a/src/lib.rs", "crates/t/src/lib.rs", "docs/guide.md", "assets/icons/a.svg", "tests/fixtures/only-b.json", "README.md"]) assert.ok(!reach(shell, f), `${f} does not reach the package`);
  } finally { fs.rmSync(r.dir, { recursive: true, force: true }); }
});

test("the command: a docs-only change skips both jobs, a change to a linked crate runs the job that links it, and any doubt runs them", () => {
  const r = repo();
  try {
    const base = r.git("rev-parse", "HEAD");
    const commit = (f) => { r.write(f, "changed\n"); r.git("add", "-A"); r.git("commit", "-q", "-m", f); return r.git("rev-parse", "HEAD"); };
    const out = path.join(r.dir, "..", `${path.basename(r.dir)}.out`);
    const say = (args) => {
      fs.writeFileSync(out, "");
      const p = cli(r.dir, args, { GITHUB_OUTPUT: out });
      assert.equal(p.status, 0, p.stderr);
      const text = fs.readFileSync(out, "utf8");
      const m = /^native=(true|false)\ndesktop=(true|false)\n$/.exec(text);
      assert.ok(m, `one line for each answer: ${text}`);
      for (const line of text.trim().split("\n")) assert.ok(p.stdout.includes(`${line} (`), "the log says the same, and why");
      return { native: m[1] === "true", desktop: m[2] === "true", log: p.stdout };
    };
    const answers = (args) => { const s = say(args); return [s.native, s.desktop]; };
    const docs = commit("docs/guide.md");
    assert.deepEqual(answers(["reach", base, docs]), [false, false], "docs only: both skipped");
    const app = commit("native/app/src/lib.rs");
    assert.deepEqual(answers(["reach", docs, app]), [true, false], "the app only: the desktop job is skipped");
    const tested = commit("crates/c/src/lib.rs");
    assert.deepEqual(answers(["reach", app, tested]), [false, true], "a crate only the package's tests link");
    const linked = commit("crates/b/src/lib.rs");
    const hit = say(["reach", tested, linked]);
    assert.deepEqual([hit.native, hit.desktop], [true, true], "a crate both link");
    assert.match(hit.log, /native=true \(1 of 1 changed files reach it: crates\/b\/src\/lib\.rs\)/);
    assert.deepEqual(answers(["reach", linked, linked]), [false, false], "nothing changed");
    // Doubt: no pull request to compare, a base git does not have, a manifest cargo cannot read.
    assert.match(say(["reach"]).log, /^native=true \(not a pull request: the job runs\)\ndesktop=true \(not a pull request/);
    assert.match(say(["reach", "0".repeat(40), linked]).log, /^native=true \(could not tell .*\ndesktop=true \(could not tell/);
    r.write("native/Cargo.toml", "not toml [");
    const broken = say(["reach", base, docs]);
    assert.match(broken.log, /^native=true \(could not tell/, "the job whose crates cannot be read runs");
    assert.equal(broken.desktop, false, "the other is still answered");
    fs.rmSync(out, { force: true });
    assert.equal(cli(r.dir, []).status, 2, "no command is a usage error");
  } finally { fs.rmSync(r.dir, { recursive: true, force: true }); }
});

test("the verdict: every job passed; a job may be skipped only when the changes job passed and gave its answer as false", () => {
  const ok = { result: "success", outputs: {} }, skipped = { result: "skipped", outputs: {} };
  const needs = (said, over = {}) => ({ changes: { result: "success", outputs: said }, lint: ok, macos: ok, windows: ok, "rust-macos": ok, ...over });
  const skip = { macos: "native", windows: "native", "rust-macos": "desktop" };
  const yes = { native: "true", desktop: "true" }, no = { native: "false", desktop: "false" };
  const nativeOff = { macos: skipped, windows: skipped }, desktopOff = { "rust-macos": skipped };
  assert.deepEqual(verdict(needs(yes), skip), { ok: true, bad: [] });
  assert.deepEqual(verdict(needs(no, { ...nativeOff, ...desktopOff }), skip), { ok: true, bad: [] }, "skipped because nothing reaches them");
  assert.deepEqual(verdict(needs({ native: "false", desktop: "true" }, nativeOff), skip), { ok: true, bad: [] }, "each job by its own answer");
  assert.deepEqual(verdict(needs({ native: "false", desktop: "true" }, { ...nativeOff, ...desktopOff }), skip).bad, ["rust-macos skipped"], "the other answer does not excuse it");
  assert.deepEqual(verdict(needs(yes, nativeOff), skip).bad, ["macos skipped", "windows skipped"], "skipped though the change reaches them");
  assert.equal(verdict(needs(no, { ...nativeOff, changes: { result: "failure", outputs: no } }), skip).ok, false, "the changes job failed: its skips count as red");
  assert.equal(verdict(needs({}, nativeOff), skip).ok, false, "no answer is not false");
  assert.deepEqual(verdict(needs(no, { lint: skipped }), skip).bad, ["lint skipped"], "only the named jobs may be skipped");
  assert.deepEqual(verdict(needs({ ...no, toString: "false" }, { lint: skipped }), { ...skip }).bad, ["lint skipped"]);
  for (const result of ["failure", "cancelled"]) assert.deepEqual(verdict(needs(no, { macos: { result, outputs: {} } }), skip).bad, [`macos ${result}`]);
  assert.equal(verdict({}, skip).ok, false, "no jobs is not a pass");
  // The command the `checks` job runs.
  const run = (n, s = "macos:native windows:native rust-macos:desktop") => cli(ROOT, ["verdict"], { NEEDS: JSON.stringify(n), SKIPPABLE: s });
  assert.equal(run(needs(yes)).status, 0);
  assert.equal(run(needs(no, { ...nativeOff, ...desktopOff })).status, 0);
  const red = run(needs(yes, nativeOff));
  assert.equal(red.status, 1);
  assert.match(red.stdout, /not green: macos skipped, windows skipped/);
  assert.equal(run(needs(no, nativeOff), "").status, 1, "nothing is skippable unless the workflow names it");
  assert.equal(cli(ROOT, ["verdict"], { NEEDS: "" }).status, 1);
});

test("this repository: the app links the core and the shell crates and reads the brand book and the fixtures; a docs page skips both jobs", () => {
  const native = inputs(ROOT, TARGETS.native), desktop = inputs(ROOT, TARGETS.desktop);
  assert.equal(native.folder, "native");
  assert.deepEqual(desktop.members, ["crates/seq-shell"]);
  for (const d of [...native.crates, ...desktop.crates]) assert.ok(fs.existsSync(path.join(ROOT, d, "Cargo.toml")), `${d} is a crate`);
  const reach = (i, f) => touching(i, [f]).length > 0;
  for (const f of ["native/kit/src/lib.rs", "crates/core/src/approval.rs", "crates/seq-shell/src/live.rs", "Cargo.toml", ".github/workflows/ci.yml", "scripts/ci-changes.mjs", "scripts/ci-mtimes.mjs", "assets/icons/more-h.svg", "docs/brand/concepts/good-company/BRAND.md", "tests/fixtures/fake-bins/fake-claude"]) assert.ok(reach(native, f), `${f} reaches the native app`);
  for (const f of ["README.md", "CONTRIBUTING.md", "docs/USING.md", "docs/CODEMAP.md", "scripts/ci-changes.test.mjs", "crates/seq-guards/src/lib.rs", "crates/daemon/src/main.rs", "Cargo.lock"]) assert.ok(!reach(native, f), `${f} does not reach the native app`);
  for (const f of ["crates/seq-shell/src/browser.rs", "crates/core/src/approval.rs", "Cargo.lock", "Cargo.toml", ".config/nextest.toml", ".github/workflows/ci.yml", "tests/fixtures/fake-bins/fake-claude"]) assert.ok(reach(desktop, f), `${f} reaches the desktop tests`);
  for (const f of ["native/kit/src/lib.rs", "native/scenes/src/chat/view.rs", "native/Cargo.lock", "README.md", "docs/USING.md", "crates/seq-guards/src/lib.rs", "crates/daemon/src/main.rs", "site/index.html"]) assert.ok(!reach(desktop, f), `${f} does not reach the desktop tests`);
});
