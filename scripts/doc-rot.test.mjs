// Doc-rot guard: backticked repo paths in live workflow/index docs must exist on disk (outside the explicit allowlist).
// node --test scripts/doc-rot.test.mjs
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const TARGET_DOCS = ["docs/WORKFLOW.md", "docs/INDEX.md", "docs/SKILL-EVALS.md"];

// Retired or illustrative paths that are intentionally cited in historical sections.
export const ALLOW = new Set([
  "scripts/drive.mjs",
  "scripts/sidecar.mjs",
  "scripts/bench*.mjs",
  "scripts/verify.test.mjs",
  "scripts/touched-rules.test.mjs",
  "scripts/codemap.test.mjs",
  "scripts/codemap.mjs",
  "scripts/diff-comments.mjs",
  "scripts/ledger.mjs",
  "scripts/batch.test.mjs",
  "tests/flows/**/*.test.mjs",
  "crates/seq-shell/src/computer",
  "crates/seq-shell/src/capture.rs",
  "crates/seq-shell",
  "tools/verify",
  "docs/ARCHITECTURE.md",
  "docs/PEER-CHATS-PLAN.md",
]);

const PATH_RE = /`((?:scripts|crates|docs|native|tools|tests|\.github)\/[A-Za-z0-9._\/-]+)`/g;

export function extractDocPaths(text) {
  const found = [];
  for (const m of text.matchAll(PATH_RE)) {
    const p = m[1].replace(/[.,:;)]+$/, "");
    if (p.includes("<") || p.includes("*") || p.endsWith("/")) continue;
    found.push(p);
  }
  return [...new Set(found)];
}

export function findDeadRefs(docMap, existsFn) {
  const dead = [];
  for (const [doc, text] of Object.entries(docMap)) {
    for (const ref of extractDocPaths(text)) {
      if (ALLOW.has(ref)) continue;
      if (!existsFn(ref)) dead.push(`${doc} -> ${ref}`);
    }
  }
  return dead;
}

test("findDeadRefs: planted dead path fails, existing and allowlisted paths pass", () => {
  const exists = (p) => p === "scripts/verify.mjs";
  assert.deepEqual(findDeadRefs({ "docs/A.md": "run `scripts/verify.mjs`" }, exists), []);
  assert.deepEqual(findDeadRefs({ "docs/A.md": "see `docs/plans/PLAN-nightly-factory.md`" }, exists), [
    "docs/A.md -> docs/plans/PLAN-nightly-factory.md",
  ]);
  assert.deepEqual(findDeadRefs({ "docs/A.md": "retired `scripts/drive.mjs`" }, exists), []);
});

test("live workflow docs have no unallowlisted dead repo paths", () => {
  const docMap = {};
  for (const rel of TARGET_DOCS) {
    const full = path.join(ROOT, rel);
    if (fs.existsSync(full)) docMap[rel] = fs.readFileSync(full, "utf8");
  }
  const dead = findDeadRefs(docMap, (p) => fs.existsSync(path.join(ROOT, p)));
  assert.deepEqual(dead, [], `Dead doc references found:\n${dead.join("\n")}`);
});
