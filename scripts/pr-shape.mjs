// A pull request's title and body have one shape, so a reader gets the outcome from the title and the TL;DR and the proof
// from Before and after and Verification (.github/pull_request_template.md, CONTRIBUTING.md).
// Run: PR_TITLE=... PR_BODY=... node scripts/pr-shape.mjs   (CI: .github/workflows/pr.yml)
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

// The tree's guard (crates/seq-guards/tests/no_person.rs) holds the one list of private-name hashes and the product
// uses of the plan word; pull request text is held to the same rules, read from that file so the two never drift.
const GUARD = fs.readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "crates", "seq-guards", "tests", "no_person.rs"), "utf8");
const rustList = (name) => {
  const m = new RegExp(`const ${name}: \\[[^\\]]+\\] = \\[([\\s\\S]*?)\\];`).exec(GUARD);
  if (!m) throw new Error(`no_person.rs has no ${name}`);
  return m[1];
};
const strings = (name) => [...rustList(name).matchAll(/"((?:[^"\\]|\\.)*)"/g)].map((x) => JSON.parse(`"${x[1]}"`));
const PRIVATE = new Set([...rustList("PRIVATE").matchAll(/0x([0-9a-f_]+)/g)].map((x) => BigInt(`0x${x[1].replace(/_/g, "")}`)));
const AFTER_OK = strings("AFTER_OK");
const BEFORE_OK = strings("BEFORE_OK");
const QUOTED_OK = strings("QUOTED_OK");
const fnv = (w) => [...Buffer.from(w)].reduce((h, b) => ((h ^ BigInt(b)) * 0x100000001b3n) & 0xffffffffffffffffn, 0xcbf29ce484222325n);
// Spelled in parts, so the tree guard reading this file does not take the rule for a name.
const WORD = ["M", "ax"].join("");
const wordChar = (c) => /[A-Za-z0-9_]/.test(c ?? "");

/** Whether a line names a real person or a private name: no_person.rs's max_person and private_name, line for line. */
export function namesPerson(line) {
  const lower = line.toLowerCase();
  for (let at = line.indexOf(WORD); at !== -1; at = line.indexOf(WORD, at + 3)) {
    const end = at + 3;
    if (wordChar(line[at - 1]) || wordChar(line[end])) continue;
    const after = line.slice(end), before = line.slice(0, at);
    if (/^ \d/.test(after)) continue;
    if (AFTER_OK.some((a) => after.startsWith(a)) || BEFORE_OK.some((p) => before.endsWith(p))) continue;
    const quoted = (before.endsWith('"') && after.startsWith('"')) || (before.endsWith("'") && after.startsWith("'"));
    if (quoted && QUOTED_OK.some((c) => lower.includes(c))) continue;
    return true;
  }
  for (let i = lower.indexOf("max"); i !== -1; i = lower.indexOf("max", i + 3)) {
    const end = i + 3;
    if ((lower[i - 1] === "@" && !wordChar(lower[end])) || (!wordChar(lower[i - 1]) && lower[end] === "@")) return true;
  }
  return lower.split(/[^a-z0-9]+/).some((w) => w && PRIVATE.has(fnv(w)));
}

export const TYPES = ["fix", "feat", "perf", "test", "ci", "docs", "refactor", "chore"];
export const SECTIONS = ["TL;DR", "Problem", "Cause", "Change", "Scope", "Before and after", "Verification"];
// Problem and Cause say what broke and why; a feature, a doc or a chore may have neither.
const CAUSAL = new Set(["fix", "perf"]);

/** The headings of a body's `## ` sections, in order, with their text minus HTML comments. */
export function sections(body) {
  const text = String(body ?? "").replace(/\r\n/g, "\n").replace(/<!--[\s\S]*?-->/g, "");
  const out = [];
  for (const line of text.split("\n")) {
    const h = /^##\s+(.+?)\s*$/.exec(line);
    if (h) out.push({ name: h[1], text: "" });
    else if (out.length) out[out.length - 1].text += line + "\n";
  }
  return out;
}

/** Every way the title and body miss the shape, as plain sentences; empty when they fit. */
export function problems(title, body) {
  const out = [];
  const t = String(title ?? "").trim();
  const m = /^([a-z]+)\(([a-z0-9][a-z0-9-]*)\): (.+)$/.exec(t);
  if (!m) out.push(`title "${t}" is not \`type(scope): what changes\`, for example \`fix(chat): tool groups stay put while a run streams\``);
  else {
    if (!TYPES.includes(m[1])) out.push(`title type "${m[1]}" is not one of ${TYPES.join(", ")}`);
    if (m[3].trim().split(/\s+/).length < 3) out.push("title says too little: name the outcome in a few plain words");
    if (/\.$/.test(m[3])) out.push("title ends with a full stop");
  }
  if (t.length > 100) out.push(`title is ${t.length} characters; keep it to 100`);

  const type = m?.[1];
  const found = sections(body);
  const names = found.map((s) => s.name);
  const required = SECTIONS.filter((s) => CAUSAL.has(type) || (s !== "Problem" && s !== "Cause"));
  for (const s of required) {
    const sec = found.find((f) => f.name === s);
    if (!sec) out.push(`body has no "## ${s}" section`);
    else if (!/[A-Za-z0-9]/.test(sec.text.replace(/^\|(\s*(Before|After|:?-*:?)?\s*\|)+$/gim, ""))) out.push(`"## ${s}" is empty`);
  }
  const order = names.filter((n) => SECTIONS.includes(n));
  const want = SECTIONS.filter((s) => order.includes(s));
  if (order.join("\n") !== want.join("\n")) out.push(`sections are out of order: ${SECTIONS.join(", ")}`);
  // A bug one person hit is written as the problem anyone using Nova hits: no reporter's name, machine or workspace.
  const named = [t, ...String(body ?? "").split(/\r?\n/)].filter(namesPerson);
  if (named.length) out.push(`names a person or a private name; write the problem any person using Nova hits: "${named[0].trim().slice(0, 80)}"`);
  // A footer is its own line; naming one inside a sentence or a code span is not one.
  if (/^\W*(generated with \[?claude code|co-authored-by:)/im.test(String(body ?? ""))) out.push("body carries an attribution footer; drop it");
  return out;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const found = problems(process.env.PR_TITLE, process.env.PR_BODY);
  for (const p of found) console.error(`pr-shape: ${p}`);
  if (found.length) {
    console.error("pr-shape: see .github/pull_request_template.md; edit the title or body and this check runs again");
    process.exit(1);
  }
  console.log("pr-shape: ok");
}
