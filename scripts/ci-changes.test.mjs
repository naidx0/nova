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
import { TARGETS, crateClosure, inputs, literals, macTestModules, osOnly, osTests, touching, verdict } from "./ci-changes.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SCRIPT = path.join(ROOT, "scripts", "ci-changes.mjs");
// The planted repository's targets, named as the real ones are: a whole workspace, one package of the root one, and
// the root one whole.
const NATIVE = { manifest: "native/Cargo.toml" };
const SHELL = { manifest: "Cargo.toml", packages: ["seq-shell"] };
const ROOT_WS = { manifest: "Cargo.toml" };

// A planted repository: a native workspace (one app crate) beside a root workspace of six crates.
//   app -> a -> b      linked into the app
//   app -(dev)-> t     the app's tests link it
//   a -(dev)-> d       only a's own tests link it: the app never builds it
//   c                  nothing links it
//   seq-shell -> b, -(dev)-> c     the package whose tests MACOS_TESTS runs on macOS alone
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
  // A root test that reads the app's sources as text (as seq-guards does): to it they are data.
  write("crates/shell/tests/t.rs", 'const F: &str = "tests/fixtures/shell.json";\nconst M: &str = "native/app/src/mac.rs";\n');
  write("crates/shell/src/lib.rs", "pub mod browser;\npub mod live;\npub mod paths;\npub mod through;\n");
  write("crates/shell/src/browser/mod.rs", "pub mod tab;\nuse crate::paths;\n");
  write("crates/shell/src/paths.rs", "pub fn home() {}\n");
  write("crates/shell/src/through.rs", "pub fn pick() {}\n");
  // The macOS tests of keys:: are an integration test of their own, of code that lives elsewhere in the package.
  write("crates/shell/tests/keys.rs", "use seq_shell::through::pick;\n");
  write("crates/shell/src/browser/tab.rs", "pub fn open() {}\n");
  write("crates/shell/src/live.rs", "pub fn turn() {}\n");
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
  write("native/app/src/main.rs", ['#[cfg(target_os = "macos")]', "mod mac;", "mod plain;", "mod apple;", "fn main() {}", ""].join("\n"));
  write("native/app/src/mac.rs", "pub mod deep;\npub fn menu() {}\n");
  write("native/app/src/mac/deep.rs", "pub fn bar() {}\n");
  write("native/app/src/plain.rs", "pub fn page() {}\n");
  write("native/app/src/apple.rs", 'pub fn dock() {\n    if cfg!(target_os = "macos") {}\n}\n');
  write("native/vendor/ui/src/lib.rs", "pub fn draw() {}\n");
  // A crate below the app: its src compiles into the app, its tests never run there.
  write("crates/b/src/lib.rs", 'pub const API: &str = include_str!("../../../docs/API.md");\n');
  write("crates/b/tests/t.rs", 'const F: &str = "tests/fixtures/only-b.json";\n');
  for (const f of ["assets/icons/a.svg", "assets/other/b.svg", "docs/brand/BRAND.md", "docs/guide.md", "docs/API.md", "fixtures/page.json", "tests/fixtures/only-b.json", "tests/fixtures/shell.json", "README.md", "scripts/used.mjs", "scripts/unused.mjs", "Cargo.lock", "native/Cargo.lock", ".config/nextest.toml"]) write(f, "x\n");
  write(".github/workflows/ci.yml", "env:\n  MACOS_TESTS: >-\n    package(seq-shell) & (test(/^browser::/) | test(/^keys::/))\njobs:\n  a:\n    steps:\n      - run: node scripts/used.mjs\n");
  git("add", "-A");
  git("commit", "-q", "-m", "base");
  return { dir, git, write };
}
// The two-workspace fixture supplies its own manifest, while the real tree uses the production CLI.
const fixtureCli = 'import {runCli,TARGETS} from '+JSON.stringify(new URL("./ci-changes.mjs",import.meta.url).href)+';runCli(process.argv.slice(1),{...TARGETS,electron:'+JSON.stringify(NATIVE)+'})';
const cli = (cwd, args, env = {}) => spawnSync(process.execPath, cwd===ROOT?[SCRIPT,...args]:["--input-type=module","--eval",fixtureCli,...args], { cwd, encoding: "utf8", windowsHide: true, env: { ...process.env, GITHUB_OUTPUT: "", ...env } });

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
    // The root workspace whole (the desktop job's): every crate of it, and no folder, since its folder is every file.
    const all = crateClosure(r.dir, ROOT_WS);
    assert.equal(all.folder, null, "the repository's own folder would make every file count");
    assert.deepEqual(all.members, ["crates/a", "crates/b", "crates/c", "crates/d", "crates/shell", "crates/t"]);
    assert.deepEqual(all.crates, all.members);
    assert.deepEqual(all.files, [".config", "Cargo.lock", "Cargo.toml"]);
  } finally { fs.rmSync(r.dir, { recursive: true, force: true }); }
});

test("a path a source names in a string reaches the job; a comment, a bare word, a URL and a lower crate's tests do not", () => {
  assert.deepEqual(literals('let a = "x/y"; // "and/this"\n  // "not/this"\nlet b = "q\\"r";'), ["x/y", "and/this", 'q\\"r'], "whole-line comments are left out; a trailing one only adds paths, which is the safe side");
  const r = repo();
  try {
    const native = inputs(r.dir, NATIVE);
    assert.deepEqual(native.named, ["assets/icons", "docs/API.md", "docs/brand/BRAND.md", "fixtures/page.json"]);
    const reach = (i, f) => touching(i, [f]).length > 0;
    for (const f of ["native/app/src/lib.rs", "native/Cargo.toml", "native/Cargo.lock", "crates/a/src/lib.rs", "crates/t/Cargo.toml", "Cargo.toml", "assets/icons/new.svg", "docs/brand/BRAND.md", "docs/API.md", "fixtures/page.json", ".github/workflows/ci.yml", ".github/workflows/new.yml", "scripts/used.mjs"]) assert.ok(reach(native, f), `${f} reaches the native app`);
    // Contract change: a crate the app only links compiles its src and build.rs into the app, never its tests, benches or
    // examples, so those no longer run the native jobs (they reached it on 40 of 40 pull requests).
    for (const f of ["crates/b/tests/t.rs", "README.md", "docs/guide.md", "docs/brand/other.md", "assets/other/b.svg", "crates/c/src/lib.rs", "crates/d/src/lib.rs", "crates/shell/src/lib.rs", "tests/fixtures/only-b.json", "scripts/unused.mjs", "native-notes.md", "crates/abc/src/lib.rs", "Cargo.lock"]) assert.ok(!reach(native, f), `${f} does not reach the native app`);
    const shell = inputs(r.dir, SHELL);
    assert.deepEqual(shell.named, ["docs/API.md", "native/app/src/mac.rs", "tests/fixtures/shell.json"], "its own tests' fixture and the app source one reads, and what the crate below it includes");
    for (const f of ["crates/shell/tests/t.rs", "crates/b/src/lib.rs", "crates/c/src/lib.rs", "Cargo.lock", "Cargo.toml", ".config/nextest.toml", "tests/fixtures/shell.json", "docs/API.md", ".github/workflows/ci.yml", "scripts/used.mjs"]) assert.ok(reach(shell, f), `${f} reaches the package`);
    for (const f of ["native/app/src/lib.rs", "native/Cargo.lock", "crates/a/src/lib.rs", "crates/t/src/lib.rs", "docs/guide.md", "assets/icons/a.svg", "tests/fixtures/only-b.json", "README.md"]) assert.ok(!reach(shell, f), `${f} does not reach the package`);
  } finally { fs.rmSync(r.dir, { recursive: true, force: true }); }
});

test("the command: a docs-only change skips both jobs, a change to a linked crate runs the job that links it, and any doubt runs them", () => {
  const r = repo();
  try {
    const base = r.git("rev-parse", "HEAD");
    // A manifest keeps parsing: a comment is added to it. Any other file is replaced.
    const commit = (f) => { r.write(f, f.endsWith("Cargo.toml") ? fs.readFileSync(path.join(r.dir, f), "utf8") + "# changed\n" : "changed\n"); r.git("add", "-A"); r.git("commit", "-q", "-m", f); return r.git("rev-parse", "HEAD"); };
    const out = path.join(r.dir, "..", `${path.basename(r.dir)}.out`);
    const say = (args) => {
      fs.writeFileSync(out, "");
      const p = cli(r.dir, args, { GITHUB_OUTPUT: out });
      assert.equal(p.status, 0, p.stderr);
      const text = fs.readFileSync(out, "utf8");
      // One line per answer, in TARGETS' order; the planted repository has no app, site or formal folder. Contract change: the
      // electron answer (here the planted second workspace) has no test filter of its own; the desktop answer is followed
      // by the filter its macOS test step runs.
      const m = /^electron=(true|false)\napp=true\ndesktop=(true|false)\ndesktop-tests=([^\n]+)\nwindows-root=(true|false)\nsite=(true|false)\nformal=(true|false)\n$/.exec(text);
      assert.ok(m, `one line for each answer: ${text}`);
      for (const line of text.trim().split("\n")) assert.ok(p.stdout.includes(`${line} (`), "the log says the same, and why");
      return { native: m[1] === "true", desktop: m[2] === "true", tests: m[3], log: p.stdout };
    };
    const answers = (args) => { const s = say(args); return [s.native, s.desktop]; };
    const docs = commit("docs/guide.md");
    assert.deepEqual(answers(["reach", base, docs]), [false, false], "docs only: both skipped");
    const app = commit("native/app/src/lib.rs");
    assert.deepEqual(answers(["reach", docs, app]), [true, false], "the app only: the desktop job is skipped");
    const tested = commit("crates/c/Cargo.toml");
    assert.deepEqual(answers(["reach", app, tested]), [false, true], "a crate only the package's tests link");
    const linked = commit("crates/b/Cargo.toml");
    const hit = say(["reach", tested, linked]);
    assert.deepEqual([hit.native, hit.desktop], [true, true], "a crate both link");
    assert.match(hit.log, /electron=true \(1 of 1 changed files reach it: crates\/b\/Cargo\.toml\)/);
    assert.deepEqual(answers(["reach", linked, linked]), [false, false], "nothing changed");
    // Doubt: no pull request to compare, a base git does not have, a manifest cargo cannot read.
    assert.match(say(["reach"]).log, /^electron=true \(not a pull request: the job runs\)\napp=true \(not a pull request: the job runs\)\ndesktop=true \(not a pull request/);
    assert.match(say(["reach", "0".repeat(40), linked]).log, /^electron=true \(could not tell .*\napp=true \(could not tell .*\ndesktop=true \(could not tell/);
    assert.equal(say(["reach"]).tests, "all()", "not a pull request (a push to main): every macOS test");
    assert.equal(say(["reach", "0".repeat(40), linked]).tests, "all()", "doubt: every macOS test");
    assert.equal(hit.tests, "package(=b) | rdeps(=b)", "a pull request: the changed crate and every crate above it");
    r.write("native/Cargo.toml", "not toml [");
    const broken = say(["reach", base, docs]);
    assert.match(broken.log, /^electron=true \(could not tell/, "the job whose crates cannot be read runs");
    assert.equal(broken.desktop, false, "the other is still answered");
    fs.rmSync(out, { force: true });
    assert.equal(cli(r.dir, []).status, 2, "no command is a usage error");
  } finally { fs.rmSync(r.dir, { recursive: true, force: true }); }
});

test("macOS-only code (what the desktop tests take, and the app's macOS-only part): a cfg naming macOS, a module declared under one, the build's own files, the macOS tests' modules", () => {
  const r = repo();
  try {
    const base = r.git("rev-parse", "HEAD");
    const commit = (f, text = "changed\n") => { r.write(f, text); r.git("add", "-A"); r.git("commit", "-q", "-m", f); return r.git("rev-parse", "HEAD"); };
    const out = path.join(r.dir, "..", `${path.basename(r.dir)}.out`);
    const answers = (a, b) => {
      fs.writeFileSync(out, "");
      const p = cli(r.dir, ["reach", a, b], { GITHUB_OUTPUT: out });
      assert.equal(p.status, 0, p.stderr);
      const said = Object.fromEntries(fs.readFileSync(out, "utf8").trim().split("\n").map((l) => l.split("=")).map(([k, v]) => [k, v === "true"]));
      // The app's macOS-only part, by the same rules: no job reads it as an answer any more (the macOS app job runs on
      // every native change), but the desktop answer is made by these rules, so they stay checked on the app's tree too.
      const changed = r.git("diff", "--name-only", a, b).split("\n").filter(Boolean);
      const macos = osOnly(r.dir, { ...NATIVE, mac: true }, touching(inputs(r.dir, NATIVE), changed), { base: a, head: b }).length > 0;
      return { native: said.electron, macos, desktop: said.desktop };
    };
    const cases = [
      // [file, a new text, native, macos, desktop, why]
      ["native/app/src/plain.rs", "pub fn page2() {}\n", true, false, false, "plain app code: Linux and Windows build it the same"],
      ["native/app/src/mac.rs", "pub mod deep;\npub fn menu2() {}\n", true, true, false, "a module only macOS declares (a root test reads it, as data)"],
      ["native/app/src/mac/deep.rs", "pub fn bar2() {}\n", true, true, false, "a module inside one only macOS declares"],
      ["native/app/src/apple.rs", "pub fn dock() {}\n", true, true, false, "it named a macOS cfg before the change"],
      ["native/app/src/plain.rs", '#[cfg(target_os = "macos")]\npub fn page3() {}\n', true, true, false, "it names a macOS cfg after the change"],
      ["native/vendor/ui/src/lib.rs", "pub fn draw2() {}\n", true, true, false, "a vendored crate: the build's own code"],
      ["native/Cargo.lock", "y\n", true, true, false, "the lock file: any dependency may be macOS's"],
      ["native/app/Cargo.toml", null, true, true, false, "a manifest"],
      ["assets/icons/a.svg", "<svg/>\n", true, false, false, "data a test reads: read the same on every desktop"],
      ["crates/b/src/lib.rs", 'pub const API: &str = include_str!("../../../docs/API.md");\npub fn more() {}\n', true, false, false, "a linked crate's plain code"],
      ["crates/shell/src/browser/tab.rs", "pub fn open2() {}\n", false, false, true, "a module the macOS tests filter names (browser::)"],
      ["crates/shell/tests/keys.rs", "use seq_shell::through::pick;\nfn more() {}\n", false, false, true, "the macOS tests' own file under tests/ (keys::)"],
      ["crates/shell/src/through.rs", "pub fn pick2() {}\n", false, false, true, "a module the macOS tests use (seq_shell::through)"],
      ["crates/shell/src/paths.rs", "pub fn home2() {}\n", false, false, true, "a module a macOS tests' module uses (crate::paths)"],
      ["crates/shell/src/live.rs", "pub fn turn2() {}\n", false, false, false, "the package's code the macOS tests leave to Linux"],
      ["crates/d/src/lib.rs", "pub fn more() {}\n", false, false, false, "another root crate's plain code: Linux runs its tests"],
      ["crates/d/src/lib.rs", '#[cfg(target_os = "macos")]\npub fn more() {}\n', false, false, true, "another root crate's macOS-only code: only the macOS job runs it"],
      ["crates/b/tests/t.rs", 'const F: &str = "tests/fixtures/only-b.json";\n#[cfg(target_os = "macos")]\n#[test]\nfn mac() {}\n', false, false, true, "a root crate's macOS-only test: the root job runs it; the app never builds a linked crate's tests"],
      [".github/workflows/ci.yml", null, true, true, true, "the workflow: any doubt runs the job"],
    ];
    let at = base;
    for (const [f, text, native, macos, desktop, why] of cases) {
      const next = commit(f, text ?? fs.readFileSync(path.join(r.dir, f), "utf8") + "\n# touched\n");
      assert.deepEqual(answers(at, next), { native, macos, desktop }, `${f}: ${why}`);
      at = next;
    }
    // A file the change deletes is judged by what it held.
    r.git("rm", "-q", "native/app/src/mac/deep.rs");
    r.git("commit", "-q", "-m", "rm");
    const gone = r.git("rev-parse", "HEAD");
    assert.equal(answers(at, gone).macos, true, "a deleted module that only macOS declared");
    fs.rmSync(out, { force: true });
  } finally { fs.rmSync(r.dir, { recursive: true, force: true }); }
});

test("the macOS tests a pull request runs: the crates its macOS-only changes are in and every crate above them; anything else, all", () => {
  const r = repo();
  const t = (files) => osTests(r.dir, TARGETS.desktop, files);
  assert.equal(t(["crates/b/src/lib.rs"]), "package(=b) | rdeps(=b)");
  assert.equal(t(["crates/shell/src/browser/tab.rs", "crates/b/src/lib.rs", "crates/b/Cargo.toml"]), "package(=b) | rdeps(=b) | package(=seq-shell) | rdeps(=seq-shell)");
  for (const f of [".github/workflows/ci.yml", "Cargo.lock", ".config/nextest.toml", "scripts/used.mjs"]) assert.equal(t(["crates/b/src/lib.rs", f]), "all()", `${f} is in no crate: every test`);
  assert.equal(t([]), "all()", "nothing to go on: every test");
});

test("Windows-only code (what the Windows root job takes): a cfg naming Windows, a module declared under one, the build's own files; not the macOS tests' modules", () => {
  const r = repo();
  try {
    const out = path.join(r.dir, "..", `${path.basename(r.dir)}.out`);
    const commit = (f, text) => { r.write(f, text); r.git("add", "-A"); r.git("commit", "-q", "-m", f); return r.git("rev-parse", "HEAD"); };
    const answers = (a, b) => {
      fs.writeFileSync(out, "");
      const p = cli(r.dir, ["reach", a, b], { GITHUB_OUTPUT: out });
      assert.equal(p.status, 0, p.stderr);
      const said = Object.fromEntries(fs.readFileSync(out, "utf8").trim().split("\n").map((l) => l.split("=")).map(([k, v]) => [k, v === "true"]));
      return { desktop: said.desktop, windows: said["windows-root"] };
    };
    const cases = [
      // [file, a new text, desktop (macOS), windows, why]
      ["crates/d/src/lib.rs", "pub fn more() {}\n", false, false, "plain code: Linux runs its tests"],
      ["crates/d/src/lib.rs", "#[cfg(windows)]\npub fn more() {}\n", false, true, "a cfg naming Windows"],
      ["crates/d/src/lib.rs", "pub fn more() {}\n", false, true, "it named one before the change"],
      ["crates/d/src/lib.rs", 'pub fn more() { if cfg!(any(windows, target_os = "macos")) {} }\n', true, true, "a cfg! naming both"],
      ["crates/d/src/lib.rs", "#[cfg(target_family = \"windows\")]\nmod win;\n", true, true, "a module declared under a Windows cfg (and macOS's: it named macOS before)"],
      ["crates/d/src/win.rs", "pub fn open() {}\n", false, true, "the module itself"],
      ["crates/d/res/app.rc", "1 ICON x\n", false, true, "a Windows resource: the build's own"],
      // A cfg rustfmt split over lines: the predicate on a line of its own counts (and a cfg naming only Linux does not).
      ["crates/d/src/e.rs", '#[cfg(any(\n    target_os = "linux",\n    target_os = "freebsd"\n))]\npub fn a() {}\n', false, false, "control: a multi-line cfg naming no Windows"],
      ["crates/d/src/e.rs", '#[cfg(any(\n    target_os = "linux",\n    windows\n))]\npub fn a() {}\n', false, true, "a multi-line cfg naming windows on a line of its own"],
      ["crates/d/src/f.rs", 'pub fn a() -> bool {\n    cfg!(all(\n        unix,\n        not(target_os = "linux")\n    ))\n}\n', false, false, "control: a multi-line cfg! naming no Windows"],
      ["crates/d/src/f.rs", 'pub fn a() -> bool {\n    cfg!(any(\n        unix,\n        windows\n    ))\n}\n', false, true, "a multi-line cfg! naming windows"],
      ["crates/d/src/h.rs", '#[cfg(target_env = "msvc")]\npub fn b() {}\n', false, true, "target_env msvc is Windows's"],
      ["crates/d/src/lib.rs", "pub mod e;\n", false, true, "back to plain (it named Windows before)"],
      ["crates/d/src/lib.rs", 'pub mod e;\n#[cfg(any(\n    windows,\n    target_os = "linux"\n))]\nmod sys;\n', false, true, "a module declared under a multi-line Windows cfg"],
      ["crates/d/src/sys.rs", "pub fn open() {}\n", false, true, "that module itself"],
      ["crates/d/src/lib.rs", 'pub mod e;\n#[cfg(any(\n    target_os = "macos",\n    target_os = "linux"\n))]\nmod sys;\n', true, true, "the same module now under a multi-line macOS cfg (it named Windows before)"],
      ["crates/d/src/sys.rs", "pub fn open2() {}\n", true, false, "a module declared under a multi-line macOS cfg is macOS's"],
      ["crates/shell/src/browser/tab.rs", "pub fn open2() {}\n", true, false, "a module only the macOS tests run: macOS's"],
      [".github/workflows/ci.yml", null, true, true, "the workflow: any doubt runs the job"],
    ];
    let at = r.git("rev-parse", "HEAD");
    for (const [f, text, desktop, windows, why] of cases) {
      const next = commit(f, text ?? fs.readFileSync(path.join(r.dir, f), "utf8") + "\n# touched\n");
      assert.deepEqual(answers(at, next), { desktop, windows }, `${f}: ${why}`);
      at = next;
    }
    fs.rmSync(out, { force: true });
  } finally { fs.rmSync(r.dir, { recursive: true, force: true }); }
});

test("the verdict: every job passed; a job may be skipped only when the changes job passed and gave its answer as false", () => {
  const ok = { result: "success", outputs: {} }, skipped = { result: "skipped", outputs: {} };
  const needs = (said, over = {}) => ({ changes: { result: "success", outputs: said }, lint: ok, "electron-macos": ok, "electron-windows": ok, "rust-macos": ok, ...over });
  const skip = { "electron-macos": "electron", "electron-windows": "electron", "rust-macos": "desktop" };
  const yes = { electron: "true", desktop: "true" }, no = { electron: "false", desktop: "false" };
  const appOff = { "electron-macos": skipped, "electron-windows": skipped }, desktopOff = { "rust-macos": skipped };
  assert.deepEqual(verdict(needs(yes), skip), { ok: true, bad: [] });
  assert.deepEqual(verdict(needs(no, { ...appOff, ...desktopOff }), skip), { ok: true, bad: [] }, "skipped because nothing reaches them");
  assert.deepEqual(verdict(needs({ electron: "false", desktop: "true" }, appOff), skip), { ok: true, bad: [] }, "each job by its own answer");
  assert.deepEqual(verdict(needs({ electron: "false", desktop: "true" }, { ...appOff, ...desktopOff }), skip).bad, ["rust-macos skipped"], "the other answer does not excuse it");
  assert.deepEqual(verdict(needs(yes, appOff), skip).bad, ["electron-macos skipped", "electron-windows skipped"], "skipped though the change reaches them");
  assert.equal(verdict(needs(no, { ...appOff, changes: { result: "failure", outputs: no } }), skip).ok, false, "the changes job failed: its skips count as red");
  assert.equal(verdict(needs({}, appOff), skip).ok, false, "no answer is not false");
  assert.deepEqual(verdict(needs(no, { lint: skipped }), skip).bad, ["lint skipped"], "only the named jobs may be skipped");
  assert.deepEqual(verdict(needs({ ...no, toString: "false" }, { lint: skipped }), { ...skip }).bad, ["lint skipped"]);
  for (const result of ["failure", "cancelled"]) assert.deepEqual(verdict(needs(no, { "electron-macos": { result, outputs: {} } }), skip).bad, [`electron-macos ${result}`]);
  assert.equal(verdict({}, skip).ok, false, "no jobs is not a pass");
  // The command the `checks` job runs.
  const run = (n, s = "electron-macos:electron electron-windows:electron rust-macos:desktop") => cli(ROOT, ["verdict"], { NEEDS: JSON.stringify(n), SKIPPABLE: s });
  assert.equal(run(needs(yes)).status, 0);
  assert.equal(run(needs(no, { ...appOff, ...desktopOff })).status, 0);
  const red = run(needs(yes, appOff));
  assert.equal(red.status, 1);
  assert.match(red.stdout, /not green: electron-macos skipped, electron-windows skipped/);
  assert.equal(run(needs(no, appOff), "").status, 1, "nothing is skippable unless the workflow names it");
  assert.equal(cli(ROOT, ["verdict"], { NEEDS: "" }).status, 1);
});

test("this repository: the Electron desktop links the core and the shell crates and reads the brand book and the fixtures; a docs page skips both jobs", () => {
  const electron = inputs(ROOT, TARGETS.electron), desktop = inputs(ROOT, TARGETS.desktop);
  assert.equal(electron.folder, null);
  // The desktop job's crates are the root workspace's members, read here from its manifest.
  const members = JSON.parse(/^members\s*=\s*(\[[^\]]*\])/m.exec(fs.readFileSync(path.join(ROOT, "Cargo.toml"), "utf8"))[1]);
  assert.ok(members.length > 10, "control: the root workspace's members are read");
  assert.deepEqual(desktop.members, [...members].sort());
  for (const d of [...electron.crates, ...desktop.crates]) assert.ok(fs.existsSync(path.join(ROOT, d, "Cargo.toml")), `${d} is a crate`);
  const reach = (i, f) => touching(i, [f]).length > 0;
  for (const f of ["desktop/src/main.tsx", "desktop/main.cjs", "crates/seq-bridge/src/main.rs", "crates/daemon/src/main.rs", "Cargo.lock", "crates/core/src/approval.rs", "crates/seq-shell/src/live.rs", "Cargo.toml", ".github/workflows/ci.yml", "scripts/ci-changes.mjs", "scripts/ci-mtimes.mjs", "assets/icons/more-h.svg", "docs/brand/v2/BRAND.md", "tests/fixtures/fake-bins/fake-claude", "crates/seq-shell/Cargo.toml", "crates/seq-providers/build.rs", "crates/core/skills/test-first/SKILL.md"]) assert.ok(reach(electron, f), `${f} reaches the Electron desktop`);
  for (const f of ["README.md", "CONTRIBUTING.md", "docs/USING.md", "docs/CODEMAP.md", "scripts/ci-changes.test.mjs", "crates/seq-guards/src/lib.rs", "crates/seq-shell/tests/journey_delegate_failover.rs", "crates/core/tests/rev1174.rs"]) assert.ok(!reach(electron, f), `${f} does not reach the Electron desktop`);
  for (const f of ["crates/seq-shell/src/browser.rs", "crates/core/src/approval.rs", "crates/core/tests/rev1174.rs", "crates/seq-guards/src/lib.rs", "crates/daemon/src/main.rs", "Cargo.lock", "Cargo.toml", ".config/nextest.toml", ".github/workflows/ci.yml", "tests/fixtures/fake-bins/fake-claude"]) assert.ok(reach(desktop, f), `${f} reaches the desktop tests`);
  for (const f of ["README.md", "docs/USING.md", "site/index.html"]) assert.ok(!reach(desktop, f), `${f} does not reach the desktop tests`);
  // Of what reaches them, the macOS-only part by osOnly's rules (the desktop job's answer; on the app's tree too).
  const mac = (target, files) => osOnly(ROOT, target, files, { base: "HEAD", head: "HEAD" });
  const nativeMac = ["crates/seq-shell/src/subscription.rs", "Cargo.lock", "Cargo.toml", ".github/workflows/ci.yml"];
  const nativeNot = ["crates/seq-bridge/src/main.rs", "crates/seq-bridge/src/rpc.rs", "crates/core/src/approval.rs", "assets/icons/more-h.svg"];
  assert.deepEqual(mac({ ...TARGETS.electron, mac: true }, [...nativeMac, ...nativeNot]), nativeMac);
  // Contract change: the code the subscription tests check is macOS's too (through_agents.rs, #96; live.rs, which
  // they name). A module none of the macOS tests name stays Linux's. A macOS-only test outside seq-shell (core's
  // rev1174, seq-accounts' tests) is macOS's: it ran nowhere before the job took the whole root workspace.
  const desktopMac = ["crates/seq-shell/src/browser/cdp.rs", "crates/seq-shell/src/subscription.rs", "crates/seq-shell/src/through_agents.rs", "crates/seq-shell/src/live.rs", "crates/core/tests/rev1174.rs", "crates/seq-accounts/src/lib.rs", "Cargo.lock", ".github/workflows/ci.yml"];
  // The app's sources a root test reads as text (seq-guards): data, even its macOS-only module and its manifest.
  for (const f of ["desktop/main.cjs", "desktop/src/theme.css"]) assert.ok(reach(desktop, f), `control: a root test reads ${f}`);
  const desktopNot = ["crates/seq-shell/src/turn.rs", "crates/core/src/approval.rs", "desktop/main.cjs", "desktop/src/theme.css", "desktop/preload.cjs"];
  assert.deepEqual(mac(TARGETS.desktop, [...desktopMac, ...desktopNot]), desktopMac);
  // The macOS-only tests check more than their own modules: every module of the package they name runs them when it
  // changes (#96 changed through_agents.rs, which only subscription:: tests, and the pull request skipped them). Read
  // here on its own: the tests' files from the workflow's filter, the names by a plain scan.
  const pkg = "crates/seq-shell";
  const tracked = spawnSync("git", ["ls-files", pkg], { cwd: ROOT, encoding: "utf8", windowsHide: true }).stdout.split("\n").filter((f) => f.endsWith(".rs"));
  const filter = macTestModules(fs.readFileSync(path.join(ROOT, ".github/workflows/ci.yml"), "utf8"));
  assert.equal(filter.package, "seq-shell", "the filter names its package");
  const names = filter.modules;
  const macTests = tracked.filter((f) => names.some((n) => [`${pkg}/src/${n}`, `${pkg}/tests/${n}`].some((p) => f === `${p}.rs` || f.startsWith(`${p}/`))));
  assert.ok(macTests.length > 0, "control: the macOS-only tests' files are found");
  const used = new Set();
  for (const f of macTests) for (const m of fs.readFileSync(path.join(ROOT, f), "utf8").matchAll(/\b(?:crate|seq_shell)::(\w+)/g)) used.add(m[1]);
  const usedFiles = tracked.filter((f) => [...used].some((n) => f === `${pkg}/src/${n}.rs` || f.startsWith(`${pkg}/src/${n}/`)));
  const checked = [...new Set([...usedFiles, ...macTests])];
  assert.deepEqual(mac(TARGETS.desktop, checked), checked, "a module the macOS-only tests name runs them");
});

test("the native window's answer: its own folder and the crates it links; the engine behind the link does not reach it", () => {
  const app = inputs(ROOT, TARGETS.app);
  assert.equal(app.folder, "app");
  const linked = [...fs.readFileSync(path.join(ROOT, "app/Cargo.toml"), "utf8").matchAll(/path = "\.\.\/(crates\/[\w-]+)"/g)].map((m) => m[1]);
  assert.ok(linked.length >= 2, "control: its manifest names the crates it links");
  for (const crate of linked) assert.ok(app.crates.includes(crate), crate);
  const reach = (f) => touching(app, [f]).length > 0;
  for (const f of ["app/src/main.rs", "app/Cargo.lock", "app/rust-toolchain.toml", "app/src/nova.css", "Cargo.toml", ".github/workflows/ci.yml", ...linked.map((c) => `${c}/src/lib.rs`)]) assert.ok(reach(f), `${f} reaches the native window`);
  for (const f of ["crates/seq-bridge/src/main.rs", "crates/core/src/store.rs", "desktop/src/main.tsx", "crates/nova-link/tests/link.rs", "README.md", "Cargo.lock"]) assert.ok(!reach(f), `${f} does not reach the native window`);
});

test("the site and formal answers: their folders and the paths their sources name; nothing else reaches them", () => {
  // A script's strings open with any of three quotes; a comment line names nothing.
  assert.deepEqual(literals(`const a = 'docs/x'; const b = "y/z"; const c = \`w/v\`;\n// 'not/this'\n# "nor/this"`, "\"'`"), ["docs/x", "y/z", "w/v"]);
  assert.deepEqual(literals(`#[path = "m/mod.rs"] mod m;`), ["m/mod.rs"], "a Rust attribute is not a comment");
  const site = inputs(ROOT, TARGETS.site), formal = inputs(ROOT, TARGETS.formal);
  const reach = (i, f) => touching(i, [f]).length > 0;
  // The site's tests read the app's tokens (brand.test.mjs): a token change reaches the site, as a site page does.
  assert.ok(reach(site, "site/src/app/mode.ts") && reach(site, "site-nova/tests/build-config.test.mjs"));
  assert.ok(reach(site, "docs/brand/v2/tokens.json"), `the app's tokens are read: ${site.named}`);
  assert.ok(reach(formal, "docs/formal/Approvals.tla") && reach(formal, "scripts/formal-check.mjs"));
  // A state machine a spec models reaches formal (touched.mjs selects the local formal checks by the same list).
  for (const f of ["crates/core/src/approval.rs", "crates/core/src/failover.rs", "crates/seq-providers/src/failover.rs"]) assert.ok(reach(formal, f) && !reach(site, f), `${f} reaches formal only`);
  assert.ok(!reach(formal, "crates/core/src/approval_rules.rs"), "only the modelled files");
  for (const f of ["desktop/src/main.tsx", "crates/core/src/runner.rs", "docs/USING.md", "scripts/verify.mjs"]) {
    assert.ok(!reach(site, f) && !reach(formal, f), `${f} reaches none of them`);
  }
  // A workflow change runs every job.
  assert.ok([site, formal].every((i) => reach(i, ".github/workflows/ci.yml")));
});
