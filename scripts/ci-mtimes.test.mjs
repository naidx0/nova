// Run: node --test scripts/ci-mtimes.test.mjs
// scripts/ci-mtimes.mjs: a restored target dir rebuilds exactly the files changed since the commit it was built from, and
// trusts nothing when it cannot tell.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { restore, stamp, STAMP, OLD } from "./ci-mtimes.mjs";

function repo() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ci-mtimes-"));
  const git = (...a) => {
    const r = spawnSync("git", ["-C", dir, ...a], { encoding: "utf8", windowsHide: true, env: { ...process.env, GIT_AUTHOR_NAME: "t", GIT_AUTHOR_EMAIL: "t@mail.test", GIT_COMMITTER_NAME: "t", GIT_COMMITTER_EMAIL: "t@mail.test" } });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  git("init", "-q");
  const write = (f, s) => { fs.mkdirSync(path.dirname(path.join(dir, f)), { recursive: true }); fs.writeFileSync(path.join(dir, f), s); };
  return { dir, git, write, target: path.join(dir, "target"), mtime: (f) => fs.statSync(path.join(dir, f)).mtimeMs };
}

test("files the built commit shares with HEAD are dated back; changed and added files are new; the stamp is used up", () => {
  const r = repo();
  try {
    r.write("crates/a/src/lib.rs", "a"); r.write("crates/b/src/lib.rs", "b"); r.write("vendor/gpui/src/lib.rs", "g");
    r.git("add", "-A"); r.git("commit", "-qm", "one");
    assert.equal(stamp(r.dir, r.target), r.git("rev-parse", "HEAD"));
    r.write("crates/b/src/lib.rs", "b2"); r.write("crates/c/src/lib.rs", "c");
    r.git("add", "-A"); r.git("commit", "-qm", "two");
    const now = new Date();
    const got = restore(r.dir, r.target, now);
    assert.deepEqual({ kind: got.kind, changed: got.changed, old: got.old }, { kind: "dated", changed: 2, old: 2 });
    assert.equal(r.mtime("crates/a/src/lib.rs"), OLD.getTime());
    assert.equal(r.mtime("vendor/gpui/src/lib.rs"), OLD.getTime());
    for (const f of ["crates/b/src/lib.rs", "crates/c/src/lib.rs"]) assert.equal(Math.round(r.mtime(f) / 1000), Math.round(now.getTime() / 1000), f);
    assert.equal(fs.existsSync(path.join(r.target, STAMP)), false, "a build that fails next saves no stamp");
  } finally { fs.rmSync(r.dir, { recursive: true, force: true }); }
});

test("no stamp, a stamp that is not a commit, or a commit git cannot reach: nothing is dated, so every local crate rebuilds", () => {
  const r = repo();
  try {
    r.write("src/lib.rs", "x"); r.git("add", "-A"); r.git("commit", "-qm", "one");
    const before = r.mtime("src/lib.rs");
    assert.equal(restore(r.dir, r.target).kind, "no-stamp");
    fs.mkdirSync(r.target, { recursive: true });
    fs.writeFileSync(path.join(r.target, STAMP), "not a sha\n");
    assert.equal(restore(r.dir, r.target).kind, "bad-stamp");
    fs.writeFileSync(path.join(r.target, STAMP), "0123456789abcdef0123456789abcdef01234567\n");
    assert.equal(restore(r.dir, r.target).kind, "unknown-commit");
    assert.equal(r.mtime("src/lib.rs"), before, "untouched");
    assert.equal(fs.existsSync(path.join(r.target, STAMP)), false);
  } finally { fs.rmSync(r.dir, { recursive: true, force: true }); }
});
