// Run: node --test scripts/codemap.test.mjs
// docs/CODEMAP.md must say something about every crate, module, UI file and script the tree has (ticket 31, "docs that cannot lie").
// The real tree is checked first; the rest proves the check can fail: planted trees with a crate, a module, a UI file and a script
// that the codemap does not list (positive controls), the same trees with every row present (negative control), and the cases a
// listing hides: stale rows, a purpose left as TODO, a row listed twice.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { ROOT, CODEMAP, listFiles, unitsFromFiles, parseCodemap, problems, render } from "./codemap.mjs";

// The folders whose contents are units. Named here as literals and walked below, so `verify touched` (which selects a script test that
// walks a folder for any change under it) runs this test when a crate, a Rust module or a UI file is added.
const WALKED = ["crates/", "native/app/src/", "scripts/"];
const realText = () => fs.readFileSync(path.join(ROOT, CODEMAP), "utf8");

test("every crate, module, UI file and script in the tree is in docs/CODEMAP.md with a purpose, and no row names nothing", () => {
  const found = problems(unitsFromFiles(listFiles()), realText());
  assert.deepEqual(found, [], `${found.length} problem(s); run: node scripts/codemap.mjs --update, then write the purposes`);
});

test("the crates are derived a second way: the folders on disk and the workspace members all have rows", () => {
  const rows = new Set(parseCodemap(realText()).map((r) => r.path));
  const onDisk = fs.readdirSync(path.join(ROOT, WALKED[0]), { withFileTypes: true })
    .filter((e) => e.isDirectory() && fs.existsSync(path.join(ROOT, "crates", e.name, "Cargo.toml")))
    .map((e) => `crates/${e.name}/`);
  assert.ok(onDisk.length >= 12, `expected the workspace's crates, found ${onDisk.length}`);
  for (const c of onDisk) assert.ok(rows.has(c), `${c} has no row in ${CODEMAP}`);
  const members = /members\s*=\s*\[([^\]]*)\]/.exec(fs.readFileSync(path.join(ROOT, "Cargo.toml"), "utf8"))[1].match(/"([^"]+)"/g).map((m) => m.slice(1, -1) + "/");
  for (const m of members) assert.ok(rows.has(m), `workspace member ${m} has no row in ${CODEMAP}`);
  for (const d of WALKED) assert.ok(fs.readdirSync(path.join(ROOT, d)).length > 0, `${d} is empty or gone: the codemap's folders changed`);
});

// A small tree that has one of everything the listing knows, and some files it must not list.
const TREE = [
  "Cargo.toml", "README.md",
  "crates/alpha/Cargo.toml", "crates/alpha/src/lib.rs", "crates/alpha/src/one.rs", "crates/alpha/src/tests.rs", "crates/alpha/src/data.json",
  "crates/alpha/src/two/mod.rs", "crates/alpha/src/three.rs", "crates/alpha/src/three/inner.rs", "crates/alpha/src/three/tests.rs",
  "crates/alpha/tests/it.rs",
  "scripts/tool.mjs", "scripts/tool.test.mjs", "scripts/run.sh", "scripts/tasks/one/check.mjs",
  "docs/INDEX.md",
];
const PLANTED = ["crates/beta/Cargo.toml", "crates/beta/src/lib.rs", "crates/alpha/src/extra.rs", "scripts/newtool.mjs"];
const purposes = (units) => new Map(units.map((u) => [u.path, "says what it owns"]));

test("the listing finds crates, modules, UI files and scripts, and skips what is not a unit", () => {
  const paths = unitsFromFiles(TREE).map((u) => u.path);
  assert.deepEqual(paths, [
    "crates/", "crates/alpha/", "crates/alpha/src/one.rs", "crates/alpha/src/three.rs", "crates/alpha/src/two/",
    "docs/", "scripts/", "scripts/run.sh", "scripts/tasks/", "scripts/tool.mjs",
  ]);
  // not units: lib.rs main.rs mod.rs tests.rs, data files, css, *.test.* files, the folder three/ (it belongs to three.rs), tests/ folders of a crate
});

test("negative control: a codemap with every row passes, in LF and in CRLF", () => {
  const units = unitsFromFiles(TREE);
  const text = render(units, purposes(units));
  assert.deepEqual(problems(units, text), []);
  assert.deepEqual(problems(units, text.replaceAll("\n", "\r\n")), []);
  assert.equal(parseCodemap(text).length, units.length);
});

test("positive control: a crate, a module, a UI file and a script added to the tree but not to the codemap are each named", () => {
  const before = unitsFromFiles(TREE);
  const text = render(before, purposes(before));
  const after = unitsFromFiles([...TREE, ...PLANTED]);
  const found = problems(after, text);
  for (const p of ["crates/beta/", "crates/alpha/src/extra.rs", "scripts/newtool.mjs"]) {
    assert.ok(found.some((f) => f.startsWith(`${p}: exists in the tree, missing from`)), `${p} is not reported: ${found.join(" | ")}`);
  }
  assert.equal(found.length, 3, found.join(" | "));
});

test("every unit counts: removing any one row makes the check name exactly that unit", () => {
  const units = unitsFromFiles(TREE);
  const lines = render(units, purposes(units)).split("\n");
  for (const u of units) {
    const found = problems(units, lines.filter((l) => !l.startsWith(`| \`${u.path}\` |`)).join("\n"));
    assert.equal(found.length, 1, `${u.path}: ${found.join(" | ")}`);
    assert.ok(found[0].startsWith(`${u.path}: exists in the tree`), found[0]);
  }
});

test("a row for something that is gone, a purpose left as TODO and a row listed twice are problems", () => {
  const units = unitsFromFiles(TREE);
  const text = render(units, purposes(units));
  assert.match(problems(units, text + "| `crates/gone/` | was removed |\n").join(), /crates\/gone\/: listed in docs\/CODEMAP.md, not in the tree/);
  assert.match(problems(units, text.replace("| says what it owns |", "| TODO: say what it owns |")).join(), /has no purpose written/);
  assert.match(problems(units, text.replace(/\| says what it owns \|/, "|  |")).join(), /has no purpose written/);
  assert.match(problems(units, text + "| `scripts/tool.mjs` | again |\n").join(), /scripts\/tool.mjs: listed twice/);
});

test("--update keeps written purposes, adds new units as TODO and drops the gone ones", () => {
  const before = unitsFromFiles(TREE);
  const kept = new Map(before.map((u) => [u.path, `purpose of ${u.path}`]));
  kept.set("crates/gone/", "was removed");
  const next = render(unitsFromFiles([...TREE, ...PLANTED]), kept);
  const rows = new Map(parseCodemap(next).map((r) => [r.path, r.purpose]));
  assert.equal(rows.get("scripts/tool.mjs"), "purpose of scripts/tool.mjs");
  assert.match(rows.get("crates/beta/"), /^TODO/);
  assert.equal(rows.has("crates/gone/"), false);
});

test("the listing reads a git tree: untracked files count, ignored files and files deleted from disk do not", () => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "codemap-test-"));
  try {
    const git = (...a) => spawnSync("git", ["-C", tmp, ...a], { encoding: "utf8", windowsHide: true });
    assert.equal(git("init", "-q").status, 0);
    fs.mkdirSync(path.join(tmp, "scripts"));
    fs.mkdirSync(path.join(tmp, "target"));
    fs.writeFileSync(path.join(tmp, ".gitignore"), "target/\n");
    fs.writeFileSync(path.join(tmp, "scripts/tracked.mjs"), "");
    fs.writeFileSync(path.join(tmp, "scripts/gone.mjs"), "");
    git("add", ".gitignore", "scripts/tracked.mjs", "scripts/gone.mjs");
    fs.rmSync(path.join(tmp, "scripts/gone.mjs"));
    fs.writeFileSync(path.join(tmp, "scripts/untracked.mjs"), "");
    fs.writeFileSync(path.join(tmp, "target/built.mjs"), "");
    const files = listFiles(tmp);
    assert.ok(files.includes("scripts/tracked.mjs") && files.includes("scripts/untracked.mjs"));
    assert.ok(!files.includes("scripts/gone.mjs") && !files.includes("target/built.mjs"), files.join(", "));
  } finally {
    fs.rmSync(tmp, { recursive: true, force: true });
  }
});
