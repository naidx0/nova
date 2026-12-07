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
import * as cache from "./ci-mtimes.mjs";

function repo() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ci-mtimes-"));
  const git = (...a) => {
    const r = spawnSync("git", ["-C", dir, ...a], { encoding: "utf8", windowsHide: true, env: { ...process.env, GIT_AUTHOR_NAME: "t", GIT_AUTHOR_EMAIL: "t@mail.test", GIT_COMMITTER_NAME: "t", GIT_COMMITTER_EMAIL: "t@mail.test" } });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  git("init", "-q");
  const write = (f, s) => { fs.mkdirSync(path.dirname(path.join(dir, f)), { recursive: true }); fs.writeFileSync(path.join(dir, f), s); };
  return { dir, git, write, target: path.join(dir, "native", "target"), mtime: (f) => fs.statSync(path.join(dir, f)).mtimeMs };
}

// A target dir as cargo leaves it: dep-info naming each crate's sources, and a build script's rerun-if-changed output.
function cargoTarget(r) {
  const abs = (f) => path.join(r.dir, f).replace(/ /g, "\\ ");
  const deps = path.join(r.target, "debug", "deps");
  fs.mkdirSync(deps, { recursive: true });
  fs.writeFileSync(path.join(deps, "a-0123456789abcdef.d"), `${path.join(deps, "liba.rlib")}: ${abs("crates/a/src/lib.rs")} ${abs("crates/a/src/my mod.rs")} /registry/serde/src/lib.rs\n\n${abs("crates/a/src/lib.rs")}:\n`);
  // cargo 1.100's build-dir layout: build/<pkg>/<hash>/out/*.d, paths relative to the workspace root (native/, as in nova).
  const out = path.join(r.target, "debug", "build", "b", "0123456789abcdef", "out");
  fs.mkdirSync(out, { recursive: true });
  fs.writeFileSync(path.join(out, "b-0123456789abcdef.d"), `${path.join(out, "b.rlib")}: ../crates/b/src/lib.rs ../crates/b/src/util.rs ../crates/c/src/lib.rs\n`);
  // A build script's output in both layouts.
  const old = path.join(r.target, "debug", "build", "gpui-fedcba9876543210");
  fs.mkdirSync(old, { recursive: true });
  fs.writeFileSync(path.join(old, "output"), "cargo:rerun-if-changed=build.rs\ncargo:rustc-cfg=x\n");
  const run = path.join(r.target, "debug", "build", "gpui", "fedcba9876543210", "run");
  fs.mkdirSync(run, { recursive: true });
  fs.writeFileSync(path.join(run, "stdout"), "cargo::rerun-if-changed=shaders\n");
}

test("what cargo checks and the built commit shares with HEAD is dated back; changed files are new; nothing else is touched", () => {
  const r = repo();
  try {
    r.write("crates/a/src/lib.rs", "a"); r.write("crates/a/src/my mod.rs", "m"); r.write("crates/b/src/lib.rs", "b"); r.write("crates/b/src/util.rs", "u");
    r.write("vendor/gpui/Cargo.toml", '[package]\nname = "gpui"\nauthors = ["x"]\n\n[dependencies]\nname = "not this"\n');
    r.write("vendor/gpui/build.rs", "fn main() {}"); r.write("vendor/gpui/shaders/sub/blit.metal", "s");
    r.write("tests/fixtures/habits/week/log.jsonl", "{}"); // read by a test at runtime, by its mtime
    r.git("add", "-A"); r.git("commit", "-qm", "one");
    assert.equal(stamp(r.dir, r.target), r.git("rev-parse", "HEAD"));
    cargoTarget(r);
    r.write("crates/b/src/lib.rs", "b2"); r.write("crates/c/src/lib.rs", "c"); r.write("vendor/gpui/shaders/sub/new.metal", "n");
    r.git("add", "-A"); r.git("commit", "-qm", "two");
    const fixture = r.mtime("tests/fixtures/habits/week/log.jsonl");
    const now = new Date();
    const got = restore(r.dir, r.target, now);
    assert.equal(got.kind, "dated");
    for (const f of ["crates/a/src/lib.rs", "crates/a/src/my mod.rs", "crates/b/src/util.rs", "vendor/gpui/build.rs", "vendor/gpui/shaders/sub/blit.metal", "vendor/gpui/shaders"]) {
      assert.equal(r.mtime(f), OLD.getTime(), `${f} is dated back`);
    }
    for (const f of ["crates/b/src/lib.rs", "crates/c/src/lib.rs", "vendor/gpui/shaders/sub/new.metal", "vendor/gpui/shaders/sub"]) {
      assert.equal(Math.round(r.mtime(f) / 1000), Math.round(now.getTime() / 1000), `${f} is new`);
    }
    assert.equal(r.mtime("tests/fixtures/habits/week/log.jsonl"), fixture, "a file cargo does not read keeps its checkout time");
    assert.equal(fs.existsSync(path.join(r.target, STAMP)), false, "a build that fails next saves no stamp");
  } finally { fs.rmSync(r.dir, { recursive: true, force: true }); }
});

test("a target over its byte cap starts cold; an at-cap target is kept and disabled incremental output is removed", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ci-cache-cap-"));
  try {
    assert.equal(typeof cache.capTarget, "function", "capTarget(target, maxBytes) is available");
    const target = path.join(dir, "target");
    assert.equal(cache.capTarget(target, 1024).kind, "empty");
    fs.mkdirSync(path.join(target, "debug", "incremental"), { recursive: true });
    fs.writeFileSync(path.join(target, "debug", "incremental", "old.rcgu.o"), "incremental");
    fs.writeFileSync(path.join(target, "debug", "artifact.rlib"), Buffer.alloc(1024));
    const stampText = "a stamp the cap preserves only for a kept target";
    const limit = 1024 + Buffer.byteLength(stampText);
    fs.writeFileSync(path.join(target, STAMP), stampText);
    assert.equal(cache.capTarget(target, limit).kind, "kept");
    assert.equal(fs.existsSync(path.join(target, "debug", "incremental")), false, "CI disables incremental builds");
    assert.equal(fs.existsSync(path.join(target, STAMP)), true, "the at-cap target and stamp stay cached");
    fs.appendFileSync(path.join(target, "debug", "artifact.rlib"), "x");
    assert.equal(cache.capTarget(target, limit).kind, "reset");
    assert.equal(fs.existsSync(target), false, "the oversized target and its stamp go, so restore cannot backdate sources for it");
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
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
