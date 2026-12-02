// Run: node --test scripts/pr-shape.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { problems, sections, SECTIONS } from "./pr-shape.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const body = (fill) => SECTIONS.map((s) => `## ${s}\n\n${fill(s)}\n`).join("\n");
const full = body((s) => `${s} in words.`);

test("a fix with a type(scope) title and every section filled passes", () => {
  assert.deepEqual(problems("fix(chat): tool groups stay put while a run streams", full), []);
});

test("titles: type(scope) and a few plain words, a known type, no full stop, no vague one-word titles", () => {
  assert.match(problems("Fix stuff", full).join("\n"), /not `type\(scope\): what changes`/);
  assert.match(problems("fixes(chat): tool groups stay put", full).join("\n"), /type "fixes" is not one of/);
  assert.match(problems("fix(chat): steady", full).join("\n"), /says too little/);
  assert.match(problems("fix(chat): tool groups stay put while streaming.", full).join("\n"), /full stop/);
  assert.match(problems(`fix(chat): ${"word ".repeat(30)}end`, full).join("\n"), /keep it to 100/);
});

test("body: a missing, empty or out-of-order section is named", () => {
  assert.match(problems("fix(app): the app stays open with Preview", full.replace("## Cause", "## Why")).join("\n"), /no "## Cause"/);
  const empty = body((s) => (s === "Verification" ? "<!-- the tests you ran -->" : `${s} text.`));
  assert.match(problems("fix(app): the app stays open with Preview", empty).join("\n"), /"## Verification" is empty/);
  const table = body((s) => (s === "Before and after" ? "| Before | After |\n| --- | --- |\n|  |  |" : `${s} text.`));
  assert.match(problems("fix(app): the app stays open with Preview", table).join("\n"), /"## Before and after" is empty/);
  const swapped = full.replace("## Change", "## TEMP").replace("## Scope", "## Change").replace("## TEMP", "## Scope");
  assert.match(problems("fix(app): the app stays open with Preview", swapped).join("\n"), /out of order/);
});

test("Problem and Cause are required for fix and perf, not for a feature or a doc", () => {
  const noWhy = full.replace(/## Problem\n\nProblem in words.\n\n## Cause\n\nCause in words.\n\n/, "");
  assert.deepEqual(problems("feat(sync): threads reach every computer on the account", noWhy), []);
  assert.deepEqual(problems("docs(contributing): pull requests have one shape", noWhy), []);
  assert.match(problems("perf(chat): streaming keeps 60 frames a second", noWhy).join("\n"), /no "## Problem"/);
});

test("an attribution footer fails", () => {
  const signed = `${full}\n🤖 Generated with [Claude Code](https://claude.com/claude-code)`;
  assert.match(problems("fix(app): the app stays open with Preview", signed).join("\n"), /attribution footer/);
  assert.match(problems("fix(app): the app stays open with Preview", `${full}\nCo-Authored-By: Someone <a@b.c>`).join("\n"), /attribution footer/);
  // Naming the footer in prose (as a pull request about this check does) is not a footer.
  const named = body((s) => (s === "Change" ? "- An attribution footer (`Generated with Claude Code`, `Co-Authored-By`) fails." : `${s} text.`));
  assert.deepEqual(problems("ci(pr): every pull request has one section shape", named), []);
});

test("pull request text names no real person or private name, by the same rules as the tree's no_person guard", () => {
  const title = "fix(sync): threads reach every computer on the account";
  // The names are spelled in parts, so the tree guard reading this file does not flag the test's own cases.
  const who = ["M", "ax"].join("");
  const secret = ["zz", "private", "control"].join("");
  const say = (line) => problems(title, body((s) => (s === "Problem" ? line : `${s} text.`))).join("\n");
  // The person who reported it, by name or possessive, is a person in the text.
  assert.match(say(`${who} saw his threads missing on the other computer.`), /names a person/);
  assert.match(say(`Threads made on ${who}'s PC never reached the other one.`), /names a person/);
  assert.match(say(`Ping @${who.toLowerCase()} when it lands.`), /names a person/);
  // A private name is caught by its hash (the guard's control word stands in for one).
  assert.match(say(`Synced from ${secret} to the laptop.`), /names a person/);
  // Product words stay: Claude's plan and the reasoning level.
  assert.equal(say("A person on the Claude Max plan, at Max effort, picks Max 20x."), "");
  assert.equal(say("A `max_tokens` cap and MAX_ROWS stay as they are."), "");
  // The title counts too.
  assert.match(problems(`fix(sync): ${who}'s threads reach the Mac`, full).join("\n"), /names a person/);
});

test("the template itself has every section in order, and fails until it is filled in", () => {
  const tpl = fs.readFileSync(path.join(ROOT, ".github", "pull_request_template.md"), "utf8");
  assert.deepEqual(sections(tpl).map((s) => s.name), SECTIONS);
  const found = problems("fix(app): the app stays open with Preview", tpl);
  for (const s of SECTIONS) assert.ok(found.includes(`"## ${s}" is empty`), `the bare template's ${s} counts as empty`);
});

test("CI runs it on every pull request edit, reading the title and body from env, never in the shell line", () => {
  const wf = fs.readFileSync(path.join(ROOT, ".github", "workflows", "pr.yml"), "utf8");
  assert.match(wf, /types: \[opened, edited, reopened, synchronize\]/);
  assert.match(wf, /PR_TITLE: \$\{\{ github\.event\.pull_request\.title \}\}/);
  assert.match(wf, /PR_BODY: \$\{\{ github\.event\.pull_request\.body \}\}/);
  assert.match(wf, /run: node scripts\/pr-shape\.mjs\n/);
  // The check reads the guard's lists, so CI checks that file out beside it.
  assert.match(wf, /sparse-checkout: \|\n\s+scripts\/pr-shape\.mjs\n\s+crates\/seq-guards\/tests\/no_person\.rs\n/);
});
