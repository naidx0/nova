// Run: node --test scripts/repomap.test.mjs
// .sequence/map.md is the repo's orientation map: defs and imports per file, the files most other files import
// first, cut to 1k/4k/16k token budgets (a token is bytes/4, the estimate context::estimate_tokens uses).
// .sequence/map-index.json is the per-file stat and hash cache; --update reparses only files whose stat or hash
// moved. Planted trees carry the controls: the extractor finds planted Rust and TypeScript defs (positive), and
// non-source files, empty files and stale index rows stay out of the map (negative).
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { extract, run, BUDGETS } from "./repomap.mjs";

// One of every thing the extractor knows, and what it must ignore: a crate with lib, module and an empty file,
// a TypeScript pair with a real edge, plus a markdown and a manifest that are not source.
const TREE = {
  "crates/alpha/Cargo.toml": '[package]\nname = "alpha"\n',
  "crates/alpha/src/lib.rs": [
    "pub mod one;",
    "use crate::one::Alpha;",
    "use std::collections::HashMap;",
    "",
    "pub fn root() -> i32 { 1 }",
    "fn helper() {}",
    "",
  ].join("\n"),
  "crates/alpha/src/one.rs": [
    "use super::root;",
    "",
    "/// The alpha.",
    "pub struct Alpha { pub x: i32 }",
    "",
    "impl Alpha {",
    "    pub fn new() -> Self { Self { x: root() } }",
    "}",
    "",
  ].join("\n"),
  "web/app.ts": [
    'import { helper } from "./util";',
    'import os from "node:os";',
    "",
    "export function render(): number { return helper; }",
    "export class App {}",
    "",
  ].join("\n"),
  "web/util.ts": [
    "/** The helper. */",
    "export const helper = 42;",
    "export interface Cfg { x: number }",
    "export type Id = string;",
    "",
  ].join("\n"),
  "crates/alpha/src/empty.rs": "// only a comment\n",
  "docs/README.md": "# nothing\n",
};

function plant(files) {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "repomap-test-"));
  for (const [rel, text] of Object.entries(files)) {
    const p = path.join(root, rel);
    fs.mkdirSync(path.dirname(p), { recursive: true });
    fs.writeFileSync(p, text);
  }
  return root;
}

const outputs = (root) => {
  const dir = path.join(root, ".sequence");
  const read = (f) => fs.readFileSync(path.join(dir, f), "utf8");
  return { map: read("map.md"), m1: read("map-1k.md"), m4: read("map-4k.md"), m16: read("map-16k.md"), index: read("map-index.json") };
};

test("extract finds rust defs and imports, and skips test-free details (positive control)", () => {
  const { defs, imports } = extract("crates/alpha/src/lib.rs", TREE["crates/alpha/src/lib.rs"]);
  assert.ok(defs.includes("pub mod one"), defs.join(", "));
  assert.ok(defs.includes("pub fn root") && defs.includes("fn helper"), defs.join(", "));
  assert.ok(imports.includes("crate::one::Alpha") && imports.includes("std::collections::HashMap"), imports.join(", "));
  const one = extract("crates/alpha/src/one.rs", TREE["crates/alpha/src/one.rs"]);
  assert.ok(one.defs.includes("pub struct Alpha") && one.defs.includes("impl Alpha") && one.defs.includes("pub fn new"), one.defs.join(", "));
});

test("extract finds typescript defs and import specifiers (positive control)", () => {
  const { defs, imports } = extract("web/app.ts", TREE["web/app.ts"]);
  assert.ok(defs.includes("export function render") && defs.includes("export class App"), defs.join(", "));
  assert.deepEqual(imports.sort(), ["./util", "node:os"]);
  const util = extract("web/util.ts", TREE["web/util.ts"]);
  assert.deepEqual(util.defs, ["export const helper", "export interface Cfg", "export type Id"]);
  assert.equal(extract("docs/README.md", "# nothing"), null);
});

test("the map lists defs and imports per file, most-imported first; non-source and empty files stay out (negative control)", () => {
  const root = plant(TREE);
  try {
    run(root);
    const { m16, index } = outputs(root);
    assert.ok(m16.includes("crates/alpha/src/lib.rs:"), m16);
    assert.ok(m16.includes("pub struct Alpha"), m16);
    assert.ok(m16.includes("uses: crate::one::Alpha"), m16);
    // util.ts is imported by app.ts, app.ts by nobody: the edge order puts the imported file first.
    assert.ok(m16.indexOf("web/util.ts:") < m16.indexOf("web/app.ts:"), m16);
    // negative: not in the map at all
    assert.ok(!m16.includes("empty.rs"), m16);
    assert.ok(!m16.includes("README.md") && !m16.includes("Cargo.toml"), m16);
    const idx = JSON.parse(index);
    assert.ok(idx.files["crates/alpha/src/empty.rs"], "empty.rs is still stat'ed in the index");
    assert.equal(idx.files["docs/README.md"], undefined);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

// The block a file gets in a map: its "path:" header plus the indented lines under it.
const blockOf = (map, f) => {
  const lines = map.split("\n");
  const start = lines.indexOf(`${f}:`);
  if (start < 0) return null;
  let end = start + 1;
  while (end < lines.length && lines[end].startsWith("  ")) end++;
  return lines.slice(start, end);
};

const blocksIn = (map) => {
  const out = new Map();
  let cur = null;
  for (const line of map.split("\n")) {
    const h = /^(\S+):$/.exec(line);
    if (h && h[1].includes("/")) {
      cur = [];
      out.set(h[1], cur);
    } else if (cur) cur.push(line);
  }
  return out;
};

test("mod_lists_collapse_to_one_line", () => {
  const mods = Array.from({ length: 40 }, (_, i) => `pub mod m${String(i).padStart(2, "0")};`).join("\n");
  const root = plant({
    "crates/z/Cargo.toml": '[package]\nname = "z"\n',
    "crates/z/src/lib.rs": `${mods}\npub use m00::Root;\n/// Builds it.\npub fn build() {}\n`,
    "crates/z/src/m00.rs": "/// The root.\npub struct Root;\n",
  });
  try {
    run(root);
    const block = blockOf(outputs(root).m16, "crates/z/src/lib.rs");
    assert.ok(block, "lib.rs is in the map");
    assert.equal(block.filter((l) => /^  (pub )?mod \w+$/.test(l)).length, 0, "mod defs are not emitted line by line");
    const modsLine = block.filter((l) => l.startsWith("  mods: "));
    assert.equal(modsLine.length, 1, `one collapsed mods line: ${block.join("\n")}`);
    assert.match(modsLine[0], /m00, m01/);
    assert.match(modsLine[0], /\+\d+ more/, "the capped join says how many mods it dropped");
    assert.ok(modsLine[0].length < 100, modsLine[0]);
    assert.ok(block.some((l) => l === "  pub fn build — Builds it."), block.join("\n"));
    assert.ok(block.some((l) => l.startsWith("  reexports: ") && l.includes("m00::Root")), block.join("\n"));
    assert.ok(block.length <= 12, `${block.length} lines: ${block.join("\n")}`);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("a_4k_map_names_at_least_40_files", () => {
  const tree = { "crates/q/Cargo.toml": '[package]\nname = "q"\n' };
  // 30 defs per file used to blow the whole budget on ~20 files; capped blocks must fit 40+.
  for (let i = 0; i < 60; i++) {
    tree[`crates/q/src/f${String(i).padStart(2, "0")}.rs`] = `/// The one shown def.\npub fn f${i}_doc() {}\n` + Array.from({ length: 30 }, (_, j) => `pub fn f${i}_${j}() {}`).join("\n") + "\n";
  }
  const root = plant(tree);
  try {
    run(root);
    const { m4 } = outputs(root);
    assert.ok(blocksIn(m4).size >= 40, `4k map shows ${blocksIn(m4).size} files`);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("no_file_dominates_the_budget", () => {
  const tree = { "crates/big/Cargo.toml": '[package]\nname = "big"\n' };
  tree["crates/big/src/lib.rs"] = [
    Array.from({ length: 300 }, (_, i) => `pub mod m${i};`).join("\n"),
    Array.from({ length: 20 }, (_, i) => `/// Doc ${i}.\npub fn big_${i}() {}`).join("\n"),
    Array.from({ length: 60 }, (_, i) => `pub fn undoc_${i}() {}`).join("\n"),
    Array.from({ length: 30 }, (_, i) => `use dep${i}::Thing${i};`).join("\n"),
    "",
  ].join("\n");
  for (let i = 0; i < 30; i++) tree[`crates/big/src/f${i}.rs`] = `use crate::lib;\npub fn f${i}() {}\n`;
  const root = plant(tree);
  try {
    run(root);
    for (const m of Object.values(outputs(root)).filter((v) => typeof v === "string" && v.startsWith("# repomap"))) {
      for (const [f, lines] of blocksIn(m)) assert.ok(lines.length <= 12, `${f} gets ${lines.length} lines`);
    }
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("rank_follows_symbol_use", () => {
  // w.rs's Widget is named by u1..u3 through the lib's re-export (no module edge to w.rs); z.rs has two direct
  // module importers. Module-edge-only rank puts z first; counting who names the symbol puts w first.
  const root = plant({
    "crates/g/Cargo.toml": '[package]\nname = "g"\n',
    "crates/g/src/lib.rs": "pub mod w;\npub mod z;\npub use w::Widget;\n",
    "crates/g/src/w.rs": "/// A widget.\npub struct Widget;\n",
    "crates/g/src/z.rs": "/// A zed.\npub struct Zed;\npub struct Zed2;\n",
    "crates/g/src/u1.rs": "use crate::Widget;\npub fn u1() {}\n",
    "crates/g/src/u2.rs": "use crate::Widget;\npub fn u2() {}\n",
    "crates/g/src/u3.rs": "use crate::Widget;\npub fn u3() {}\n",
    "crates/g/src/u4.rs": "use crate::z::Zed;\npub fn u4() {}\n",
    "crates/g/src/u5.rs": "use crate::z::Zed;\npub fn u5() {}\n",
  });
  try {
    run(root);
    const { m16 } = outputs(root);
    assert.ok(m16.includes("crates/g/src/w.rs:") && m16.includes("crates/g/src/z.rs:"), m16);
    assert.ok(m16.indexOf("crates/g/src/w.rs:") < m16.indexOf("crates/g/src/z.rs:"), "the file whose symbol is named more ranks first");
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("doc_first_lines_annotate_defs", () => {
  const root = plant({
    "crates/d/Cargo.toml": '[package]\nname = "d"\n',
    "crates/d/src/lib.rs": ["/// Does the root thing.", "pub fn root() {}", "pub fn bare() {}", `/// ${"x".repeat(120)}`, "pub fn long_doc() {}", ""].join("\n"),
    "web/t.ts": "/** A TS block doc. */\nexport function tsdoc() { return 1; }\nexport function tsbare() { return 2; }\n",
  });
  try {
    run(root);
    const { m16 } = outputs(root);
    const block = blockOf(m16, "crates/d/src/lib.rs");
    assert.ok(block.includes("  pub fn root — Does the root thing."), block.join("\n"));
    assert.ok(!block.some((l) => l.includes("pub fn bare")), `an undoc'd def is not emitted: ${block.join("\n")}`);
    assert.ok(!block.some((l) => l.includes("pub fn long_doc")), `a doc that pushes the line past 100 chars drops the def: ${block.join("\n")}`);
    const ts = blockOf(m16, "web/t.ts");
    assert.ok(ts.includes("  export function tsdoc — A TS block doc."), ts.join("\n"));
    assert.ok(!ts.some((l) => l.includes("tsbare")), ts.join("\n"));
    assert.ok(m16.split("\n").slice(1).every((l) => l.length < 100)); // every emitted line after the header
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("still_byte_deterministic", () => {
  const tree = {
    "crates/d/Cargo.toml": '[package]\nname = "d"\n',
    "crates/d/src/lib.rs": "pub mod a;\npub use a::Thing;\n/// The root.\npub fn make() {}\n",
    "crates/d/src/a.rs": "/// A thing.\npub struct Thing;\n",
    "web/x.ts": 'import { Thing } from "./y";\nexport { Thing } from "./y";\nexport function useIt() { return Thing; }\n',
    "web/y.ts": "/** A thing. */\nexport class Thing {}\n",
  };
  const root = plant(tree);
  try {
    run(root);
    const first = outputs(root);
    run(root);
    assert.deepEqual(outputs(root), first);
    run(root, { update: true });
    assert.deepEqual(outputs(root), first);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("map_is_byte_deterministic", () => {
  const root = plant(TREE);
  try {
    run(root);
    const first = outputs(root);
    run(root); // a second cold run on the same tree
    const second = outputs(root);
    assert.deepEqual(second, first);
    run(root, { update: true }); // an --update run lands on the same bytes
    assert.deepEqual(outputs(root), first);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("budget_caps_hold", () => {
  const big = { "crates/beta/Cargo.toml": '[package]\nname = "beta"\n', "crates/beta/src/uni.rs": "/// Ünï.\npub fn ünïcode_name(x: i32) -> i32 { x }\npub fn fünf() {}\n" };
  for (let i = 0; i < 80; i++) {
    // one doc'd def per file so each earns a two-line block; the rest stay undoc'd and off the map
    big[`crates/beta/src/f${String(i).padStart(2, "0")}.rs`] = `/// Def zero.\npub fn f${i}_0() {}\n` + Array.from({ length: 7 }, (_, j) => `pub fn f${i}_${j + 1}(x: i32) -> i32 { x + ${j} }`).join("\n") + "\n";
  }
  const root = plant(big);
  try {
    const { sizes } = run(root);
    const dir = path.join(root, ".sequence");
    for (const [name, cap] of Object.entries(BUDGETS)) {
      const bytes = fs.statSync(path.join(dir, `map-${name}.md`)).size;
      assert.ok(bytes <= cap * 4, `map-${name}.md is ${bytes} B over the ${cap}-token cap ${cap * 4} B`);
      assert.equal(sizes[name], bytes);
    }
    // the 1k map truncates and says so, and every file it lists also appears in the wider budgets
    const { m1, m4, m16 } = outputs(root);
    assert.match(m1, /omitted: \d+ files/);
    const filesIn = (t) => new Set([...t.matchAll(/^(\S+):$/gm)].map((m) => m[1]));
    for (const f of filesIn(m1)) assert.ok(filesIn(m4).has(f), `${f} in 1k but not 4k`);
    for (const f of filesIn(m4)) assert.ok(filesIn(m16).has(f), `${f} in 4k but not 16k`);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("an_edit_shows_after_update", () => {
  const root = plant(TREE);
  try {
    run(root);
    const edited = TREE["crates/alpha/src/one.rs"] + "\n/// Added later.\npub fn added_fn() -> i32 { 7 }\n"; // only doc'd defs render
    fs.writeFileSync(path.join(root, "crates/alpha/src/one.rs"), edited);
    const { reparsed } = run(root, { update: true });
    assert.deepEqual(reparsed, ["crates/alpha/src/one.rs"]);
    const { m16, index } = outputs(root);
    assert.ok(m16.includes("pub fn added_fn"), m16);
    const idx = JSON.parse(index);
    assert.ok(idx.files["crates/alpha/src/one.rs"].defs.includes("pub fn added_fn"));
    // a stale row leaves the index and the map when its file is deleted (negative control)
    fs.rmSync(path.join(root, "web/app.ts"));
    run(root, { update: true });
    const after = outputs(root);
    assert.ok(!after.m16.includes("web/app.ts"), after.m16);
    assert.equal(JSON.parse(after.index).files["web/app.ts"], undefined);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});

test("unchanged_files_are_not_reparsed", () => {
  const root = plant(TREE);
  try {
    const cold = run(root);
    assert.equal(cold.reparsed.length, 5, "cold run parses every source file");
    const warm = run(root, { update: true });
    assert.deepEqual(warm.reparsed, [], "nothing changed: --update reparses nothing");
    // a rewrite with identical content updates the stat but still does not reparse (negative control)
    fs.writeFileSync(path.join(root, "web/util.ts"), TREE["web/util.ts"]);
    const same = run(root, { update: true });
    assert.deepEqual(same.reparsed, [], "same bytes, same defs: stat moved, hash did not");
    const { m16 } = outputs(root);
    assert.ok(m16.includes("web/util.ts:"), "the file is still in the map");
    // positive control: the flag is not a constant — one real edit reparses exactly that file
    fs.appendFileSync(path.join(root, "web/util.ts"), "export function added() {}\n");
    const one = run(root, { update: true });
    assert.deepEqual(one.reparsed, ["web/util.ts"]);
  } finally {
    fs.rmSync(root, { recursive: true, force: true });
  }
});
