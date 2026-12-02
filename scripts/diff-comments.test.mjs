// Run: node --test scripts/diff-comments.test.mjs
// The warn-only comment check on a branch diff. Every case builds a real git repository in a temp dir, commits a base and a change,
// and runs scripts/diff-comments.mjs in it: the output is WARNING lines and the exit code is always 0.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "diff-comments.mjs");
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "diff-comments-test-"));
test.after(() => fs.rmSync(tmp, { recursive: true, force: true }));

const git = (cwd, ...args) => {
  const r = spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "core.autocrlf=false", ...args], { cwd, encoding: "utf8", windowsHide: true });
  assert.equal(r.status, 0, r.stderr);
  return r.stdout.trim();
};
let n = 0;
/** A repo whose base commit holds `README.md` and whose HEAD adds `files` ({ path: text }); returns the warnings and the exit code. */
function check(files, extra = []) {
  const dir = path.join(tmp, `r${n++}`);
  fs.mkdirSync(dir);
  git(dir, "init", "-q");
  fs.writeFileSync(path.join(dir, "README.md"), "base\n");
  git(dir, "add", "README.md");
  git(dir, "commit", "-q", "-m", "base");
  const base = git(dir, "rev-parse", "HEAD");
  for (const [p, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(path.join(dir, p)), { recursive: true });
    fs.writeFileSync(path.join(dir, p), text);
    git(dir, "add", p);
  }
  git(dir, "commit", "-q", "-m", "ticket 99 slice 2 " + "walk" + "through item 14 wave 6");
  const r = spawnSync(process.execPath, [SCRIPT, "--base", base, ...extra], { cwd: dir, encoding: "utf8", windowsHide: true });
  return { code: r.status, out: r.stdout, err: r.stderr, warnings: r.stdout.split(/\r?\n/).filter((l) => l.startsWith("WARNING")) };
}
const code = (k) => Array.from({ length: k }, (_, i) => `const v${i} = ${i};`);

test("a planted ticket reference in a comment is flagged with file and line, and the exit code stays 0", () => {
  const r = check({ "src/a.ts": "const a = 1;\n// fixed for ticket 94\nconst b = 2;\n" });
  assert.equal(r.code, 0);
  assert.equal(r.warnings.length, 1, r.out);
  assert.match(r.warnings[0], /src\/a\.ts:2/);
  assert.match(r.warnings[0], /ticket 94/);
});

test("slice, walkthrough item, wave and an owner date are flagged in every source extension, trailing comments included", () => {
  const cases = { "a.ts": "// slice 2\n", "b.tsx": "/* walkthrough item 14 */\n", "c.mjs": "const x = 1; // wave 6\n", "d.js": "// (owner, Oct 31)\n", "e.rs": "/// ticket 7 added this\n", "f.css": "/* wave 3 */\n" };
  const r = check(cases);
  assert.equal(r.code, 0);
  assert.equal(r.warnings.length, 6, r.out);
  for (const f of Object.keys(cases)) assert.ok(r.warnings.some((w) => w.includes(f)), f);
});

test("a clean diff is silent: a why-comment without a reference, and a reference in a string, are not flagged", () => {
  const r = check({ "src/a.ts": "// the daemon owns the lock, so the UI must not retry\nconst a = 1;\nconst name = \"ticket 94 flow\";\n" });
  assert.equal(r.code, 0);
  assert.deepEqual(r.warnings, []);
});

test("a ticket reference in a .md file is silent, and so is a reference only in the commit message", () => {
  const r = check({ "docs/NOTES.md": "# Notes\n\nTicket 94 slice 2 " + "walk" + "through item 14 (owner, Oct 31).\n" });
  assert.equal(r.code, 0);
  assert.deepEqual(r.warnings, []);
});

test("only added lines count: a reference on a line the change did not add is silent", () => {
  const dir = path.join(tmp, "existing");
  fs.mkdirSync(dir);
  git(dir, "init", "-q");
  fs.writeFileSync(path.join(dir, "a.ts"), "// old ticket 12 note\nconst a = 1;\n");
  git(dir, "add", "a.ts");
  git(dir, "commit", "-q", "-m", "base");
  const base = git(dir, "rev-parse", "HEAD");
  fs.appendFileSync(path.join(dir, "a.ts"), "const b = 2;\n");
  git(dir, "commit", "-qam", "more");
  const r = spawnSync(process.execPath, [SCRIPT, "--base", base], { cwd: dir, encoding: "utf8", windowsHide: true });
  assert.equal(r.status, 0);
  assert.equal(r.stdout.trim(), "");
});

test("a file with 40 added lines and over 25% comments warns about the ratio", () => {
  const lines = [...Array.from({ length: 15 }, (_, i) => `// why note ${i}`), ...code(25)];
  const r = check({ "src/dense.ts": lines.join("\n") + "\n" });
  assert.equal(r.code, 0);
  assert.equal(r.warnings.length, 1, r.out);
  assert.match(r.warnings[0], /src\/dense\.ts/);
  assert.match(r.warnings[0], /15 of 40/);
});

test("40 added lines at exactly 25% comments or under are silent", () => {
  const r = check({ "src/ok.ts": [...Array.from({ length: 10 }, (_, i) => `// why note ${i}`), ...code(30)].join("\n") + "\n" });
  assert.deepEqual(r.warnings, []);
});

test("a dense file under 40 added lines is silent", () => {
  const r = check({ "src/small.ts": [...Array.from({ length: 20 }, (_, i) => `// why note ${i}`), ...code(19)].join("\n") + "\n" });
  assert.deepEqual(r.warnings, []);
});

test("blank lines do not count toward the 40, and doc files and test files are skipped for the ratio", () => {
  const dense = [...Array.from({ length: 15 }, (_, i) => `// why note ${i}`), ...code(25)].join("\n") + "\n";
  const r = check({ "docs/a.md": dense, "src/a.test.ts": dense, "src/pad.ts": ["// one", "", "", ...code(30), ""].join("\n") });
  assert.deepEqual(r.warnings, []);
});

test("an unreadable base prints a note, still exits 0 and prints no WARNING", () => {
  const r = check({ "a.ts": "const a = 1;\n" }, ["--base", "no-such-ref"]);
  assert.equal(r.code, 0);
  assert.deepEqual(r.warnings, []);
  assert.match(r.out + r.err, /diff-comments: /);
});
