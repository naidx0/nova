// Warn-only check on the lines a branch adds (git diff <base>...HEAD). It prints WARNING lines and always exits 0.
//   node scripts/diff-comments.mjs [--base REF]     (default base: origin/main)
// 1. Work-tracking references in code comments: ticket 94, slice 2, walkthrough item 14, wave 6, (owner, Oct 31). They belong in the
//    commit message. Source files only; docs, strings and test names are not comments and are not read.
// 2. Comment lines over 25% of the added non-blank lines in a source file with 40 or more of them (tests and docs are left out).
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const SOURCE = /\.(ts|tsx|mjs|js|rs|css)$/;
export const REF = /\b(?:ticket|slice|wave)\s*#?\d+|\bwalkthrough\s+(?:item\s*)?\d+|\((?:owner|[M]ax)\b[^)]*\b(?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)[a-z]*\s+\d+/i;
export const MIN_LINES = 40, MAX_RATIO = 0.25;
const isTest = (f) => /\.(test|unit|e2e)\.|(^|\/)tests?\//.test(f);

/** The comment text of an added line, or null: a full-line comment (or a block-comment body line), or the part after a trailing `//`. */
export function commentOf(file, line) {
  const t = line.trim();
  if (/^(\/\/|\/\*|\*)/.test(t)) return t;
  if (file.endsWith(".css")) { const i = t.indexOf("/*"); return i > 0 ? t.slice(i) : null; }
  const m = /(^|\s)\/\/(.*)$/.exec(line);
  return m ? m[2] : null;
}

/** Warnings for a `git diff -U0` text. */
export function analyze(diff) {
  const added = new Map(); // file -> [{ n, text }]
  let file = null, n = 0;
  for (const raw of diff.split("\n")) {
    const line = raw.replace(/\r$/, "");
    if (line.startsWith("+++ ")) { file = line.startsWith("+++ b/") ? line.slice(6) : null; continue; }
    const h = /^@@ -\S+ \+(\d+)/.exec(line);
    if (h) { n = Number(h[1]); continue; }
    if (file && line.startsWith("+")) { if (!added.has(file)) added.set(file, []); added.get(file).push({ n: n++, text: line.slice(1) }); }
  }
  const out = [];
  for (const [f, lines] of added) {
    if (!SOURCE.test(f)) continue;
    let comments = 0, total = 0;
    for (const { n: ln, text } of lines) {
      if (!text.trim()) continue;
      total++;
      const c = commentOf(f, text);
      if (c === null) continue;
      if (/^(\/\/|\/\*|\*)/.test(text.trim())) comments++;
      const ref = REF.exec(c);
      if (ref) out.push(`WARNING ${f}:${ln}: work-tracking reference "${ref[0]}" in a comment; put it in the commit message`);
    }
    if (!isTest(f) && total >= MIN_LINES && comments / total > MAX_RATIO) out.push(`WARNING ${f}: ${comments} of ${total} added lines are comments (${Math.round((100 * comments) / total)}%, over ${MAX_RATIO * 100}%); keep only the why`);
  }
  return out;
}

export function run(base, cwd = process.cwd()) {
  const r = spawnSync("git", ["-c", "core.quotepath=false", "diff", "-U0", "--no-color", "--no-ext-diff", `${base}...HEAD`], { cwd, encoding: "utf8", maxBuffer: 1 << 28, windowsHide: true });
  if (r.status !== 0) return { note: `diff-comments: could not diff ${base}...HEAD (${(r.stderr || "git failed").trim().split("\n")[0]}); nothing checked`, warnings: [] };
  return { warnings: analyze(r.stdout) };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const a = process.argv.slice(2), i = a.lastIndexOf("--base");
  const { note, warnings } = run(i >= 0 && a[i + 1] ? a[i + 1] : "origin/main");
  if (note) console.log(note);
  for (const w of warnings) console.log(w);
}
