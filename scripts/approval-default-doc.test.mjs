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
// docs/ARCHITECTURE.md was deleted (it restated the code and had gone stale), so it is no longer one of them.
export const DOCS = ["README.md", "docs/USING.md", "SECURITY.md"];

// Each core permission word, its `Permission` variant, and the names a doc may call it by.
export const MODES = [
  { word: "full_autonomy", variant: "FullAutonomy", mode: "Skip", names: ["full autonomy", "full access", "skip"] },
  { word: "act_then_tell", variant: "ActThenTell", mode: "Auto", names: ["auto", "act then tell"] },
  { word: "ask_first", variant: "AskFirst", mode: "Ask", names: ["ask first", "ask"] },
  { word: "read_only", variant: "ReadOnly", names: ["read only"] },
];

/// The permission a new Pilot starts at, from `PilotDefaults::default` (pilots.rs), the `permission` default
/// (settings.rs) and the mode a profile that never chose runs on, `AgentSettings::default` (router.rs). Throws when any
/// cannot be read or they disagree.
export function codeDefault(pilotsRs, settingsRs, routerRs) {
  const block = pilotsRs.match(/impl Default for PilotDefaults \{[\s\S]*?\n\}/);
  const variant = block?.[0].match(/permission:\s*Some\(Permission::(\w+)\)/)?.[1];
  const word = settingsRs.match(/fn defaults\(\)[\s\S]*?"permission":\s*"(\w+)"/)?.[1];
  const byVariant = MODES.find((m) => m.variant === variant);
  const byWord = MODES.find((m) => m.word === word);
  if (!byVariant) throw new Error(`no default permission read from pilots.rs (${variant})`);
  if (!byWord) throw new Error(`no default permission read from settings.rs (${word})`);
  if (byVariant !== byWord) throw new Error(`pilots.rs starts at ${variant}, settings.rs at ${word}`);
  const run = routerRs.match(/impl Default for AgentSettings \{[\s\S]*?permission:\s*Mode::(\w+)/)?.[1];
  if (!run) throw new Error("no starting mode read from router.rs");
  if (run !== byVariant.mode) throw new Error(`pilots.rs starts at ${variant}, router.rs runs at ${run}`);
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

test("codeDefault reads pilots.rs, settings.rs and router.rs, and fails when they disagree or are missing", () => {
  const pilots = (v) => `impl Default for PilotDefaults {\n    fn default() -> Self {\n        Self { permission: Some(Permission::${v}), }\n    }\n}\n`;
  const settings = (w) => `fn defaults() -> Value {\n    json!({ "sandbox": "local", "permission": "${w}" })\n}`;
  const router = (m) => `impl Default for AgentSettings {\n    fn default() -> Self {\n        Self {\n            permission: Mode::${m},\n        }\n    }\n}\n`;
  assert.equal(codeDefault(pilots("FullAutonomy"), settings("full_autonomy"), router("Skip")), FULL);
  assert.equal(codeDefault(pilots("AskFirst"), settings("ask_first"), router("Ask")).word, "ask_first");
  assert.throws(() => codeDefault(pilots("FullAutonomy"), settings("ask_first"), router("Skip")), /disagree|starts at/);
  assert.throws(() => codeDefault("", settings("full_autonomy"), router("Skip")), /pilots\.rs/);
  // Negative control: Settings and new Pilots say Full access while a profile that never chose runs Auto.
  assert.throws(() => codeDefault(pilots("FullAutonomy"), settings("full_autonomy"), router("Auto")), /router\.rs runs at Auto/);
  assert.throws(() => codeDefault(pilots("FullAutonomy"), settings("full_autonomy"), ""), /router\.rs/);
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
  const mode = codeDefault(read("crates/core/src/pilots.rs"), read("crates/core/src/settings.rs"), read("crates/core/src/router.rs"));
  const problems = DOCS.flatMap((d) => docProblems(d, read(d), mode));
  assert.deepEqual(problems, []);
});

test("USING.md says plainly that full autonomy signs in and enters secrets without asking", () => {
  assert.match(plain(read("docs/USING.md")), /signing in or entering a secret on the person's behalf/);
});

/// The one sentence Auto is described by (`AUTO_ASKS` in crates/core/src/approval.rs), and the lines in `text` that
/// describe Auto (a `**Auto**` table row, list item or mode in parentheses) without it.
export function autoProblems(doc, text, sentence) {
  const out = [];
  for (const line of text.split("\n")) {
    if (!/\*\*Auto\*\*\s*(\||:|\()/.test(line)) continue;
    if (!line.includes(sentence)) out.push(`${doc}: describes Auto without the one sentence: ${line.trim().slice(0, 120)}`);
  }
  return out;
}

const autoSentence = (rs) => rs.match(/pub const AUTO_ASKS: &str = "([^"]+)";/)?.[1];

test("autoProblems passes a doc that says the one sentence and fails one that says another", () => {
  const s = "Auto asks before it deletes.";
  assert.deepEqual(autoProblems("good.md", `| **Auto** | ${s} |\n- **Auto**: ${s}`, s), []);
  assert.equal(autoProblems("bad.md", "| **Auto** | Reads and known-safe commands run. |", s).length, 1);
  assert.equal(autoProblems("bad.md", "Modes: **Auto** (reads run; the rest asks)", s).length, 1);
  assert.equal(autoSentence('pub const AUTO_ASKS: &str = "Auto asks before x.";'), "Auto asks before x.");
});

test("every doc that describes Auto says the core's one sentence", () => {
  const sentence = autoSentence(read("crates/core/src/approval.rs"));
  assert.ok(sentence, "AUTO_ASKS is read from approval.rs");
  assert.deepEqual(DOCS.flatMap((d) => autoProblems(d, read(d), sentence)), []);
});
