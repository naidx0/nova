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

test("items_after_test_module: an item after the inline #[cfg(test)] mod is found; a mod after it, mod tests; or an allow is not", () => {
  // #307's: test helpers put below the tests module of bot_cards.rs and more.rs.
  const after = "fn card() {}\n#[cfg(test)]\nmod tests {\n    fn t() {}\n}\n\n#[cfg(test)]\npub(crate) fn frames_held() -> usize {\n    0\n}\n";
  const found = findTraps({ changed: [{ path: "crates/a/src/x.rs", text: after, added: null }], scanners: [] }).filter((f) => f.rule === "items_after_test_module");
  assert.deepEqual(found.map((f) => f.line), [8], "named at the first item after the tests");
  assert.deepEqual(rules("mod inner {\n    #[cfg(test)]\n    mod tests {}\n    use std::fmt;\n}\n"), ["items_after_test_module"], "in a nested module too");
  assert.deepEqual(rules("fn card() {}\n#[cfg(test)]\nfn helper() {}\n#[cfg(test)]\nmod tests {\n    fn t() {}\n}\n"), [], "helpers above the tests");
  assert.deepEqual(rules("#[cfg(test)]\nmod tests {}\nfn late() {}\n#[cfg(test)]\nmod more_tests;\n"), [], "clippy lets it be when a mod follows");
  assert.deepEqual(rules("#[cfg(test)]\nmod tests;\nfn late() {}\n"), [], "an out-of-line mod tests; is not one");
  assert.deepEqual(rules("#[cfg(test)]\nmod tests {}\nthread_local! { static A: u8 = 0; }\nfn late() {}\n"), [], "nor when a macro expands items after it");
  assert.deepEqual(rules("#[cfg(test)]\nmod tests {}\n#[derive(Debug, Serialize)]\nstruct Row;\nfn late() {}\n"), [], "a crate's derive (serde's) counts as one");
  assert.deepEqual(rules("#[cfg(test)]\nmod tests {}\n#[test]\nfn late() {}\n"), [], "and so does #[test]");
  assert.deepEqual(rules("#[cfg(test)]\nmod a {}\nfn late() {}\n#[cfg(test)]\nmod b {}\n"), [], "only a module's first test mod is read");
  assert.deepEqual(rules("#[cfg(test)]\nmod tests {}\n#[derive(Debug, Clone)]\nstruct Row;\n"), ["items_after_test_module"], "a std derive does not");
  assert.deepEqual(rules("#[allow(clippy::items_after_test_module)]\n#[cfg(test)]\nmod tests {}\nfn late() {}\n"), []);
  const added = (lines) => findTraps({ changed: [{ path: "a.rs", text: after, added: new Set(lines) }], scanners: [] }).map((f) => f.rule);
  assert.deepEqual(added([1]), [], "an old trap a diff does not touch");
});

test("manual_is_multiple_of: % <int> == 0 or != 0 on a value the file shows unsigned is found; signed, inferred or a float is not", () => {
  // #315's: `i % 3 == 0` with `i: usize`, a fn parameter (clippy's stable still lints a literal divisor).
  assert.deepEqual(rules("fn message(i: usize) -> u8 {\n    match i {\n        _ if i % 3 == 0 => 1,\n        _ => 0,\n    }\n}\n"), ["manual_is_multiple_of"]);
  assert.deepEqual(rules("fn f(n: i64) -> bool { let k: u8 = 3; k % 2 != 0 || (n as u64) % 4 == 0 || n as usize % 2 > 0 }\n"), ["manual_is_multiple_of", "manual_is_multiple_of", "manual_is_multiple_of"], "a let with its type, and casts");
  assert.deepEqual(rules("fn f(n: i32, m: u64) -> bool { n % 3 == 0 || (m as i64) % 2 == 0 || -7 % 3 == 0 || 7u32 % 2 == 0 }\n"), [], "signed values, signed casts and literals");
  assert.deepEqual(rules("fn f(i: usize) {\n    for i in 0..200 {\n        let r = if i % 2 == 0 { 1 } else { 2 };\n    }\n    v.iter().enumerate().map(|(i, _)| i % 2 == 0);\n}\n"), [], "#315's: a loop variable or a closure's argument is inferred, and clippy passed it, even under a usize of the same name");
  assert.deepEqual(rules("fn f(x: f64, y: u8, v: Vec<u8>) -> bool { x % 2.0 == 0.0 || y % 3 == 1 || y.is_multiple_of(3) || y % n == 0 || v.len() % 4 == 0 }\n"), [], "a float, another remainder, the method, a divisor that is not a literal, a value of no written type");
});

test("type_complexity: a type clippy scores over 250 is found; a named part, a shallower type or a trait impl is not", () => {
  // #307's frame_cache.rs:58: RefCell<Vec<Box<dyn Fn(u64, &mut App)>>> scores 281.
  assert.deepEqual(rules("thread_local! {\n    static SWEEPS: RefCell<Vec<Box<dyn Fn(u64, &mut App)>>> = RefCell::new(Vec::new());\n}\n"), ["type_complexity"]);
  assert.deepEqual(rules("struct S {\n    pub hooks: Rc<RefCell<Vec<Box<dyn Fn(&mut Window, &mut App) -> bool>>>>,\n}\nfn f(cb: Option<Box<dyn Fn(Vec<(u8, u8)>, &mut App) -> Option<Vec<u8>>>>) {}\nfn g() { let x: Rc<RefCell<Vec<Box<dyn Fn(u64, &mut App)>>>> = todo!(); }\n"), ["type_complexity", "type_complexity", "type_complexity"], "a field, a parameter and a let");
  assert.deepEqual(rules("type Sweep = Box<dyn Fn(u64, &mut App)>;\nstatic SWEEPS: RefCell<Vec<Sweep>> = RefCell::new(Vec::new());\nstatic M: Arc<Mutex<HashMap<String, Vec<u8>>>> = todo!();\n"), [], "a type alias, and four levels of plain paths (190)");
  assert.deepEqual(rules("impl T for S {\n    fn f(&self, cb: Rc<RefCell<Vec<Box<dyn Fn(u64, &mut App)>>>>) {}\n}\n"), [], "clippy leaves a trait impl's signature to the trait");
  assert.deepEqual(rules("async fn connect() -> (Sink<Ws<Tls<Tcp>>, Message>, Stream<Ws<Tls<Tcp>>>) { todo!() }\n"), [], "an async fn's return is an impl Future to clippy (seq-relay's mailbox.rs)");
  assert.deepEqual(rules("#[allow(clippy::type_complexity)]\nstatic SWEEPS: RefCell<Vec<Box<dyn Fn(u64, &mut App)>>> = todo!();\n"), []);
});

test("the files a scan cuts at its first #[cfg(test)] come from the scans' own folder walks and paths", () => {
  // #307's: split.rs gained a #[cfg(test)] helper above code that scans walking native/scenes/src stop reading at.
  const glide = { path: "native/kit/tests/glide.rs", text: 'fn no_scene_paints() {\n    let scenes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scenes/src");\n    walk(&scenes);\n    let painted = src.split("#[cfg(test)]").next().unwrap_or(&src);\n}\n' };
  const files = ["native/scenes/src/pages/factory/split.rs", "native/kit/src/lib.rs", "crates/seq-peer/src/team.rs"];
  const split = "pub fn state() {}\n#[cfg(test)]\npub(crate) fn subs_len() -> usize { 0 }\n\npub(crate) fn forget() {}\n#[cfg(test)]\nmod tests {}\n";
  const one = (path, scanners, added = new Set([2, 3])) => findTraps({ changed: [{ path, text: split, added }], scanners, files }).map((f) => f.rule);
  assert.deepEqual(one("native/scenes/src/pages/factory/split.rs", [glide]), ["cfg_test_above_scan"]);
  const guard = { path: "crates/seq-guards/tests/team.rs", text: 'const CFG: &str = "#[cfg(test)]";\nfn src(rel: &str) -> String { read(format!("{}/../../{rel}", env!("CARGO_MANIFEST_DIR"))) }\nfn code(s: &str) -> &str { &s[..s.find(CFG).unwrap_or(s.len())] }\n#[test]\nfn t() { code(&src("crates/seq-peer/src/team.rs")); }\n' };
  assert.deepEqual(one("crates/seq-peer/src/team.rs", [guard]), ["cfg_test_above_scan"], "a repo-relative path, cut through a named const");
  assert.deepEqual(one("native/kit/src/lib.rs", [glide]), [], "a file outside the folder the scan walks");
  const loops = { path: glide.path, text: glide.text.replace('let painted = src.split("#[cfg(test)]").next().unwrap_or(&src);', 'while let Some(i) = s[at..].find("#[cfg(test)]") { at = i; }') };
  assert.deepEqual(one("native/scenes/src/pages/factory/split.rs", [loops]), [], "a scan that steps over every test block");
  assert.deepEqual(one("native/scenes/src/pages/factory/split.rs", [glide], new Set([5])), [], "the new line is not the #[cfg(test)]");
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

test("cloned_ref_to_slice_refs: equality macros borrow each operand (#454)", () => {
  assert.deepEqual(rules(`assert_eq!(live.hub.pending_ids(), [old.clone()]);
    assert_ne!([self.id.clone()], ids, "stale");
    assert_eq!(
        lookup(a, b),
        [id.clone(),],
    );`), Array(3).fill("cloned_ref_to_slice_refs"));
  assert.deepEqual(rules(`consume([id.clone()]);
    assert_eq!(consume([id.clone()]), vec![id.clone()]);
    assert_eq!(ids, [id.clone(), other]);
    assert_eq!(ids, std::slice::from_ref(&id));
    // assert_eq!(ids, [id.clone()]);
    #[allow(clippy::cloned_ref_to_slice_refs)]
    fn f() { assert_eq!(ids, [id.clone()]); }`), []);
});
