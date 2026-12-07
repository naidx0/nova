#!/usr/bin/env node
// Lint traps: what clippy and rustc's -D warnings fail in CI that a read of the diff can see, found in seconds with no
// cargo. Nobody runs clippy on the Mac, so each one cost a CI round trip (.claude/skills/pre-review/SKILL.md, section 7).
// Only lines the diff adds are reported: an old trap in a touched file is not this change's.
//   node scripts/lint-traps.mjs                 the working tree (uncommitted and untracked too) against origin/main
//   node scripts/lint-traps.mjs --push          the pre-push step (hk.pkl): each pushed commit against origin/main
//   node scripts/lint-traps.mjs --strict        exit 1 when anything is found (advisory, exit 0, without it)
//   --base <ref> compares with another ref, --head <ref> scans that commit instead of the working tree, --repo <dir>
//   runs in another checkout.
// Heuristic: it reads masked source (comments and strings blanked), not types. A finding clippy would not raise is
// silenced the way clippy is, with #[allow(...)] on the item or the statement.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { pushPlan } from "./push-refs.mjs";

const CFG_TEST = "#[cfg(test)]";
const SKIP = /^native\/vendor\//;

/** The source with comments, strings and char literals blanked to spaces (newlines kept), so offsets still match. */
export function mask(src) {
  const out = src.split("");
  const blank = (a, b) => { for (let i = a; i < b; i++) if (out[i] !== "\n") out[i] = " "; };
  let i = 0;
  const n = src.length;
  while (i < n) {
    const c = src[i];
    if (c === "/" && src[i + 1] === "/") { const e = src.indexOf("\n", i); const end = e < 0 ? n : e; blank(i, end); i = end; continue; }
    if (c === "/" && src[i + 1] === "*") {
      let d = 1, j = i + 2;
      while (j < n && d) { if (src[j] === "/" && src[j + 1] === "*") { d++; j += 2; } else if (src[j] === "*" && src[j + 1] === "/") { d--; j += 2; } else j++; }
      blank(i, j); i = j; continue;
    }
    const raw = /^b?r(#*)"/.exec(src.slice(i, i + 40));
    if (raw && !/\w/.test(src[i - 1] ?? "")) {
      const close = '"' + raw[1];
      const e = src.indexOf(close, i + raw[0].length);
      const end = e < 0 ? n : e + close.length;
      blank(i, end); i = end; continue;
    }
    if (c === '"') {
      let j = i + 1;
      while (j < n && src[j] !== '"') j += src[j] === "\\" ? 2 : 1;
      blank(i, j + 1); i = j + 1; continue;
    }
    if (c === "'") {
      const ch = /^'(?:\\(?:u\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|.)|[^\\'\n]{1,2})'/u.exec(src.slice(i, i + 12));
      if (ch && [...ch[0]].length <= 4) { blank(i, i + ch[0].length); i += ch[0].length; continue; }
    }
    i++;
  }
  return out.join("");
}

/** Every `{ ... }` block of masked source: { open, close, header }, header being the text since the last `;`, `{` or `}`. */
function blocks(m) {
  const out = [], stack = [];
  for (let i = 0; i < m.length; i++) {
    if (m[i] === "{") { stack.push({ open: i, close: m.length, header: m.slice(boundary(m, i), i) }); out.push(stack.at(-1)); }
    else if (m[i] === "}") { const b = stack.pop(); if (b) b.close = i; }
  }
  return out;
}
/** Where the statement or item holding offset `at` starts: just after the last `;`, `{` or `}` before it. */
function boundary(m, at) {
  let i = at - 1;
  while (i >= 0 && !";{}".includes(m[i])) i--;
  return i + 1;
}
/** The offset just past the bracket that closes the one at `at`, counting (), [] and {}. */
function closing(m, at) {
  let d = 0;
  for (let i = at; i < m.length; i++) {
    if ("([{".includes(m[i])) d++;
    else if (")]}".includes(m[i]) && --d === 0) return i + 1;
  }
  return m.length;
}

/** Each trap in one file: [{ line, lines, rule, hint }]. `lines` are the lines that make it this diff's when one is added. */
function trapsIn(src) {
  const m = mask(src);
  const starts = [0];
  for (let i = 0; i < src.length; i++) if (src[i] === "\n") starts.push(i + 1);
  const lineOf = (at) => { let lo = 0, hi = starts.length - 1; while (lo < hi) { const mid = (lo + hi + 1) >> 1; if (starts[mid] <= at) lo = mid; else hi = mid - 1; } return lo + 1; };
  const all = blocks(m);
  const around = (at) => all.filter((b) => b.open < at && at < b.close);
  const allowed = (at, lint) => {
    const re = new RegExp(`#!?\\[(?:allow|expect)\\([^\\]]*\\b${lint.replace(/[:]/g, "\\$&")}\\b`);
    if (new RegExp(`#!\\[(?:allow|expect)\\([^\\]]*\\b${lint}\\b`).test(m)) return true;
    return re.test(m.slice(boundary(m, at), at)) || around(at).some((b) => re.test(b.header));
  };
  const out = [];
  const add = (at, lint, rule, hint, more = []) => {
    if (allowed(at, lint)) return;
    out.push({ line: lineOf(at), lines: [lineOf(at), ...more], rule, hint });
  };

  for (const f of m.matchAll(/\bfn\s+[A-Za-z_]\w*\s*/g)) {
    let i = f.index + f[0].length;
    if (m[i] === "<") {
      let d = 0;
      for (; i < m.length; i++) { if (m[i] === "<") d++; else if (m[i] === ">" && m[i - 1] !== "-" && --d === 0) { i++; break; } }
      while (/\s/.test(m[i])) i++;
    }
    if (m[i] !== "(") continue;
    const end = closing(m, i);
    let d = 0, count = 0, part = "";
    for (const ch of m.slice(i + 1, end - 1)) {
      if ("([{<".includes(ch)) d++;
      else if (")]}".includes(ch) || (ch === ">" && !part.endsWith("-"))) d--;
      if (ch === "," && d === 0) { if (part.trim()) count++; part = ""; } else part += ch;
    }
    if (part.trim()) count++;
    if (count < 8 || around(f.index).some((b) => /\bimpl\b[\s\S]*\bfor\b/.test(b.header))) continue;
    add(f.index, "clippy::too_many_arguments", "too_many_arguments", `${count} parameters (clippy allows 7): group them in a struct, or put #[allow(clippy::too_many_arguments)] directly above the fn`,
      Array.from({ length: lineOf(end) - lineOf(f.index) }, (_, k) => lineOf(f.index) + k + 1));
  }

  for (const c of m.matchAll(/&\[\s*([A-Za-z_][\w.]*)\.clone\(\)\s*\]/g)) {
    // clippy leaves a value a `move` closure owns alone: the clone there is what keeps the closure reusable.
    if (around(c.index).some((b) => /\bmove\s*\|/.test(b.header))) continue;
    add(c.index, "clippy::cloned_ref_to_slice_refs", "cloned_ref_to_slice_refs", `&[${c[1]}.clone()] clones to make a one-item slice: use std::slice::from_ref(&${c[1]}) (or from_ref(${c[1]}) when it is already a reference)`);
  }

  for (const c of m.matchAll(/\|\s*([A-Za-z_]\w*(?:\s*,\s*[A-Za-z_]\w*)+)\s*\|\s*((?:[A-Za-z_]\w*::)*[A-Za-z_]\w*)\s*\(([^()]*)\)/g)) {
    if (m[c.index - 1] === "|") continue;
    const names = c[1].split(",").map((s) => s.trim());
    const args = c[3].split(",").map((s) => s.trim());
    if (names.join() !== args.join()) continue;
    const next = m.slice(c.index + c[0].length).match(/^\s*(.?)/)[1];
    if (next && !"),;}".includes(next)) continue;
    // clippy cannot pass a closure held in a local (often a Box<dyn Fn>), a function where a Box<dyn Fn> is built, or
    // one an iterator's by-reference callback (max_by, sort_by) would hand a `&&T`: only a path or a fn of this file.
    if (!c[2].includes("::") && (!new RegExp(`\\bfn\\s+${c[2]}\\b`).test(m) || new RegExp(`\\blet\\s+(?:mut\\s+)?${c[2]}\\b`).test(m.slice(0, c.index)))) continue;
    if (/(?:Box::new|_by(?:_key)?)\s*\(\s*(?:move\s+)?$/.test(m.slice(Math.max(0, c.index - 40), c.index))) continue;
    add(c.index, "clippy::redundant_closure", "redundant_closure", `|${names.join(", ")}| ${c[2]}(${names.join(", ")}) only forwards its arguments: pass ${c[2]} itself`);
  }

  for (const l of m.matchAll(/\blet\s+(?:mut\s+)?([A-Za-z_]\w*)\s*(?::[^=;]*)?=\s*[^;{}]*?\.lock\(\)(?:\.unwrap\(\)|\.expect\([^;()]*\))?\s*;/g)) {
    const end = l.index + l[0].length;
    const inner = around(l.index).reduce((a, b) => (!a || b.open > a.open ? b : a), null);
    const body = m.slice(end, inner ? inner.close : m.length);
    const wait = body.search(/\.await\b/);
    if (wait < 0) continue;
    // drop(guard) before the .await does not count: clippy reads the guard's scope, not the drop (#298).
    add(l.index, "clippy::await_holding_lock", "await_holding_lock", `the lock guard \`${l[1]}\` is in scope at the .await on line ${lineOf(end + wait)}: copy the value out (.lock().unwrap().clone()) or close a { } block around the guard before awaiting; drop(${l[1]}) does not satisfy clippy`, [lineOf(end + wait)]);
  }

  for (const s of m.matchAll(/\bScrollWheelEvent\b/g)) {
    add(s.index, "deprecated", "deprecated_scroll_wheel", "gpui::ScrollWheelEvent is a deprecated alias (-D warnings fails it): use gpui::ScrollEvent");
  }
  return out;
}

/** Which files a source-scanning test cuts at its first #[cfg(test)]: Map target path -> scanner path. The target is an
 *  `include_str!` bound to a name that is then cut with `name.find("#[cfg(test)]")`. A scan that loops over every
 *  #[cfg(test)] (`while let ... find`) skips test blocks wherever they sit, so it is not one. */
function slicedFiles(scanners) {
  const out = new Map();
  for (const s of scanners) {
    const cut = new Set();
    for (const l of s.text.split("\n")) {
      if (/\bwhile\s+let\b/.test(l)) continue;
      for (const f of l.matchAll(/\b(\w+)\s*\.find\("#\[cfg\(test\)\]"\)/g)) cut.add(f[1]);
    }
    for (const inc of s.text.matchAll(/\blet\s+(\w+)\s*(?::[^=]*)?=\s*include_str!\(\s*"([^"]+)"\s*\)/g)) {
      if (cut.has(inc[1])) out.set(path.posix.normalize(path.posix.join(path.posix.dirname(s.path), inc[2])), s.path);
    }
  }
  return out;
}

/** Whether code not under test sits between the #[cfg(test)] item at `at` and the next #[cfg(test)]: the code a scan
 *  cut at `at` no longer reads. A test helper right above the tests module cuts nothing. */
function codeAfterTestItem(src, at) {
  const m = mask(src);
  let i = at + CFG_TEST.length, d = 0;
  for (; i < m.length; i++) {
    if (m[i] === "[" || m[i] === "(") d++;
    else if (m[i] === "]" || m[i] === ")") d--;
    else if (d === 0 && m[i] === ";") { i++; break; }
    else if (d === 0 && m[i] === "{") { i = closing(m, i); break; }
  }
  const next = m.indexOf(CFG_TEST, i);
  return next >= 0 && /\S/.test(m.slice(i, next).replace(/#!?\[[^\]]*\]/g, ""));
}

/** The traps the changed lines add. changed: [{ path, text, added: Set of 1-based lines, or null for every line }];
 *  scanners: [{ path, text }], the files that may slice others at their first #[cfg(test)]. Sorted by path and line. */
export function findTraps({ changed, scanners }) {
  const sliced = slicedFiles(scanners);
  const out = [];
  for (const c of changed) {
    if (SKIP.test(c.path)) continue;
    const isAdded = (l) => !c.added || c.added.has(l);
    for (const t of trapsIn(c.text)) if (t.lines.some(isAdded)) out.push({ path: c.path, line: t.line, rule: t.rule, hint: t.hint });
    const scanner = sliced.get(c.path);
    const first = c.text.indexOf(CFG_TEST);
    if (scanner && first >= 0 && codeAfterTestItem(c.text, first)) {
      const line = c.text.slice(0, first).split("\n").length;
      if (isAdded(line)) out.push({ path: c.path, line, rule: "cfg_test_above_scan", hint: `${scanner} reads this file up to its first ${CFG_TEST}, and this new one sits above the tests: the code below it drops out of that scan. Move it below the first ${CFG_TEST} or into the tests module` });
    }
  }
  return out.sort((a, b) => a.path.localeCompare(b.path) || a.line - b.line);
}

/** The lines each file gains, from `git diff -U0`: Map path -> Set of 1-based line numbers. Deleted files are left out. */
export function addedLines(diff) {
  const out = new Map();
  let file = null;
  for (const l of diff.split("\n")) {
    if (l.startsWith("+++ ")) { file = l === "+++ /dev/null" ? null : l.slice(4).replace(/^b\//, ""); continue; }
    const h = /^@@ -\S+ \+(\d+)(?:,(\d+))? @@/.exec(l);
    if (h && file) {
      const from = Number(h[1]), count = h[2] === undefined ? 1 : Number(h[2]);
      if (!out.has(file)) out.set(file, new Set());
      for (let k = 0; k < count; k++) out.get(file).add(from + k);
    }
  }
  for (const [f, s] of out) if (!s.size) out.delete(f);
  return out;
}

function main(argv) {
  const flag = (f) => argv.includes(f);
  const value = (f) => { const i = argv.indexOf(f); return i >= 0 ? argv[i + 1] : undefined; };
  const cwd = value("--repo") ?? process.cwd();
  const git = (...a) => spawnSync("git", a, { cwd, encoding: "utf8", maxBuffer: 256 * 1024 * 1024, windowsHide: true });
  const baseRef = value("--base") ?? "origin/main";
  if (git("rev-parse", "-q", "--verify", `${baseRef}^{commit}`).status !== 0) {
    console.log(`lint-traps: no ${baseRef} here, so nothing was scanned`);
    return 0;
  }
  // Each side to scan: the commit (or the working tree, "") and the ref its diff starts from.
  let sides;
  if (flag("--push")) {
    let plan;
    try { plan = pushPlan({ cwd }); } catch (e) { console.log(`lint-traps: ${e.message}`); return flag("--strict") ? 1 : 0; }
    if (!plan) return 0;
    const tips = plan.revs.slice(0, plan.revs.indexOf("--not")).map((t) => git("rev-parse", `${t}^{commit}`).stdout.trim());
    sides = tips.map((tip) => ({ tip, base: git("merge-base", baseRef, tip).stdout.trim() })).filter((s) => s.base);
  } else {
    const tip = value("--head") ? git("rev-parse", `${value("--head")}^{commit}`).stdout.trim() : "";
    sides = [{ tip, base: git("merge-base", baseRef, tip || "HEAD").stdout.trim() || baseRef }];
  }
  const found = new Map();
  for (const { tip, base } of sides) {
    const diff = git("diff", "-U0", "--no-color", "--no-ext-diff", base, ...(tip ? [tip] : []), "--", "*.rs");
    if (diff.status !== 0) { console.log(`lint-traps: git diff failed: ${diff.stderr.trim()}`); return flag("--strict") ? 1 : 0; }
    const added = addedLines(diff.stdout);
    if (!tip) for (const f of git("ls-files", "-o", "--exclude-standard", "-z", "--", "*.rs").stdout.split("\0").filter(Boolean)) added.set(f, null);
    if (!added.size) continue;
    const read = (f) => (tip ? git("show", `${tip}:${f}`).stdout : fs.existsSync(path.join(cwd, f)) ? fs.readFileSync(path.join(cwd, f), "utf8") : "");
    const scanFiles = git("grep", "-l", "-F", `find("${CFG_TEST}")`, ...(tip ? [tip] : []), "--", "*.rs").stdout.split("\n").filter(Boolean).map((l) => (tip ? l.slice(tip.length + 1) : l));
    const changed = [...added].map(([f, lines]) => ({ path: f, text: read(f), added: lines }));
    for (const t of findTraps({ changed, scanners: scanFiles.map((f) => ({ path: f, text: read(f) })) })) found.set(`${t.path}:${t.line}:${t.rule}`, t);
  }
  for (const t of found.values()) console.log(`${t.path}:${t.line}: ${t.rule}: ${t.hint}`);
  if (found.size) console.log(`lint-traps: ${found.size} found${flag("--strict") ? "" : " (advisory: the push goes on; CI's clippy is the gate)"}`);
  return found.size && flag("--strict") ? 1 : 0;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) process.exitCode = main(process.argv.slice(2));
