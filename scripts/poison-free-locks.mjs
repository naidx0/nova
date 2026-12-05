// Locks a panic cannot poison: every crate under crates/ or native/ that depends on sequence-core takes `Mutex`,
// `RwLock` and `Condvar` from `sequence_core::sync` (`crate::sync` inside core's own src) instead of `std::sync`. This rewrites the
// imports and paths in place; crates/seq-guards/tests/poison_free_locks.rs then holds the tree to it. The API is std's,
// so no call changes.
//
//   node scripts/poison-free-locks.mjs           rewrite the tree, print each file changed; run `cargo fmt --all` after it
//   node scripts/poison-free-locks.mjs --check   print the files it would change, exit 1 if there are any
//
// A tree already rewritten is left as it is. `//` comments are not touched. The crate set is read from each Cargo.toml.
// The same rule as the guard: core, and each crate that names it under `[dependencies]`.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const EXEMPT = new Set(["crates/core/src/sync.rs"]);
const LOCK = /^(Mutex|RwLock|Condvar)(\s+as\s+\w+)?$/;

/** Crates under crates/ and native/ (repo-relative) whose Cargo.toml names sequence-core as its own package or under
 * a `dependencies` table (`[dependencies]`, `[target.'..'.dependencies]`), not `[dev-dependencies]`: only those can
 * name it in src. */
export function subjectCrates(root = ROOT) {
  return ["crates", "native"]
    .flatMap((d) => (fs.existsSync(path.join(root, d)) ? fs.readdirSync(path.join(root, d)).map((c) => `${d}/${c}`) : []))
    .filter((c) => {
      const toml = path.join(root, c, "Cargo.toml");
      if (!fs.existsSync(toml)) return false;
      let table = "";
      return fs
        .readFileSync(toml, "utf8")
        .split("\n")
        .map((l) => l.trim())
        .some((l) => {
          if (l.startsWith("[")) table = l;
          const product = table === "[dependencies]" || (table.startsWith("[target.") && table.endsWith(".dependencies]"));
          return l === 'name = "sequence-core"' || (product && /^sequence-core[ =.]/.test(l));
        });
    })
    .sort();
}

function rustFiles(dir, out = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    if (e.isDirectory()) {
      if (e.name !== "target" && e.name !== "fixtures") rustFiles(path.join(dir, e.name), out);
    } else if (e.name.endsWith(".rs")) out.push(path.join(dir, e.name));
  }
  return out;
}

/** Where a file takes its locks from: core's own src names its module, everything else the crate. */
export function home(rel) {
  return rel.startsWith("crates/core/src/") ? "crate::sync" : "sequence_core::sync";
}

/** A line's code and its trailing `//` comment; no comment when a quote comes before the `//` (a URL in a string). */
function split(line) {
  const i = line.indexOf("//");
  return i >= 0 && !line.slice(0, i).includes('"') ? [line.slice(0, i), line.slice(i)] : [line, ""];
}

/** The top-level items of a `{...}` group's inside: `Arc, atomic::{AtomicBool, Ordering}, Mutex`. */
function items(inside) {
  const out = [];
  let depth = 0;
  let cur = "";
  for (const c of inside) {
    if (c === "{") depth++;
    if (c === "}") depth--;
    if (c === "," && depth === 0) {
      out.push(cur);
      cur = "";
    } else cur += c;
  }
  out.push(cur);
  return out.map((s) => s.trim().replace(/\s+/g, " ")).filter(Boolean);
}

const useOf = (lead, base, names) =>
  `${lead}use ${base}::${names.length === 1 ? names[0] : `{${names.join(", ")}}`};`;

/** The file with std's locks moved to `home(rel)`: lock names leave each `use std::sync::{..}` group for a `use` line
 * of their own, then every remaining `std::sync::Mutex` or `std::sync::RwLock` path is renamed. */
export function rewrite(text, rel) {
  const to = home(rel);
  const groups = /^([ \t]*(?:pub(?:\([^)]*\))? )?)use std::sync::\{/gm;
  let out = "";
  let last = 0;
  for (let m; (m = groups.exec(text)); ) {
    const open = m.index + m[0].length - 1;
    let depth = 0;
    let close = open;
    for (; close < text.length; close++) {
      if (text[close] === "{") depth++;
      if (text[close] === "}" && --depth === 0) break;
    }
    if (text[close + 1] !== ";") continue;
    const all = items(text.slice(open + 1, close));
    const locks = all.filter((i) => LOCK.test(i));
    if (!locks.length) continue;
    const rest = all.filter((i) => !LOCK.test(i));
    const lines = rest.length ? [useOf(m[1], "std::sync", rest)] : [];
    lines.push(useOf(m[1], to, locks));
    out += text.slice(last, m.index) + lines.join("\n");
    last = close + 2;
    groups.lastIndex = last;
  }
  out += text.slice(last);
  return out
    .split("\n")
    .map((line) => {
      const [code, comment] = split(line);
      return code.replace(/(?<![\w:])(?:::)?std::sync::(Mutex|RwLock|Condvar)(?!\w)/g, `${to}::$1`) + comment;
    })
    .join("\n");
}

/** Repo-relative paths of the files the rewrite changes, each with its new text. */
export function plan(root = ROOT) {
  const out = [];
  for (const c of subjectCrates(root)) {
    for (const f of rustFiles(path.join(root, c))) {
      const rel = path.relative(root, f).replaceAll("\\", "/");
      if (EXEMPT.has(rel)) continue;
      const text = fs.readFileSync(f, "utf8");
      const next = rewrite(text, rel);
      if (next !== text) out.push({ rel, next });
    }
  }
  return out.sort((a, b) => a.rel.localeCompare(b.rel));
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const check = process.argv.includes("--check");
  const changes = plan();
  for (const { rel, next } of changes) {
    if (!check) fs.writeFileSync(path.join(ROOT, rel), next);
    console.log(rel);
  }
  console.log(`${changes.length} files ${check ? "to rewrite" : "rewritten; now run cargo fmt --all"}`);
  process.exit(check && changes.length ? 1 : 0);
}
