// The repo map: .sequence/map.md orients an agent in one read — defs (with their doc first lines), mods and
// imports per file, the files the most other files reference first, cut to 1k/4k/16k token budgets (a token
// is bytes/4, like context::estimate_tokens). .sequence/map-index.json keeps a per-file stat and hash so
// --update reparses only files that changed.
//
//   node scripts/repomap.mjs            rescan everything and write .sequence/{map,map-1k,map-4k,map-16k}.md + map-index.json
//   node scripts/repomap.mjs --update   reparse only files whose stat or hash moved, rewrite the same outputs
//   node scripts/repomap.mjs --root D   map another tree (used by scripts/repomap.test.mjs)
//
// The extractor is regexes over Rust and TypeScript/JavaScript (tree-sitter wasm needs npm packages this repo
// does not carry); edges are import lines resolved to repo files, unresolved means external and is never
// guessed. A file's rank counts every file that reaches it: a resolved import edge or an import that names
// one of its symbols. Per file the map emits one collapsed `mods:` line for its mod declarations, one
// `reexports:` line for pub use / export-from lines, def lines carrying their doc first line, and one `uses:`
// line — every line under 100 chars and never more than 12 lines per file, so a mod-heavy lib.rs cannot eat
// the budget. map.md is the 4k cut; map-1k.md and map-16k.md are the tighter and the wider cut.
import fs from "node:fs";
import path from "node:path";
import crypto from "node:crypto";
import { fileURLToPath } from "node:url";
import { listFiles } from "./codemap.mjs";

export const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export const OUT_DIR = ".sequence";
export const EXTRACTOR = "repomap-regex-2";
export const BUDGETS = { "1k": 1024, "4k": 4096, "16k": 16384 }; // tokens; 1 token is estimated as 4 bytes
const TS_EXTS = new Set([".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs"]);
const LINE_MAX = 100; // every emitted line stays under 100 chars, doc annotation included
const BLOCK_MAX = 12; // header plus content lines: no file may dominate the budget
const DEF_MAX = 3; // doc'd def lines per file: 2 shown plus "+N more" — breadth over depth buys file coverage

// Words that can appear in a use/import clause but are never symbols another file defines.
const STOP_WORDS = new Set(["as", "crate", "default", "export", "from", "import", "pub", "self", "super", "type", "use"]);

/** The identifiers a raw use/import clause names, into a set; the ranking signal alongside resolved edges. */
const specNames = (text, into) => {
  for (const m of text.matchAll(/[A-Za-z_$][\w$]*/g)) if (!STOP_WORDS.has(m[0])) into.add(m[0]);
};

const ext = (f) => {
  const dot = f.lastIndexOf(".");
  return dot > f.lastIndexOf("/") ? f.slice(dot) : "";
};

/** The defs, imports and mod declarations of one source file, in source order; null for a non-source file. */
export function extract(file, text) {
  const e = ext(file);
  if (e === ".rs") return extractRust(text);
  if (TS_EXTS.has(e)) return extractTs(text);
  return null;
}

const RUST_ITEMS = [
  [/^\s*(pub(?:\s*\([^)]*\))?)?\s*(?:(?:async|const|unsafe|extern\s+"[^"]*")\s+)*fn\s+(\w+)/, (m) => `${m[1] ? "pub " : ""}fn ${m[2]}`],
  [/^\s*(pub(?:\s*\([^)]*\))?)?\s*(?:(?:unsafe|auto)\s+)*(struct|enum|trait|union|type|const|static)\s+(\w+)/, (m) => `${m[1] ? "pub " : ""}${m[2]} ${m[3]}`],
  [/^\s*(pub(?:\s*\([^)]*\))?)?\s*mod\s+(\w+)/, (m) => `${m[1] ? "pub " : ""}mod ${m[2]}`],
  [/^\s*(?:unsafe\s+)?impl(?:\s*<[^>]*>)?\s+([^\{;]+?)\s*(?:\{|$)/, (m) => `impl ${m[1].replace(/<[^>]*>/g, "").replace(/\s*where\s.*$/, "").replace(/\s+/g, " ").trim()}`],
  [/^\s*macro_rules!\s+(\w+)/, (m) => `macro_rules! ${m[1]}`],
];
const RUST_USE = /^\s*(?:pub(?:\s*\([^)]*\))?\s+)?use\s+([^;]+);/;
const RUST_USE_OPEN = /^\s*(?:pub(?:\s*\([^)]*\))?\s+)?use\s+/;
const RUST_USE_PUB = /^\s*pub(?:\s*\([^)]*\))?\s+use/;
const RUST_MOD = /^\s*(?:pub(?:\s*\([^)]*\))?\s+)?mod\s+(\w+)\s*;/;
const RUST_DOC = /^\s*\/\/\/\s?(.*)$/;
const RUST_CFG_TEST = /^\s*#\s*\[\s*cfg\s*\([^)]*\btest\b/;
const RUST_ATTR = /^\s*#\s*\[/;

function extractRust(text) {
  const defs = [];
  const docs = {};
  const imports = new Set();
  const reexports = new Set();
  const names = new Set();
  const mods = new Set();
  let useBuf = "", usePub = false;
  let pendingDoc = null;
  // Brace-depth skip for `#[cfg(test)] mod t { ... }`: test-only defs and `use super::*` are map noise.
  let depth = 0, testRegion = null, testAttr = false, braceWait = false;
  const braces = (line) => (line.match(/{/g) ?? []).length - (line.match(/}/g) ?? []).length;
  const pushUse = (raw, isPub) => {
    specNames(raw, names);
    (isPub ? reexports : imports).add(raw.replace(/\s+/g, "").replace(/,(\s*\})/g, "$1").replace(/;$/, ""));
  };
  for (const line of text.split("\n")) {
    const d = braces(line);
    if (useBuf) {
      useBuf += " " + line.trim(); // a use spanning lines: gather until the ";"
      if (line.includes(";")) {
        pushUse(useBuf, usePub);
        useBuf = "";
      }
      depth += d;
      continue;
    }
    if (testRegion !== null) {
      depth += d;
      if (depth <= testRegion) testRegion = null;
      continue;
    }
    if (braceWait) { // a cfg(test) `mod t` line without `{` or `;`: `{` opens the region, `;` ends it
      braceWait = false;
      if (line.includes("{")) {
        testRegion = depth;
        depth += d;
      }
      continue;
    }
    if (RUST_CFG_TEST.test(line)) {
      testAttr = true;
      depth += d;
      continue;
    }
    if (testAttr) {
      if (/^\s*[#/]|^\s*$/.test(line)) { // more attributes and doc lines keep the flag
        depth += d;
        continue;
      }
      testAttr = false;
      pendingDoc = null; // a doc above a skipped item must not slide onto the next def
      const mm = /^\s*(?:pub\s+)?mod\s+\w+/.exec(line);
      if (mm) {
        if (d > 0) testRegion = depth; // `mod t {` opens the skipped region on this line
        else if (!line.includes("{") && !line.includes(";")) braceWait = true; // `mod t` alone: `{` or `;` follows
        depth += d;
        continue;
      }
      depth += d;
      continue; // a cfg(test) item that is not a module: skip the one line
    }
    const doc = RUST_DOC.exec(line);
    if (doc) {
      if (pendingDoc === null) pendingDoc = doc[1].trimEnd(); // first line of the doc block is the one kept
      depth += d;
      continue;
    }
    if (RUST_ATTR.test(line)) { // an attribute keeps a pending doc comment for the item under it
      depth += d;
      continue;
    }
    const u = RUST_USE.exec(line);
    if (u) {
      pushUse(u[1], RUST_USE_PUB.test(line));
      pendingDoc = null;
      depth += d;
      continue;
    }
    if (RUST_USE_OPEN.test(line)) {
      useBuf = line.slice(line.indexOf("use") + 3).trim();
      usePub = RUST_USE_PUB.test(line);
      pendingDoc = null;
      depth += d;
      continue;
    }
    const decl = RUST_MOD.exec(line);
    if (decl) mods.add(decl[1]);
    for (const [re, fmt] of RUST_ITEMS) {
      const m = re.exec(line);
      if (m) {
        const def = fmt(m);
        if (!defs.includes(def)) {
          defs.push(def);
          if (pendingDoc) docs[def] = pendingDoc;
        }
        break;
      }
    }
    pendingDoc = null;
    depth += d;
  }
  return { defs, docs, imports: [...imports].sort(), reexports: [...reexports].sort(), names: [...names].sort(), mods: [...mods].sort() };
}

const TS_ITEMS = [
  [/^\s*(export\s+)?(?:declare\s+)?(?:async\s+)?function\s*\*?\s*(\w+)/, (m) => `${m[1] || ""}function ${m[2]}`],
  [/^\s*(export\s+)?(?:declare\s+)?(?:abstract\s+)?class\s+(\w+)/, (m) => `${m[1] || ""}class ${m[2]}`],
  [/^\s*(export\s+)?(?:declare\s+)?(const|let|var)\s+(\w+)/, (m) => `${m[1] || ""}${m[2]} ${m[3]}`],
  [/^\s*(export\s+)?(?:declare\s+)?(interface|type|enum|namespace|module)\s+(\w+)/, (m) => `${m[1] || ""}${m[2]} ${m[3]}`],
  [/^\s*export\s+default\b/, () => "export default"],
];
const TS_IMPORT = /^\s*import\s+([^'"]*?)\s*(?:from\s*)?["']([^"']+)["']/;
const TS_REEXPORT = /^\s*export\s+(?:\*|\{[^}]*\})\s+from\s*["']([^"']+)["']/;
const TS_REEXPORT_CLAUSE = /^\s*export\s+(.*?)\s+from\s*["']/;
const TS_BARE_EXPORT = /^\s*export\s*\{([^}]*)\}\s*;?\s*$/;
const TS_CALL = /\b(?:require|import)\(\s*["']([^"']+)["']\s*\)/g;
const TS_DOC = /^\s*\/\/\/\s?(.*)$/;
const TS_DOC_OPEN = /^\s*\/\*\*/;

/** The source names a TS clause references: `{A, B as C}` -> A,B; `D, {A}` -> D,A; `* as ns` -> ns. */
function tsClauseNames(clause) {
  const out = [];
  const braced = /\{([^}]*)\}/.exec(clause);
  if (braced) {
    const before = /^[A-Za-z_$][\w$]*/.exec(clause.slice(0, braced.index).trim().replace(/,$/, "").replace(/^(?:type|typeof)\s+/, ""));
    if (before) out.push(before[0]);
    for (const part of braced[1].split(",")) {
      const w = /^[A-Za-z_$][\w$]*/.exec(part.trim().replace(/^(?:type|typeof)\s+/, ""));
      if (w) out.push(w[0]);
    }
    return out;
  }
  const star = /\*\s*as\s+([\w$]+)/.exec(clause);
  if (star) return [star[1]];
  const d = /[A-Za-z_$][\w$]*/.exec(clause.replace(/^(?:type|typeof)\s+/, ""));
  return d ? [d[0]] : [];
}

function extractTs(text) {
  const defs = [];
  const docs = {};
  const imports = new Set();
  const reexports = new Set();
  const names = new Set();
  let pendingDoc = null, inDoc = false;
  for (const line of text.split("\n")) {
    if (inDoc) {
      const d = /^\s*\*\s*(\S.*?)\s*(?:\*\/\s*)?$/.exec(line);
      if (pendingDoc === null && d) pendingDoc = d[1].replace(/\*\/\s*$/, "").trimEnd();
      if (line.includes("*/")) inDoc = false;
      continue;
    }
    const docLine = TS_DOC.exec(line);
    if (docLine) {
      if (pendingDoc === null) pendingDoc = docLine[1].trimEnd();
      continue;
    }
    if (TS_DOC_OPEN.test(line)) {
      const inline = /\/\*\*\s*(\S.*?)\s*\*\//.exec(line);
      if (inline) pendingDoc = inline[1];
      else inDoc = true;
      continue;
    }
    if (/^\s*@/.test(line)) continue; // a decorator keeps a pending doc comment
    const reexport = TS_REEXPORT.exec(line);
    if (reexport) {
      reexports.add(reexport[1]);
      const clause = TS_REEXPORT_CLAUSE.exec(line);
      if (clause) for (const n of tsClauseNames(clause[1])) names.add(n);
      pendingDoc = null;
      continue;
    }
    const im = TS_IMPORT.exec(line);
    if (im) {
      imports.add(im[2]);
      for (const n of tsClauseNames(im[1])) names.add(n);
      pendingDoc = null;
      continue;
    }
    const bare = TS_BARE_EXPORT.exec(line); // `export { A, B }` re-lists names declared or imported here
    if (bare) {
      for (const n of tsClauseNames(`{${bare[1]}}`)) names.add(n);
      pendingDoc = null;
      continue;
    }
    for (const c of line.matchAll(TS_CALL)) imports.add(c[1]);
    for (const [re, fmt] of TS_ITEMS) {
      const m = re.exec(line);
      if (m) {
        const def = fmt(m);
        if (!defs.includes(def)) {
          defs.push(def);
          if (pendingDoc) docs[def] = pendingDoc;
        }
        break;
      }
    }
    pendingDoc = null;
  }
  return { defs, docs, imports: [...imports].sort(), reexports: [...reexports].sort(), names: [...names].sort(), mods: [] };
}

// Ranking edges: a `use`/`import`/`mod` is resolved to the one repo file it can only mean. An ambiguous or
// external path is no edge, never a guessed one.
const pick = (candidates, allFiles) => {
  const hits = candidates.filter((c) => allFiles.has(c));
  return hits.length === 1 ? hits[0] : null;
};

function rustSrcDir(file, allFiles) {
  let dir = path.posix.dirname(file);
  while (dir !== "." && dir !== "") {
    if (allFiles.has(`${dir}/Cargo.toml`)) return `${dir}/src`;
    dir = path.posix.dirname(dir);
  }
  return null;
}

/** Crate ident -> { srcDir, root } from each Cargo.toml's package (or lib) name, so `use seq_accounts::` resolves cross-crate. */
function crateMap(root, allFiles) {
  const crates = new Map();
  for (const f of [...allFiles].sort()) {
    if (!f.endsWith("Cargo.toml")) continue;
    let name = null;
    try {
      const toml = fs.readFileSync(path.join(root, f), "utf8");
      const section = (s) => new RegExp(`\\[${s}\\]([\\s\\S]*?)(?=\\n\\[|$)`).exec(toml);
      const named = (p) => p && /^\s*name\s*=\s*"([^"]+)"/m.exec(p[1])?.[1];
      name = named(section("lib")) ?? named(section("package"));
    } catch {
      continue;
    }
    if (!name) continue;
    const srcDir = `${path.posix.dirname(f) === "." ? "" : path.posix.dirname(f) + "/"}src`;
    const rootFile = pick([`${srcDir}/lib.rs`, `${srcDir}/main.rs`], allFiles);
    if (rootFile) crates.set(name.replaceAll("-", "_"), { srcDir, root: rootFile });
  }
  return crates;
}

// The dir a file's child modules live in: x.rs -> x/, mod.rs, crate roots and files outside src/ -> their own dir.
function rustChildBase(file, srcDir) {
  const dir = path.posix.dirname(file);
  const base = path.posix.basename(file);
  const rootLike = base === "mod.rs" || base === "lib.rs" || base === "main.rs" || !file.startsWith(srcDir + "/");
  return rootLike ? dir : `${dir}/${base.slice(0, -3)}`;
}

/** The file whose child modules live in dir: the crate root for srcDir, else dir.rs or dir/mod.rs. */
function ownerOfDir(dir, srcDir, allFiles) {
  if (dir === srcDir) return pick([`${srcDir}/lib.rs`, `${srcDir}/main.rs`], allFiles);
  return pick([`${dir}.rs`, `${dir}/mod.rs`], allFiles);
}

/** The file a rust path lands in: each segment is a module (x.rs or x/mod.rs), a super step, or an item inside the file resolved so far. */
function resolveRust(segments, startDir, startFile, srcDir, allFiles) {
  let dir = startDir;
  let owner = startFile;
  for (const seg of segments) {
    if (seg === "super") {
      if (dir === srcDir) return null;
      const parentDir = path.posix.dirname(dir);
      const hit = ownerOfDir(parentDir, srcDir, allFiles);
      if (!hit) return null;
      owner = hit;
      dir = parentDir;
      continue;
    }
    const hit = pick([`${dir}/${seg}.rs`, `${dir}/${seg}/mod.rs`], allFiles);
    if (hit) {
      owner = hit;
      dir = `${dir}/${seg}`;
    } else if (!owner) {
      return null;
    } else {
      return owner; // names an item, not a module: the edge goes to the file holding it
    }
  }
  return owner;
}

function rustEdge(file, spec, isMod, srcDir, crateRoot, allFiles, crates) {
  const childBase = rustChildBase(file, srcDir);
  const segs = spec.split("::").filter((s) => s && !s.startsWith("{") && s !== "self");
  if (isMod) return resolveRust(segs, childBase, file, srcDir, allFiles);
  if (segs[0] === "crate") return crateRoot ? resolveRust(segs.slice(1), srcDir, crateRoot, srcDir, allFiles) : null;
  const dep = crates.get(segs[0]); // a path leading with a crate name is that crate's lib
  if (dep) return resolveRust(segs.slice(1), dep.srcDir, dep.root, dep.srcDir, allFiles);
  return resolveRust(segs, childBase, file, srcDir, allFiles); // self, super and bare paths are relative to this file or external
}

/** The repo files this file pulls in (the ranking signal), from a stored index entry. */
export function edges(file, entry, allFiles, crates = new Map()) {
  const out = new Set();
  const specs = [...entry.imports, ...(entry.reexports ?? [])]; // a re-export pulls the file in like an import
  if (ext(file) === ".rs") {
    const srcDir = rustSrcDir(file, allFiles);
    if (!srcDir) return out;
    const crateRoot = pick([`${srcDir}/lib.rs`, `${srcDir}/main.rs`], allFiles);
    for (const m of entry.mods ?? []) {
      const t = rustEdge(file, m, true, srcDir, crateRoot, allFiles, crates);
      if (t && t !== file) out.add(t);
    }
    for (const spec of specs) {
      const t = rustEdge(file, spec, false, srcDir, crateRoot, allFiles, crates);
      if (t && t !== file) out.add(t);
    }
  } else {
    for (const spec of specs) {
      if (!spec.startsWith(".")) continue;
      const base = path.posix.normalize(path.posix.join(path.posix.dirname(file), spec));
      const tries = [base, ...[...TS_EXTS].map((e) => base + e), ...[...TS_EXTS].map((e) => `${base}/index${e}`)];
      const t = tries.find((c) => allFiles.has(c));
      if (t && t !== file) out.add(t);
    }
  }
  return out;
}

/** The source files under root, each with stat, hash and extracted defs. prevIndex lets --update reuse clean files. */
export function scan(root, prevIndex = null) {
  const allFiles = new Set(listFiles(root));
  const source = [...allFiles].filter((f) => ext(f) === ".rs" || TS_EXTS.has(ext(f))).sort();
  const prev = prevIndex && prevIndex.extractor === EXTRACTOR ? prevIndex.files ?? {} : {};
  const files = new Map();
  const reparsed = [];
  for (const f of source) {
    const st = fs.statSync(path.join(root, f));
    const mtime = Math.round(st.mtimeMs);
    const old = prev[f];
    if (old && old.size === st.size && old.mtime_ms === mtime) {
      files.set(f, old);
      continue;
    }
    const buf = fs.readFileSync(path.join(root, f));
    const sha1 = crypto.createHash("sha1").update(buf).digest("hex");
    if (old && old.sha1 === sha1) {
      files.set(f, { ...old, size: st.size, mtime_ms: mtime });
      continue;
    }
    const { defs, docs, imports, reexports, names, mods } = extract(f, buf.toString("utf8"));
    files.set(f, { size: st.size, mtime_ms: mtime, sha1, defs, docs, imports, reexports, names, mods });
    reparsed.push(f);
  }
  return { files, reparsed, allFiles };
}

/** The names a file's defs answer to: `pub fn f` -> f, `impl A for B` -> B, `export default` -> none.
 * Only what another file could name counts: pub items, mod declarations, macros and exports — a private
 * `const c` named by nobody's import must not earn rank. */
const defSymbols = (defs) => {
  const out = new Set();
  for (const d of defs) {
    if (d.startsWith("impl ")) {
      const tail = d.slice(5);
      const name = /(\w+)\s*$/.exec(tail.includes(" for ") ? tail.slice(tail.lastIndexOf(" for ") + 5) : tail)?.[1];
      if (name) out.add(name);
    } else if (d.startsWith("pub ") || d.startsWith("export ") || d.startsWith("mod ") || d.startsWith("macro_rules!")) {
      const name = /(\w+)\s*$/.exec(d)?.[1];
      if (name && name !== "default") out.add(name);
    }
  }
  return out;
};

/** Source paths ordered by how many other source files reach them — importing their module or naming one of their symbols. Ties by path. */
export function orderFiles(files, allFiles, crates = new Map()) {
  const owners = new Map(); // a symbol name -> the files that define it
  for (const [f, e] of files) {
    for (const s of defSymbols(e.defs)) {
      let set = owners.get(s);
      if (!set) owners.set(s, (set = new Set()));
      set.add(f);
    }
  }
  const inbound = new Map([...files.keys()].map((f) => [f, 0]));
  for (const [f, entry] of files) {
    const credit = edges(f, entry, allFiles, crates);
    for (const n of entry.names ?? []) for (const dst of owners.get(n) ?? []) credit.add(dst);
    credit.delete(f);
    for (const dst of credit) if (inbound.has(dst)) inbound.set(dst, inbound.get(dst) + 1);
  }
  return [...files.keys()].sort((a, b) => inbound.get(b) - inbound.get(a) || (a < b ? -1 : 1));
}

const MOD_DEF = /^(?:pub )?mod (\w+)$/;

/** `prefix` plus items comma-joined under LINE_MAX chars, ending in `+N more` when the rest does not fit. */
const joinCapped = (items, prefix) => {
  const parts = [];
  for (let i = 0; i < items.length; i++) {
    const joined = parts.concat(items[i]).join(", ");
    const tail = i + 1 < items.length ? `, +${items.length - i - 1} more` : "";
    if ((prefix + joined + tail).length >= LINE_MAX) break;
    parts.push(items[i]);
  }
  const left = items.length - parts.length;
  return prefix + parts.join(", ") + (left ? `${parts.length ? ", " : ""}+${left} more` : "");
};

/** The lines a file earns in the map, header first: collapsed mods, doc'd defs, reexports, uses — at most BLOCK_MAX. */
const blockLines = (f, e) => {
  const modNames = e.defs.filter((d) => MOD_DEF.test(d)).map((d) => MOD_DEF.exec(d)[1]);
  const auxLines = (modNames.length ? 1 : 0) + ((e.reexports ?? []).length ? 1 : 0) + (e.imports.length ? 1 : 0);
  const defCap = Math.min(BLOCK_MAX - 1 - auxLines, DEF_MAX);
  const renderable = [];
  for (const d of e.defs) {
    if (MOD_DEF.test(d)) continue; // mod declarations collapse into the mods line, never a def line
    const doc = e.docs?.[d];
    if (!doc) continue; // only definitions with a doc first line are emitted
    const line = `  ${d} — ${doc}`;
    if (line.length < LINE_MAX) renderable.push(line);
  }
  const defLines = renderable.length > defCap ? [...renderable.slice(0, defCap - 1), `  +${renderable.length - defCap + 1} more defs`] : renderable;
  const lines = [`${f}:`];
  if (modNames.length) lines.push(joinCapped(modNames, "  mods: "));
  lines.push(...defLines);
  if ((e.reexports ?? []).length) lines.push(joinCapped(e.reexports, "  reexports: "));
  if (e.imports.length) lines.push(joinCapped(e.imports, "  uses: "));
  return lines;
};

/** One map text at a byte budget: file blocks (at most BLOCK_MAX lines) in rank order, then an omitted trailer. */
export function renderMap(files, order, label, budgetBytes) {
  const blocks = new Map(); // a file with nothing to say — no mods, doc'd def, reexport or use — earns no header
  for (const f of order) {
    const lines = blockLines(f, files.get(f));
    if (lines.length > 1) blocks.set(f, lines);
  }
  const shown = [...blocks.keys()];
  let out = `# repomap ${label} | ${shown.length} files | defs with doc first lines and imports per file, most-referenced first | node scripts/repomap.mjs --update\n`;
  const TRAILER = 96; // room kept so a cut map always ends with its "omitted:" line
  let bytes = Buffer.byteLength(out);
  let used = shown.length;
  for (const [i, f] of shown.entries()) {
    const block = blocks.get(f).join("\n") + "\n";
    const blockBytes = Buffer.byteLength(block);
    if (bytes + blockBytes > budgetBytes - TRAILER) {
      used = i;
      break;
    }
    out += block;
    bytes += blockBytes;
  }
  const left = shown.length - used;
  if (left > 0) {
    const defs = shown.slice(used).reduce((n, f) => n + files.get(f).defs.length, 0);
    out += `omitted: ${left} files, ${defs} defs over budget\n`;
  }
  return out;
}

/** Scan (or update), rank, render and write .sequence/. Returns { reparsed, sizes, files } for callers and tests. */
export function run(root = ROOT, { update = false } = {}) {
  const outDir = path.join(root, OUT_DIR);
  const indexFile = path.join(outDir, "map-index.json");
  const prevIndex = update && fs.existsSync(indexFile) ? JSON.parse(fs.readFileSync(indexFile, "utf8")) : null;
  const { files, reparsed, allFiles } = scan(root, prevIndex);
  const order = orderFiles(files, allFiles, crateMap(root, allFiles));
  const index = { version: 1, extractor: EXTRACTOR, files: {} };
  for (const f of [...files.keys()].sort()) {
    const { size, mtime_ms, sha1, defs, docs, imports, reexports, names, mods } = files.get(f);
    index.files[f] = { size, mtime_ms, sha1, defs, docs, imports, reexports, names, mods };
  }
  fs.mkdirSync(outDir, { recursive: true });
  const sizes = {};
  let map4 = "";
  for (const [name, tokens] of Object.entries(BUDGETS)) {
    const text = renderMap(files, order, name, tokens * 4);
    fs.writeFileSync(path.join(outDir, `map-${name}.md`), text);
    sizes[name] = Buffer.byteLength(text);
    if (name === "4k") map4 = text;
  }
  fs.writeFileSync(path.join(outDir, "map.md"), map4);
  sizes.map = sizes["4k"];
  const indexText = JSON.stringify(index, null, 1) + "\n";
  fs.writeFileSync(indexFile, indexText);
  sizes.index = Buffer.byteLength(indexText);
  return { reparsed, sizes, files: files.size };
}

function main(argv) {
  const rootIdx = argv.indexOf("--root");
  const root = rootIdx >= 0 ? path.resolve(argv[rootIdx + 1]) : ROOT;
  const { reparsed, sizes, files } = run(root, { update: argv.includes("--update") });
  console.log(`${OUT_DIR}/ written for ${files} source files (reparsed ${reparsed.length})`);
  for (const name of Object.keys(BUDGETS)) console.log(`  map-${name}.md: ${sizes[name]} B (~${Math.ceil(sizes[name] / 4)} tok)`);
  console.log(`  map.md: ${sizes.map} B | map-index.json: ${sizes.index} B`);
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) process.exit(main(process.argv.slice(2)));
