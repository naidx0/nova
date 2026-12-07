// scripts/lint-traps.mjs: each trap has a planted case it finds (positive control) and a near miss it passes (negative
// control). Specimens are written here, never read from the repo; the end-to-end test makes its own git repo.
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { addedLines, findTraps } from "./lint-traps.mjs";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "lint-traps.mjs");
/** The rules one file trips, every line counted as added. */
const rules = (text, scanners = []) => findTraps({ changed: [{ path: "crates/a/src/x.rs", text, added: null }], scanners }).map((f) => f.rule);

const params = (n) => Array.from({ length: n }, (_, i) => `a${i}: Vec<(u8, u8)>`).join(", ");

test("too_many_arguments: 8 parameters without an allow is found; 7, an allow above, or a trait impl is not", () => {
  assert.deepEqual(rules(`pub fn f(${params(8)}) {}\n`), ["too_many_arguments"]);
  assert.deepEqual(rules(`impl S {\n    fn g<T: Into<(u8, u8)>>(\n        &self,\n        ${params(7)},\n    ) -> u8 { 0 }\n}\n`), ["too_many_arguments"], "self counts, generics and multi-line signatures are read");
  assert.deepEqual(rules(`pub fn f(${params(7)}) {}\n`), []);
  assert.deepEqual(rules(`/// Docs.\n#[allow(clippy::too_many_arguments)]\npub fn f(${params(8)}) {}\n`), []);
  assert.deepEqual(rules(`impl T for S {\n    fn f(${params(8)}) {}\n}\n`), [], "clippy lints the trait, not its impls");
  assert.deepEqual(rules(`fn f(cb: fn(u8, u8, u8, u8, u8, u8, u8, u8)) {}\n// fn g(${params(9)})\nconst S: &str = "fn h(${params(9)})";\n`), [], "a fn pointer type, a comment and a string are not signatures");
});

test("cloned_ref_to_slice_refs: &[x.clone()] is found; a vec or two elements are not", () => {
  assert.deepEqual(rules("fn f(x: &String) { g(&[x.clone()]); g(&[self.id.clone()]); }\n"), ["cloned_ref_to_slice_refs", "cloned_ref_to_slice_refs"]);
  assert.deepEqual(rules("fn f(x: &String) { g(&vec![x.clone()]); g(&[x.clone(), y]); g(std::slice::from_ref(x)); }\n"), []);
  assert.deepEqual(rules("fn f() { let mut routed = mate.clone(); routed.n = 1; key(&[routed.clone()]); }\n"), ["cloned_ref_to_slice_refs"], "#302's: a mutable binding is still found");
  assert.deepEqual(rules("fn f(p: PathBuf) { spawn(Box::new(move |_: &Store| { Roots::new(&[p.clone()]) })); }\n"), [], "nor one a move closure owns");
});

test("redundant_closure: |a, b| path(a, b) is found; another order, a method or more work is not", () => {
  // #307's: a path handed to vcx.update; and a fn of the same file.
  assert.deepEqual(rules("fn keep(k: &u8, v: &u8) -> bool { true }\nfn f() { vcx.update(|window, cx| nova_kit::overlays::close(window, cx)); m.retain(|k, v| keep(k, v)); }\n"), ["redundant_closure", "redundant_closure"]);
  assert.deepEqual(rules("fn f() { x(|a, b| cmp(b, a)); x(|a, b| self.cmp(a, b)); x(|a, b| A::f(a, b).x); x(|a, b| A::f(a, b)?); }\n"), [], "another order, a method, more work");
  assert.deepEqual(rules("fn cmp(a: &u8, b: &u8) {}\nfn save(w: u8, cx: u8) {}\nfn run() { b.on_click(move |e, w, cx| f(e, w, cx)); let save = hooks.on_save; cx.update(|w, cx| save(w, cx)); Box::new(|w, cx| k::close(w, cx)); v.iter().max_by(|a, b| cmp(a, b)); }\n"), [], "a local closure (even one named like a fn), a Box<dyn Fn>, an iterator's by-reference callback");
});

test("await_holding_lock: a std lock guard alive at an .await is found; dropped, scoped or a tokio lock is not", () => {
  assert.deepEqual(rules("async fn f(m: &Mutex<u8>) {\n    let g = m.lock().unwrap();\n    tick().await;\n    *g;\n}\n"), ["await_holding_lock"]);
  assert.deepEqual(rules("async fn f(m: &Mutex<u8>) {\n    let mut g = m.lock();\n    tick().await;\n}\n"), ["await_holding_lock"], "a poison-free lock has no unwrap");
  assert.deepEqual(rules("async fn f(m: &Mutex<u8>) {\n    let g = m.lock().unwrap();\n    drop(g);\n    tick().await;\n}\n"), ["await_holding_lock"], "#298's: clippy still refuses a guard dropped before the await");
  assert.deepEqual(rules("async fn f(m: &Mutex<u8>) {\n    {\n        let g = m.lock().unwrap();\n        *g;\n    }\n    tick().await;\n}\n"), [], "its block closed first");
  assert.deepEqual(rules("async fn f(m: &Mutex<u8>) {\n    let id = {\n        let s = m.lock().unwrap();\n        s.id()\n    };\n    tick().await;\n}\n"), [], "a block that ends the guard before the await");
  assert.deepEqual(rules("async fn f(m: &tokio::sync::Mutex<u8>) {\n    let g = m.lock().await;\n    tick().await;\n    let n = m2.lock().unwrap().clone();\n    let k = m3.lock().expect(\"held\").take();\n    tick().await;\n}\n"), [], "an async lock, and a value copied out");
});

test("deprecated ScrollWheelEvent is found; an allow(deprecated) or a comment is not", () => {
  assert.deepEqual(rules("use gpui::{px, ScrollWheelEvent};\n"), ["deprecated_scroll_wheel"]);
  assert.deepEqual(rules("#[allow(deprecated)]\nuse gpui::{px, ScrollWheelEvent};\n// ScrollWheelEvent was replaced\n"), []);
});

test("a new #[cfg(test)] above the first one a source scan slices to is found; below it, or a looping scan, is not", () => {
  const scanner = { path: "native/scenes/tests/dm_lines.rs", text: 'fn scan() {\n    let src = include_str!("../src/chat/dm.rs");\n    let to = src.find("#[cfg(test)]").expect("tests");\n}\n' };
  const dm = "fn card() {}\n#[cfg(test)]\nfn helper() {}\nfn more() {}\n#[cfg(test)]\nmod tests {}\n";
  const one = (added, scanners = [scanner]) => findTraps({ changed: [{ path: "native/scenes/src/chat/dm.rs", text: dm, added }], scanners }).map((f) => [f.rule, f.line]);
  assert.deepEqual(one(new Set([2, 3])), [["cfg_test_above_scan", 2]]);
  assert.deepEqual(one(new Set([5])), [], "only the first occurrence moves the slice");
  assert.deepEqual(one(new Set([2, 3]), []), [], "no scan reads the file");
  const helper = "fn card() {}\n/// Docs.\n#[cfg(test)]\nfn helper() {}\n\n#[cfg(test)]\nmod tests {}\n";
  assert.deepEqual(findTraps({ changed: [{ path: "native/scenes/src/chat/dm.rs", text: helper, added: new Set([3, 4]) }], scanners: [scanner] }), [], "a test helper right above the tests cuts nothing out");
  const looping = { path: scanner.path, text: 'fn scan() {\n    let src = include_str!("../src/chat/dm.rs");\n    while let Some(i) = rest.find("#[cfg(test)]") {}\n}\n' };
  assert.deepEqual(one(new Set([2, 3]), [looping]), [], "a scan that skips every test block is not cut short");
  const other = { path: scanner.path, text: 'fn scan() {\n    let dm = include_str!("../src/chat/dm.rs");\n    let src = include_str!("../src/a.rs");\n    let to = src.find("#[cfg(test)]").unwrap();\n    assert!(dm.contains("x"));\n}\n' };
  assert.deepEqual(one(new Set([2, 3]), [other]), [], "the scan reads this file whole and cuts another one");
  const self = { path: "native/shell/src/header.rs", text: 'fn a() {}\n#[cfg(test)]\nfn h() {}\nfn b() {}\n#[cfg(test)]\nmod t { fn x() { let s = include_str!("header.rs"); let b = &s[..s.find("#[cfg(test)]").unwrap()]; } }\n' };
  assert.deepEqual(findTraps({ changed: [{ path: self.path, text: self.text, added: new Set([2]) }], scanners: [self] }).map((f) => f.rule), ["cfg_test_above_scan"], "a file that scans itself");
});

test("only added lines count, and the diff's hunks give them", () => {
  const diff = "diff --git a/x.rs b/x.rs\n--- a/x.rs\n+++ b/x.rs\n@@ -1,0 +2,2 @@\n+a\n+b\n@@ -9 +11 @@\n-c\n+d\ndiff --git a/y.rs b/y.rs\n--- a/y.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-gone\n";
  assert.deepEqual([...addedLines(diff)].map(([f, s]) => [f, [...s]]), [["x.rs", [2, 3, 11]]]);
  const text = `pub fn f(${params(8)}) {}\npub fn g(${params(8)}) {}\n`;
  assert.deepEqual(findTraps({ changed: [{ path: "a.rs", text, added: new Set([2]) }], scanners: [] }).map((f) => f.line), [2]);
});

test("the command scans the diff against the base, names file:line with a hint, and exits 1; a clean diff exits 0", (t) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "lint-traps-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const git = (...a) => {
    const r = spawnSync("git", ["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "core.autocrlf=false", ...a], { cwd: dir, encoding: "utf8", windowsHide: true });
    assert.equal(r.status, 0, r.stderr);
  };
  const write = (f, s) => { fs.mkdirSync(path.dirname(path.join(dir, f)), { recursive: true }); fs.writeFileSync(path.join(dir, f), s); };
  git("init", "-q");
  write("src/old.rs", "fn old() { v.sort_by(|a, b| cmp(a, b)); }\n");
  git("add", "."); git("commit", "-qm", "base"); git("update-ref", "refs/remotes/origin/main", "HEAD");
  const run = (...flags) => spawnSync(process.execPath, [SCRIPT, "--repo", dir, ...flags], { encoding: "utf8", windowsHide: true });
  write("src/old.rs", "fn old() { v.sort_by(|a, b| cmp(a, b)); }\nfn fine() {}\n");
  let r = run("--strict");
  assert.equal(r.status, 0, r.stdout + r.stderr);
  write("src/new.rs", "fn f(x: &String) { g(&[x.clone()]); }\n");
  git("add", "src/new.rs"); git("commit", "-qm", "new");
  r = run("--strict");
  assert.equal(r.status, 1, r.stdout + r.stderr);
  assert.match(r.stdout, /src\/new\.rs:1: cloned_ref_to_slice_refs: .*from_ref/);
  assert.doesNotMatch(r.stdout, /old\.rs/, "a trap on an unchanged line is not reported");
  // Advisory without --strict (the pre-push step): the same findings, exit 0.
  r = run();
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.match(r.stdout, /src\/new\.rs:1: cloned_ref_to_slice_refs/);
});
