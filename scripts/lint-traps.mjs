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

const BUILTIN_DERIVES = new Set(["Debug", "Clone", "Copy", "PartialEq", "Eq", "PartialOrd", "Ord", "Hash", "Default"]);
/** The items of a module body between offsets a and b: [{ at, end, kind }], kind "mod", "macro" or "item". "macro" is
 *  one a macro writes or adds to: an invocation, an attribute macro such as #[test], or a derive from a crate (serde's),
 *  whose items clippy counts as an expansion. */
function items(m, a, b) {
  const out = [];
  let i = a;
  while (i < b) {
    while (i < b && /\s/.test(m[i])) i++;
    let expands = false;
    while (i < b && m[i] === "#") {
      const open = m.indexOf("[", i), end = closing(m, open);
      const attr = m.slice(open + 1, end - 1).trim();
      const derive = /^derive\s*\(([^)]*)\)/.exec(attr);
      if (derive ? derive[1].split(",").some((d) => d.trim() && !BUILTIN_DERIVES.has(d.trim().replace(/^(?:std|core)::\w+::/, ""))) : /^(?:test\b|bench\b|(?!rustfmt::|clippy::)\w+::)/.test(attr)) expands = true;
      i = end;
      while (i < b && /\s/.test(m[i])) i++;
    }
    if (i >= b || m[i] === "}") break;
    const at = i;
    const head = m.slice(i, Math.min(b, i + 200));
    const kind = /^(?:pub(?:\([^)]*\))?\s+)?mod\b/.test(head) ? "mod" : expands || (/^(?:[A-Za-z_]\w*::)*[A-Za-z_]\w*\s*!\s*(?:[([{]|[A-Za-z_])/.test(head) && !/^macro_rules\b/.test(head)) ? "macro" : "item";
    const valued = /^(?:pub(?:\([^)]*\))?\s+)?(?:const|static|use|type|let)\b/.test(head) && !/^(?:pub(?:\([^)]*\))?\s+)?const\s+(?:unsafe\s+|async\s+|extern\s+)*fn\b/.test(head);
    let d = 0;
    for (; i < b; i++) {
      if ("([{".includes(m[i])) d++;
      else if (")]".includes(m[i])) d--;
      else if (m[i] === "}") { if (--d === 0 && !valued && !/^\s*[;.?)]/.test(m.slice(i + 1, i + 3))) { i++; if (m[i] === ";") i++; break; } }
      else if (m[i] === ";" && d === 0) { i++; break; }
    }
    out.push({ at, end: i, kind });
  }
  return out;
}

/** The operand left of the `%` at `at`: an identifier chain with calls, fields and indexing, or a parenthesised group. */
function operand(m, at) {
  let i = at - 1;
  while (i >= 0 && m[i] === " ") i--;
  const end = i + 1;
  for (;;) {
    if (m[i] === ")" || m[i] === "]") {
      let d = 0;
      for (; i >= 0; i--) { if (")]".includes(m[i])) d++; else if ("([".includes(m[i]) && --d === 0) break; }
      i--;
    } else if (/\w/.test(m[i] ?? "")) { while (i >= 0 && /\w/.test(m[i])) i--; }
    else break;
    if (m[i] === "." || (m[i] === ":" && m[i - 1] === ":")) { i -= m[i] === "." ? 1 : 2; continue; }
    if (m[i] === "-" && !/[\w)\]]/.test(m.slice(0, i).trimEnd().at(-1) ?? "")) i--;
    if (/\w|[)\]]/.test(m[i] ?? "")) continue;
    break;
  }
  return m.slice(i + 1, end).trim();
}

/** Offsets where a type clippy's type_complexity reads starts: a static's or const's, a `let x:`'s, a fn's parameters
 *  and return (not in a trait impl, which clippy leaves to the trait) and a struct's fields. A type alias is not read. */
function typePositions(m, around) {
  const out = [];
  const colon = (a, b) => {
    let d = 0;
    for (let i = a; i < b; i++) {
      if ("([{<".includes(m[i])) d++;
      else if (")]}".includes(m[i]) || (m[i] === ">" && m[i - 1] !== "-")) d--;
      else if (d === 0 && m[i] === ":" && m[i + 1] !== ":" && m[i - 1] !== ":") return i + 1;
    }
    return -1;
  };
  const fields = (a, b) => {
    let d = 0, from = a;
    for (let i = a; i <= b; i++) {
      if (i < b && "([{<".includes(m[i])) d++;
      else if (i < b && (")]}".includes(m[i]) || (m[i] === ">" && m[i - 1] !== "-"))) d--;
      else if (i === b || (d === 0 && m[i] === ",")) { const c = colon(from, i); if (c > 0) out.push(c); from = i + 1; }
    }
  };
  for (const s of m.matchAll(/\b(?:static|const)\s+(?:mut\s+)?[A-Za-z_]\w*\s*:(?!:)/g)) out.push(s.index + s[0].length);
  for (const l of m.matchAll(/\blet\s+(?:mut\s+)?[A-Za-z_]\w*\s*:(?!:)/g)) out.push(l.index + l[0].length);
  for (const f of m.matchAll(/\bfn\s+[A-Za-z_]\w*\s*/g)) {
    let i = f.index + f[0].length;
    if (m[i] === "<") { let d = 0; for (; i < m.length; i++) { if (m[i] === "<") d++; else if (m[i] === ">" && m[i - 1] !== "-" && --d === 0) { i++; break; } } while (/\s/.test(m[i])) i++; }
    if (m[i] !== "(" || around(f.index).some((b) => /\bimpl\b[\s\S]*\bfor\b/.test(b.header))) continue;
    const end = closing(m, i);
    fields(i + 1, end - 1);
    // An async fn's return type is an `impl Future` to clippy, scored 0.
    const ret = /^\s*->/.exec(m.slice(end, end + 8));
    if (ret && !/\basync\s+(?:unsafe\s+)?(?:extern\s+\S+\s+)?$/.test(m.slice(Math.max(0, f.index - 40), f.index))) out.push(end + ret[0].length);
  }
  for (const s of m.matchAll(/\b(?:struct|union)\s+[A-Za-z_]\w*[^;{(]*\{/g)) fields(s.index + s[0].length, closing(m, s.index + s[0].length - 1) - 1);
  return out;
}

/** clippy's type_complexity score of the type at `at` (types/type_complexity.rs): a path, tuple, slice or array is 10
 *  times its depth and nests what it holds, a reference 1, a fn pointer 50, a trait object 20 (50 with a `for<'a>`).
 *  { score, end } or null when no type parses there. Fn(A) -> B is read as its tuple and its output, as rustc does. */
export function typeScore(m, at) {
  const toks = [];
  const re = /\s*(::|->|'[A-Za-z_]\w*|[A-Za-z_]\w*|\d[\w.]*|[^\s])/y;
  re.lastIndex = at;
  for (let r; toks.length < 400 && (r = re.exec(m)); ) toks.push({ t: r[1], end: re.lastIndex });
  let i = 0;
  const peek = (k = 0) => toks[i + k]?.t;
  const eat = (t) => { if (peek() !== t) throw new Error(t); i++; };
  const ident = (t) => /^[A-Za-z_]\w*$/.test(t ?? "");
  const skipTo = (close) => { let d = 0; for (; i < toks.length; i++) { const t = peek(); if ("([{<".includes(t)) d++; else if (")]}>".includes(t) && d-- === 0 && t === close) return; } throw new Error("end"); };
  const bounds = (nest) => {
    let s = 0;
    do {
      if (peek() === "+") i++;
      if (peek() === "?") i++;
      if (peek() === "for") { i++; eat("<"); skipTo(">"); i++; }
      if (peek()?.startsWith("'")) { i++; continue; }
      s += path(nest, false);
    } while (peek() === "+");
    return s;
  };
  const args = (nest) => {
    let s = 0;
    eat("<");
    while (peek() !== ">") {
      if (peek()?.startsWith("'")) i++;
      else if (ident(peek()) && peek(1) === "=") { i += 2; s += ty(nest); }
      else if (ident(peek()) && peek(1) === ":") { i += 2; bounds(nest); }
      else if (peek() === "{" ) { i++; skipTo("}"); i++; }
      else if (/^\d/.test(peek() ?? "")) i++;
      else s += ty(nest);
      if (peek() === ",") i++; else if (peek() !== ">") throw new Error(">");
    }
    i++;
    return s;
  };
  const path = (nest, isType) => {
    let s = isType ? 10 * nest : 0;
    const inner = isType ? nest + 1 : nest;
    if (peek() === "<") { s += args(inner); }
    if (peek() === "::") i++;
    for (;;) {
      if (!ident(peek())) throw new Error("path");
      i++;
      if (peek() === "::" && peek(1) === "<") i++;
      if (peek() === "<") s += args(inner);
      else if (peek() === "(" && !isType) {
        i++;
        s += 10 * inner;
        while (peek() !== ")") { s += ty(inner + 1); if (peek() === ",") i++; else if (peek() !== ")") throw new Error(")"); }
        i++;
        if (peek() === "->") { i++; s += ty(inner); }
      }
      if (peek() === "::" && ident(peek(1))) { i++; continue; }
      return s;
    }
  };
  const ty = (nest) => {
    const t = peek();
    if (t === "&" || t === "&&") { i++; if (peek()?.startsWith("'")) i++; if (peek() === "mut") i++; return 1 + ty(nest); }
    if (t === "*") { i += 2; return 1 + ty(nest); }
    if (t === "_") { i++; return 1; }
    if (t === "!") { i++; return 0; }
    if (t === "(") {
      const from = ++i;
      let s = 0, n = 0, comma = false;
      while (peek() !== ")") { s += ty(nest + 1); n++; if (peek() === ",") { i++; comma = true; } else if (peek() !== ")") throw new Error(")"); }
      if (n === 1 && !comma) { i = from; s = ty(nest); eat(")"); return s; }
      i++;
      return 10 * nest + s;
    }
    if (t === "[") { i++; const s = 10 * nest + ty(nest + 1); if (peek() === ";") { i++; skipTo("]"); } eat("]"); return s; }
    if (t === "dyn") { i++; const hrtb = peek() === "for"; return (hrtb ? 50 : 20) * nest + bounds(hrtb ? nest + 1 : nest); }
    if (t === "impl") { i++; bounds(nest); return 0; }
    if (t === "unsafe" || t === "extern" || t === "fn") {
      while (peek() !== "fn") { if (i >= toks.length) throw new Error("fn"); i++; }
      i++; eat("(");
      let s = 50 * nest;
      while (peek() !== ")") { if (ident(peek()) && peek(1) === ":") i += 2; s += ty(nest + 1); if (peek() === ",") i++; else if (peek() !== ")") throw new Error(")"); }
      i++;
      if (peek() === "->") { i++; s += ty(nest + 1); }
      return s;
    }
    return path(nest, true);
  };
  try {
    const score = ty(1);
    return { score, end: i ? toks[i - 1].end : at };
  } catch {
    return null;
  }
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

  // Equality macros borrow both operands. An array passed to an ordinary call can require ownership.
  for (const a of m.matchAll(/\b(?:debug_)?assert_(?:eq|ne)!\s*\(/g)) {
    let start = a.index + a[0].length;
    for (let arg = 0; arg < 2; arg++) {
      let end = start;
      while (end < m.length && !",)".includes(m[end])) {
        end = "([{".includes(m[end]) ? closing(m, end) : end + 1;
      }
      const c = /^\s*\[\s*([A-Za-z_][\w.]*)\.clone\(\)\s*,?\s*\]\s*$/.exec(m.slice(start, end));
      if (c) add(start + c[0].indexOf("["), "clippy::cloned_ref_to_slice_refs", "cloned_ref_to_slice_refs",
        `the assertion borrows [${c[1]}.clone()]: use std::slice::from_ref(&${c[1]})`);
      if (m[end] !== ",") break;
      start = end + 1;
    }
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

  const testScopes = new Set();
  for (const t of m.matchAll(/#\[cfg\(test\)\]/g)) {
    // clippy's items_after_test_module: a module's first inline `#[cfg(test)] mod x { }` followed by items, none of
    // them a mod or a macro's expansion (items_after_test_module.rs); a `mod tests;` in its own file is not one.
    const head = /^(?:\s*#\[[^\]]*\])*\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+[A-Za-z_]\w*\s*\{/.exec(m.slice(t.index + t[0].length));
    if (!head) continue;
    const end = closing(m, t.index + t[0].length + head[0].length - 1);
    const scope = around(t.index).reduce((a, b) => (!a || b.open > a.open ? b : a), null);
    if (testScopes.has(scope?.open ?? -1)) continue;
    testScopes.add(scope?.open ?? -1);
    const after = items(m, end, scope ? scope.close : m.length);
    if (!after.length || after.some((it) => it.kind !== "item")) continue;
    if (allowed(t.index, "clippy::items_after_test_module") || after.some((it) => allowed(it.at, "clippy::items_after_test_module"))) continue;
    const span = (a, b) => Array.from({ length: lineOf(b) - lineOf(a) + 1 }, (_, k) => lineOf(a) + k);
    add(after[0].at, "clippy::items_after_test_module", "items_after_test_module", `${after.length === 1 ? "this item comes" : `these ${after.length} items come`} after the #[cfg(test)] mod on line ${lineOf(t.index)}: move ${after.length === 1 ? "it" : "them"} above that mod (a #[cfg(test)] helper too)`,
      [lineOf(t.index), ...after.flatMap((it) => span(it.at, it.end))]);
  }

  for (const r of m.matchAll(/%\s*(\d[\d_]*)(?:u8|u16|u32|u64|u128|usize)?\s*(?:==|!=|>)\s*0(?![\w.])/g)) {
    // clippy's manual_is_multiple_of fires on `x % n == 0` (and != 0, > 0) only when x is unsigned and its type is
    // certain: a fn parameter or a `let` with a written type, or a cast. A loop variable, a closure's argument or a
    // `.len()` on an inferred value passes (#315's `for i in 0..200 { i % 2 }` did). With no types, the scan flags
    // only what the file shows unsigned: an `x: u..` binding nearest above, or an `as u..` cast.
    const left = operand(m, r.index);
    if (!left) continue;
    const cast = /\bas\s+(u\d+|usize)\s*\)?$/.test(left) || (/^(?:u\d+|usize)$/.test(left) && /\bas\s*$/.test(m.slice(0, r.index).replace(/\s*\w+\s*$/, "")));
    let why = cast ? "it is cast to an unsigned type" : null;
    if (!why && /^[A-Za-z_]\w*$/.test(left)) {
      const binds = [...m.slice(0, r.index).matchAll(new RegExp(`\\|[^|\\n]*\\b${left}\\b[^|\\n:]*\\||\\b(?:for|let)\\s+\\([^)]*\\b${left}\\b[^)]*\\)|\\bfor\\s+${left}\\b|\\blet\\s+(?:mut\\s+)?${left}\\s*=|\\b${left}\\s*:\\s*&?\\s*(?:mut\\s+)?(u\\d+|usize|[A-Za-z_]\\w*)\\b`, "g"))];
      const b = binds.at(-1);
      if (b?.[1] && /^(?:u\d+|usize)$/.test(b[1])) why = `\`${left}: ${b[1]}\` on line ${lineOf(b.index)}`;
    }
    if (!why) continue;
    const name = cast && /^(?:u\d+|usize)$/.test(left) ? "the cast value" : `\`${left}\``;
    const fix = `${/^[\w.]+(?:\(\))?$/.test(left) ? left : `(${left})`}.is_multiple_of(${r[1]})`;
    add(r.index, "clippy::manual_is_multiple_of", "manual_is_multiple_of", `${name} % ${r[1]} compared with 0, and ${why}: if that is this value's type, clippy wants ${cast && name === "the cast value" ? `(x as ${left}).is_multiple_of(${r[1]})` : fix}`);
  }

  for (const at of typePositions(m, around)) {
    const t = typeScore(m, at);
    if (!t || t.score <= 250) continue;
    add(at, "clippy::type_complexity", "type_complexity", `this type scores about ${t.score} on clippy's type_complexity (over 250 fails): name a part of it with a \`type\` alias`,
      Array.from({ length: lineOf(t.end) - lineOf(at) }, (_, k) => lineOf(at) + k + 1));
  }

  for (const s of m.matchAll(/\bScrollWheelEvent\b/g)) {
    add(s.index, "deprecated", "deprecated_scroll_wheel", "gpui::ScrollWheelEvent is a deprecated alias (-D warnings fails it): use gpui::ScrollEvent");
  }
  return out;
}

/** Which files a source-scanning test cuts at its first #[cfg(test)]: a function from a path to the scanner that cuts
 *  it, or undefined. A scanner cuts with `.find(X)`, `.split(X).next()` or `.split_once(X)`, X the "#[cfg(test)]"
 *  literal or a const holding it; one that loops over every #[cfg(test)] (`while let ... find`) skips test blocks
 *  wherever they sit, so it does not count. It cuts an `include_str!` bound to the name it cuts, and every file and
 *  folder named by a string literal in a fn that cuts or calls one that does (or in a const such a fn names), read
 *  from the scanner's crate folder or the repository's root, when `files` (the repository's paths) has it. */
function slicedFiles(scanners, files = []) {
  const exact = new Map(), dirs = [];
  const known = new Set(files);
  const folders = new Set();
  for (const f of files) if (f.endsWith(".rs")) for (let d = path.posix.dirname(f); d !== "."; d = path.posix.dirname(d)) folders.add(d);
  for (const s of scanners) {
    const consts = [...s.text.matchAll(/\bconst\s+(\w+)\s*:\s*&(?:'static\s+)?str\s*=\s*"#\[cfg\(test\)\]"/g)].map((c) => c[1]);
    const arg = `(?:"#\\[cfg\\(test\\)\\]"${consts.map((c) => `|\\b${c}\\b`).join("")})`;
    const cutRe = new RegExp(`\\b(\\w+)\\s*(?:\\[[^\\]]*\\])?\\s*\\.(?:find|split_once)\\(\\s*${arg}\\s*\\)|\\b(\\w+)\\s*\\.split\\(\\s*${arg}\\s*\\)\\s*\\.next\\(\\)`, "g");
    const cutsIn = (text) => text.split("\n").filter((l) => !/^\s*\/\//.test(l) && !/\bwhile\s+let\b/.test(l)).flatMap((l) => [...l.matchAll(cutRe)].map((f) => f[1] ?? f[2]));
    const cut = new Set(cutsIn(s.text));
    if (!cut.size) continue;
    for (const inc of s.text.matchAll(/\blet\s+(\w+)\s*(?::[^=]*)?=\s*include_str!\(\s*"([^"]+)"\s*\)/g)) {
      if (cut.has(inc[1])) exact.set(path.posix.normalize(path.posix.join(path.posix.dirname(s.path), inc[2])), s.path);
    }
    // The fns that cut, directly or through a helper they call, and the text they read paths from.
    const m = mask(s.text);
    const fns = [];
    for (const f of m.matchAll(/\bfn\s+([A-Za-z_]\w*)/g)) {
      let i = f.index, d = 0;
      for (; i < m.length && !(d === 0 && (m[i] === "{" || m[i] === ";")); i++) { if ("([".includes(m[i])) d++; else if (")]".includes(m[i])) d--; }
      if (m[i] === "{") fns.push({ name: f[1], from: f.index, to: closing(m, i) });
    }
    const cutting = new Set(fns.filter((f) => cutsIn(s.text.slice(f.from, f.to)).length).map((f) => f.name));
    for (let grew = true; grew; ) {
      grew = false;
      for (const f of fns) if (!cutting.has(f.name) && [...cutting].some((c) => new RegExp(`\\b${c}\\s*\\(`).test(m.slice(f.from, f.to)))) { cutting.add(f.name); grew = true; }
    }
    let code = fns.filter((f) => cutting.has(f.name)).map((f) => s.text.slice(f.from, f.to)).join("\n");
    for (const c of s.text.matchAll(/\b(?:const|static)\s+([A-Z_][A-Z0-9_]*)\s*:[^=]*=([^;]*);/g)) if (new RegExp(`\\b${c[1]}\\b`).test(code)) code += `\n${c[2]}`;
    code = code.split("\n").filter((l) => !/^\s*\/\//.test(l)).join("\n").replace(/include_str!\(\s*"[^"]*"\s*\)/g, "");
    const krate = /^(.*?)\/(?:src|tests)\//.exec(s.path)?.[1] ?? path.posix.dirname(s.path);
    for (const lit of code.matchAll(/"([A-Za-z0-9_.\-/]*[A-Za-z][A-Za-z0-9_.\-/]*)"/g)) {
      for (const base of [krate, ""]) {
        const p = path.posix.normalize(path.posix.join(base, lit[1])).replace(/\/$/, "");
        if (p.startsWith("..") || p === ".") continue;
        if (p.endsWith(".rs") && known.has(p)) { if (!exact.has(p)) exact.set(p, s.path); }
        else if (folders.has(p)) dirs.push([p, s.path]);
      }
    }
  }
  return (f) => exact.get(f) ?? dirs.filter(([d]) => f.startsWith(`${d}/`)).sort((a, b) => b[0].length - a[0].length)[0]?.[1];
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
  return /\S/.test(m.slice(i, next < 0 ? m.length : next).replace(/#!?\[[^\]]*\]/g, ""));
}

/** The traps the changed lines add. changed: [{ path, text, added: Set of 1-based lines, or null for every line }];
 *  scanners: [{ path, text }], the files that may slice others at their first #[cfg(test)]; files: the repository's
 *  paths, which the scanners' folder and path literals are matched against. Sorted by path and line. */
export function findTraps({ changed, scanners, files }) {
  const sliced = slicedFiles(scanners, files);
  const out = [];
  for (const c of changed) {
    if (SKIP.test(c.path)) continue;
    const isAdded = (l) => !c.added || c.added.has(l);
    for (const t of trapsIn(c.text)) if (t.lines.some(isAdded)) out.push({ path: c.path, line: t.line, rule: t.rule, hint: t.hint });
    const scanner = sliced(c.path);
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
    const scanFiles = git("grep", "-l", "-F", `${CFG_TEST}"`, ...(tip ? [tip] : []), "--", "*.rs").stdout.split("\n").filter(Boolean).map((l) => (tip ? l.slice(tip.length + 1) : l));
    const files = (tip ? git("ls-tree", "-r", "--name-only", tip) : git("ls-files")).stdout.split("\n").filter(Boolean);
    const changed = [...added].map(([f, lines]) => ({ path: f, text: read(f), added: lines }));
    for (const t of findTraps({ changed, scanners: scanFiles.map((f) => ({ path: f, text: read(f) })), files })) found.set(`${t.path}:${t.line}:${t.rule}`, t);
  }
  for (const t of found.values()) console.log(`${t.path}:${t.line}: ${t.rule}: ${t.hint}`);
  if (found.size) console.log(`lint-traps: ${found.size} found${flag("--strict") ? "" : " (advisory: the push goes on; CI's clippy is the gate)"}`);
  return found.size && flag("--strict") ? 1 : 0;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) process.exitCode = main(process.argv.slice(2));
