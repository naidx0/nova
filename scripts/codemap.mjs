// The codemap: docs/CODEMAP.md says in one line what each crate, module, UI file and script owns. The list of what exists comes from
// the tree (git's tracked and not-ignored files), the purposes are written by hand and kept across runs.
//
//   node scripts/codemap.mjs            report units missing from docs/CODEMAP.md, rows naming nothing, and purposes still "TODO"
//   node scripts/codemap.mjs --list     print the units the tree has, one path per line
//   node scripts/codemap.mjs --update   rewrite docs/CODEMAP.md: new units get the purpose "TODO: say what it owns", rows for units
//                                       that no longer exist are dropped, every written purpose is kept
//
// Exit 1 when the report is not empty (scripts/codemap.test.mjs runs the same check on the real tree and on planted trees).
// A unit is: a top-level folder; a Rust crate (crates/*/Cargo.toml); a module of a crate (a .rs file or a
// folder directly under its src, without lib.rs, main.rs, mod.rs, tests.rs and build.rs; `x.rs` beside `x/` is one unit); a file or a
// folder directly under scripts, without *.test.mjs (a test is named after the script it tests).
import fs from "node:fs";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

export const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
export const CODEMAP = "docs/CODEMAP.md";
export const TODO = "TODO: say what it owns";

const SKIP_DIRS = new Set([".git", "node_modules", "target", "dist"]);
const SKIPPED_MODULES = new Set(["lib.rs", "main.rs", "mod.rs", "tests.rs", "build.rs"]);

/** Every file of the tree, repo-relative with forward slashes: tracked plus untracked and not ignored (a new file counts before it is committed). */
export function listFiles(root = ROOT) {
  const r = spawnSync("git", ["-C", root, "ls-files", "-co", "--exclude-standard", "-z"], { encoding: "utf8", maxBuffer: 64 * 1024 * 1024, windowsHide: true });
  if (r.status === 0 && r.stdout) return r.stdout.split("\0").filter((f) => f && fs.existsSync(path.join(root, f))).map((f) => f.replaceAll("\\", "/"));
  const out = [];
  const walk = (dir, rel) => {
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      if (SKIP_DIRS.has(e.name)) continue;
      if (e.isDirectory()) walk(path.join(dir, e.name), rel + e.name + "/");
      else out.push(rel + e.name);
    }
  };
  walk(root, "");
  return out;
}

/** The units a list of files has: [{ path, area }], in a stable order. Folders end in "/". Pure, so a planted tree can be checked. */
export function unitsFromFiles(files) {
  const all = new Set(files);
  const units = new Map();
  const add = (p, area) => { if (!units.has(p)) units.set(p, { path: p, area }); };
  const crates = [...all].filter((f) => /^crates\/[^/]+\/Cargo\.toml$/.test(f)).map((f) => f.slice(0, -"Cargo.toml".length - 1));
  for (const f of all) if (f.includes("/")) add(f.split("/")[0] + "/", "Top-level folders");
  for (const c of crates) add(c + "/", "Rust crates");
  for (const c of crates) {
    const src = `${c}/src/`;
    for (const f of all) {
      if (!f.startsWith(src)) continue;
      const rest = f.slice(src.length);
      const [first, ...more] = rest.split("/");
      if (more.length) {
        if (!all.has(`${src}${first}.rs`)) add(`${src}${first}/`, `${c}/src`);
      } else if (first.endsWith(".rs") && !SKIPPED_MODULES.has(first)) add(f, `${c}/src`);
    }
  }
  for (const f of all) {
    let m;
    if ((m = /^scripts\/([^/]+)(\/|$)/.exec(f))) {
      if (m[2] === "/") add(`scripts/${m[1]}/`, "scripts");
      else if (!m[1].endsWith(".test.mjs")) add(f, "scripts");
    }
  }
  return [...units.values()].sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
}

const ROW = /^\|\s*`([^`]+)`\s*\|\s*(.*?)\s*\|\s*$/;

/** The rows of a CODEMAP.md text: [{ path, purpose }]. */
export function parseCodemap(text) {
  const rows = [];
  for (const line of text.split(/\r?\n/)) {
    const m = ROW.exec(line);
    if (m) rows.push({ path: m[1], purpose: m[2] });
  }
  return rows;
}

/** What is wrong between the tree's units and a CODEMAP.md text; an empty list is a codemap that matches the tree. */
export function problems(units, text) {
  const rows = parseCodemap(text);
  const out = [];
  const have = new Map();
  for (const r of rows) {
    if (have.has(r.path)) out.push(`${r.path}: listed twice`);
    have.set(r.path, r.purpose);
  }
  const want = new Set(units.map((u) => u.path));
  for (const u of units) {
    if (!have.has(u.path)) out.push(`${u.path}: exists in the tree, missing from ${CODEMAP}`);
    else if (!have.get(u.path) || have.get(u.path).startsWith("TODO")) out.push(`${u.path}: has no purpose written`);
  }
  for (const r of rows) if (!want.has(r.path)) out.push(`${r.path}: listed in ${CODEMAP}, not in the tree`);
  return out;
}

const HEADER = `# Codemap

One line per crate, module and script: what it owns, so a reader can find where a thing lives without opening the tree. The list of what exists is generated from the tree and checked by \`scripts/codemap.test.mjs\`; the purposes are written by hand. For the shape and the rules behind it, read \`docs/ARCHITECTURE.md\`; for the contract between the layers, \`docs/CORE-API.md\`. For what is inside the files — defs and imports per file, most-imported first — \`.sequence/map.md\` is the generated symbol map; \`node scripts/repomap.mjs\` refreshes it.

Keeping it true: \`node scripts/codemap.mjs\` reports what is missing or stale, \`node scripts/codemap.mjs --update\` adds new rows with the purpose "TODO" and drops rows for things that are gone (written purposes are kept), then replace each TODO with a line. A test fails while a crate, module or script is missing here, a row names nothing, or a purpose is still TODO. A file named \`x.test.mjs\` tests \`x.mjs\` and has no row of its own; a Rust file \`x.rs\` beside a folder \`x/\` is one module.
`;

const AREA_TITLES = { "Top-level folders": "## Top-level folders", "Rust crates": "## Rust crates", scripts: "## scripts" };

/** The CODEMAP.md text for these units, with the purposes written so far (a Map from path to purpose). */
export function render(units, purposes = new Map()) {
  const areas = [];
  for (const u of units) if (!areas.includes(u.area)) areas.push(u.area);
  const rank = (a) => (a === "Top-level folders" ? 0 : a === "Rust crates" ? 1 : a.endsWith("/src") ? 2 : 3);
  areas.sort((a, b) => rank(a) - rank(b) || (a < b ? -1 : 1));
  let out = HEADER;
  for (const a of areas) {
    out += `\n${AREA_TITLES[a] ?? `## ${a}: modules`}\n\n| Path | Owns |\n|---|---|\n`;
    for (const u of units.filter((x) => x.area === a)) out += `| \`${u.path}\` | ${(purposes.get(u.path) || TODO).replaceAll("|", "/")} |\n`;
  }
  return out;
}

function main(argv) {
  const files = listFiles();
  const units = unitsFromFiles(files);
  const file = path.join(ROOT, CODEMAP);
  const text = fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "";
  if (argv.includes("--list")) { for (const u of units) console.log(u.path); return 0; }
  if (argv.includes("--update")) {
    const purposes = new Map(parseCodemap(text).filter((r) => r.purpose && !r.purpose.startsWith("TODO")).map((r) => [r.path, r.purpose]));
    const next = render(units, purposes);
    const eol = text.includes("\r\n") ? "\r\n" : "\n";
    fs.writeFileSync(file, Buffer.from(next.replaceAll("\n", eol), "utf8"));
    const left = problems(units, next);
    console.log(`${CODEMAP} written: ${units.length} units, ${left.length} still to write`);
    for (const p of left) console.log("  " + p);
    return 0;
  }
  const list = problems(units, text);
  for (const p of list) console.log(p);
  console.log(list.length ? `${list.length} problem(s); run: node scripts/codemap.mjs --update` : `${CODEMAP} matches the tree: ${units.length} units`);
  return list.length ? 1 : 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) process.exit(main(process.argv.slice(2)));
