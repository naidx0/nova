// A pull request's title and body have one shape, so a reader gets the outcome from the title and the TL;DR and the proof
// from Before and after and Verification (.github/pull_request_template.md, CONTRIBUTING.md).
// Run: PR_TITLE=... PR_BODY=... node scripts/pr-shape.mjs   (CI: .github/workflows/pr.yml)
import { fileURLToPath } from "node:url";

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
