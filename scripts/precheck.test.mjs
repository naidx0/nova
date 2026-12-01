import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function fixture(t) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "precheck-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const git = (...args) => {
    const r = spawnSync("git", ["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "core.autocrlf=false", ...args], { cwd: dir, encoding: "utf8", windowsHide: true, timeout: 10000 });
    assert.equal(r.status, 0, r.stderr);
  };
  const write = (name, contents = "") => {
    fs.mkdirSync(path.dirname(path.join(dir, name)), { recursive: true });
    fs.writeFileSync(path.join(dir, name), contents);
  };
  git("init", "-q");
  for (const name of ["codemap.mjs", "precheck.mjs"]) {
    const source = path.join(root, "scripts", name);
    if (fs.existsSync(source)) write(`scripts/${name}`, fs.readFileSync(source));
  }
  write("docs/CODEMAP.md", "| `scripts/existing.mjs` | existing |\n| `crates/a/src/existing/` | existing |\n");
  write("scripts/existing.mjs");
  write("scripts/deleted.mjs");
  write("crates/a/Cargo.toml");
  write("crates/a/src/existing/mod.rs");
  write("scripts/existing-doc.mjs");
  git("add", ".");
  git("commit", "-qm", "base");
  git("update-ref", "refs/remotes/origin/main", "HEAD");
  const run = () => spawnSync(process.execPath, ["scripts/precheck.mjs"], { cwd: dir, encoding: "utf8", windowsHide: true, timeout: 10000 });
  return { dir, git, write, run };
}

test("new source units require codemap rows", (t) => {
  const { dir, git, write, run } = fixture(t);
  write("scripts/committed.mjs");
  git("add", "scripts/committed.mjs");
  git("commit", "-qm", "new script");
  write("crates/a/src/staged.rs");
  git("add", "crates/a/src/staged.rs");
  write("scripts/untracked-doc.mjs");
  write("scripts/new.test.mjs");
  write("scripts/newtool.test.mjs");
  fs.rmSync(path.join(dir, "scripts/deleted.mjs"));
  const r = run();
  assert.notEqual(r.status, 0);
  const lines = r.stdout.trim().split(/\r?\n/);
  assert.equal(lines.length, 3, r.stdout + r.stderr);
  for (const unit of ["scripts/committed.mjs", "crates/a/src/staged.rs", "scripts/untracked-doc.mjs"]) {
    assert.ok(lines.some((line) => line.includes(unit)), r.stdout + r.stderr);
  }
});

test("documented source units pass", (t) => {
  const { write, run } = fixture(t);
  write("scripts/new.mjs");
  write("crates/a/src/existing/extra.rs");
  for (const purpose of ["", "TODO: write purpose"]) {
    write("docs/CODEMAP.md", `| \`scripts/new.mjs\` | ${purpose} |\n`);
    const r = run();
    assert.notEqual(r.status, 0);
    assert.match(r.stdout, /scripts\/new\.mjs/);
  }
  write("docs/CODEMAP.md", "| `scripts/new.mjs` | owns new work |\n");
  const r = run();
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.equal(r.stdout, "");
});

test("git and codemap errors fail loudly", (t) => {
  const { dir, git, run } = fixture(t);
  git("update-ref", "-d", "refs/remotes/origin/main");
  let r = run();
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /origin\/main/);
  git("update-ref", "refs/remotes/origin/main", "HEAD");
  fs.rmSync(path.join(dir, "docs/CODEMAP.md"));
  r = run();
  assert.notEqual(r.status, 0);
  assert.match(r.stderr, /CODEMAP\.md/);
});
