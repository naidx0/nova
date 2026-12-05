// App code sorts through sequence_core::sort (by / by_key), one copy of the stable sort per element type. A direct
// `.sort_by(` or `.sort_by_key(` gives each closure its own copy of the whole sort: about 50 KB across the app when
// this was introduced, and the app sits near its size cap (scripts/check-footprint.mjs). Tests, and sorts of a sub-slice
// (`v[..n].sort_by`, `.iter()...` chains), are left alone.
import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const DIRS = ["native/scenes/src", "crates/core/src"];
const DIRECT = /(?<![\]\)\s])\.sort_by(?:_key)?\(/;
const isTest = (f) => /(^|\/)tests?(_[a-z_]+)?\.rs$|_tests\.rs$|\/tests\//.test(f) || f.endsWith("core/src/sort.rs");

export function scan(root) {
  const out = [];
  const walk = (d) => {
    for (const e of fs.readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, e.name);
      if (e.isDirectory()) walk(p);
      else if (e.name.endsWith(".rs")) {
        const rel = path.relative(root, p).split(path.sep).join("/");
        if (isTest(rel)) continue;
        fs.readFileSync(p, "utf8").split("\n").forEach((l, i) => { if (!/^\s*\/\//.test(l) && DIRECT.test(l)) out.push(`${rel}:${i + 1}`); });
      }
    }
  };
  for (const d of DIRS) if (fs.existsSync(path.join(root, d))) walk(path.join(root, d));
  return out;
}

test("app code sorts through sequence_core::sort, not a direct sort_by per closure", () => {
  assert.deepEqual(scan(ROOT), [], "use sequence_core::sort::by / by_key (crate::sort in core)");
});

test("a planted direct sort_by is found; the helper, a sub-slice sort and a test file are not", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "sort-sites-"));
  try {
    fs.mkdirSync(path.join(dir, "native/scenes/src/pages"), { recursive: true });
    fs.writeFileSync(path.join(dir, "native/scenes/src/pages/a.rs"), "fn f(v: &mut Vec<u8>) {\n    v.sort_by(|a, b| a.cmp(b));\n}\n");
    fs.writeFileSync(path.join(dir, "native/scenes/src/pages/b.rs"), "fn g(v: &mut Vec<u8>) {\n    nova_data::sequence_core::sort::by(v, &|a, b| a.cmp(b));\n    v[..2].sort_by_key(|x| *x);\n}\n");
    fs.writeFileSync(path.join(dir, "native/scenes/src/pages/c_tests.rs"), "fn t(mut v: Vec<u8>) { v.sort_by_key(|x| *x); }\n");
    assert.deepEqual(scan(dir), ["native/scenes/src/pages/a.rs:2"]);
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});
