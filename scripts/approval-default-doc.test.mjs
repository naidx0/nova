// The docs name the permission new Pilots start at, and it is the one crates/core starts them at.
// node --test scripts/approval-default-doc.test.mjs
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (p) => fs.readFileSync(path.join(ROOT, p), "utf8");

// The docs a person reads to learn what a Pilot asks.
export const DOCS = ["README.md", "docs/USING.md", "docs/ARCHITECTURE.md", "SECURITY.md"];

// Each core permission word, its `Permission` variant, and the names a doc may call it by.
export const MODES = [
  { word: "full_autonomy", variant: "FullAutonomy", names: ["full autonomy", "full access", "skip"] },
  { word: "act_then_tell", variant: "ActThenTell", names: ["auto", "act then tell"] },
  { word: "ask_first", variant: "AskFirst", names: ["ask first", "ask"] },
  { word: "read_only", variant: "ReadOnly", names: ["read only"] },
];

/// The permission a new Pilot starts at, from `PilotDefaults::default` (pilots.rs) and the `permission` default
/// (settings.rs). Throws when either cannot be read or the two disagree.
export function codeDefault(pilotsRs, settingsRs) {
  const block = pilotsRs.match(/impl Default for PilotDefaults \{[\s\S]*?\n\}/);
  const variant = block?.[0].match(/permission:\s*Some\(Permission::(\w+)\)/)?.[1];
  const word = settingsRs.match(/fn defaults\(\)[\s\S]*?"permission":\s*"(\w+)"/)?.[1];
  const byVariant = MODES.find((m) => m.variant === variant);
  const byWord = MODES.find((m) => m.word === word);
  if (!byVariant) throw new Error(`no default permission read from pilots.rs (${variant})`);
  if (!byWord) throw new Error(`no default permission read from settings.rs (${word})`);
  if (byVariant !== byWord) throw new Error(`pilots.rs starts at ${variant}, settings.rs at ${word}`);
  return byVariant;
}

const plain = (s) => s.replace(/[*_`]/g, "").replace(/\s+/g, " ");
const nameOf = (said) => MODES.find((m) => m.names.includes(said.trim().toLowerCase()));

/// What is wrong with `text` given the code's default `mode`: it must say "New Pilots start at <mode>", name no other
/// mode as the default, and not promise that Pilots ask first.
export function docProblems(doc, text, mode) {
  const t = plain(text);
  const out = [];
  const starts = [...t.matchAll(/new pilots start (?:at|on|in) ([a-z ]+?)(?: \(|[.,;:)])/gi)];
  if (starts.length === 0) out.push(`${doc}: never says what new Pilots start at`);
  for (const m of starts) {
    if (nameOf(m[1]) !== mode) out.push(`${doc}: says new Pilots start at "${m[1]}", the code starts them at ${mode.word}`);
  }
  for (const m of t.matchAll(/\b(full access|full autonomy|auto|ask first|ask|skip|read only) \((?:the )?default[):]/gi)) {
    if (nameOf(m[1]) !== mode) out.push(`${doc}: calls ${m[1]} the default, the code starts at ${mode.word}`);
  }
  for (const m of t.matchAll(/\bdefault(?: is|:)? (full access|full autonomy|auto|ask first|skip|read only)\b/gi)) {
    if (nameOf(m[1]) !== mode) out.push(`${doc}: calls ${m[1]} the default, the code starts at ${mode.word}`);
  }
  if (mode.word === "full_autonomy") {
    for (const m of t.matchAll(/\bpilots ask (?:before|first)\b[^.]*/gi)) out.push(`${doc}: "${m[0]}"`);
    // A new Pilot raises no card, a team workspace's admin policy can still make one ask, and Ask first asks before
    // anything but a read, not only a risky step.
    for (const m of t.matchAll(/\b(?:answer|approve) the approval cards as they come\b[^.]*/gi)) out.push(`${doc}: "${m[0]}"`);
    for (const m of t.matchAll(/\bnever stops? to ask\b[^.]*/gi)) out.push(`${doc}: "${m[0]}"`);
    for (const m of t.matchAll(/\bask first asks before a risky\b[^.]*/gi)) out.push(`${doc}: "${m[0]}"`);
  }
  return out;
}

const FULL = MODES[0];

test("codeDefault reads pilots.rs and settings.rs, and fails when they disagree or are missing", () => {
  const pilots = (v) => `impl Default for PilotDefaults {\n    fn default() -> Self {\n        Self { permission: Some(Permission::${v}), }\n    }\n}\n`;
  const settings = (w) => `fn defaults() -> Value {\n    json!({ "sandbox": "local", "permission": "${w}" })\n}`;
  assert.equal(codeDefault(pilots("FullAutonomy"), settings("full_autonomy")), FULL);
  assert.equal(codeDefault(pilots("AskFirst"), settings("ask_first")).word, "ask_first");
  assert.throws(() => codeDefault(pilots("FullAutonomy"), settings("ask_first")), /disagree|starts at/);
  assert.throws(() => codeDefault("", settings("full_autonomy")), /pilots\.rs/);
});

test("docProblems passes a doc that names the code's default and fails each planted wrong doc", () => {
  const good = "New Pilots start at full autonomy (**Full access**). Set **Ask first** and it asks.";
  assert.deepEqual(docProblems("good.md", good, FULL), []);
  // Negative controls: each wrong doc is caught.
  assert.equal(docProblems("a.md", "New Pilots start at **Ask first**.", FULL).length, 1);
  assert.equal(docProblems("b.md", "Modes: **Auto** (default: reads run).", FULL).length, 2);
  assert.equal(docProblems("c.md", "New Pilots start at Full access. Pilots ask before they touch what matters.", FULL).length, 1);
  assert.equal(docProblems("d.md", "New Pilots start at Full access. The default is Auto.", FULL).length, 1);
  assert.equal(docProblems("g.md", "New Pilots start at Full access. 4. Answer the approval cards as they come.", FULL).length, 1);
  assert.equal(docProblems("h.md", "New Pilots start at full autonomy (Full access) and never stop to ask.", FULL).length, 1);
  assert.equal(docProblems("i.md", "New Pilots start at Full access. A Pilot on Ask first asks before a risky action.", FULL).length, 1);
  // Another subject's default (what a friend's prompts may do) is not a Pilot's.
  assert.deepEqual(docProblems("f.md", "New Pilots start at Full access. Ask (the default for people you add): waits.", FULL), []);
  // The same doc is right when the code's default is Ask first.
  assert.deepEqual(docProblems("e.md", "New Pilots start at Ask first.", MODES[2]), []);
});

test("every listed doc names the permission crates/core starts new Pilots at", () => {
  const mode = codeDefault(read("crates/core/src/pilots.rs"), read("crates/core/src/settings.rs"));
  const problems = DOCS.flatMap((d) => docProblems(d, read(d), mode));
  assert.deepEqual(problems, []);
});

test("USING.md says plainly that full autonomy signs in and enters secrets without asking", () => {
  assert.match(plain(read("docs/USING.md")), /signing in or entering a secret on the person's behalf/);
});
