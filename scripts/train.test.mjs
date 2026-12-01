// Run: node --test scripts/train.test.mjs
// Covers scripts/train.mjs: branch priority ordering, conflict-skipping merge, and bisection on fake repos.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { bisectBatch, blame, discoverCandidates, mergeCandidates, mergeInOrder, orderBranches } from "./train.mjs";

const tmp = (p) => fs.mkdtempSync(path.join(os.tmpdir(), p));

test("orderBranches puts base-red fix/* first, fast non-native second, native last", () => {
  const ordered = orderBranches([
    { branch: "feat/ui", native: true },
    { branch: "feat/scripts", native: false },
    { branch: "fix/main-reds", native: true },
    { branch: "feat/core", native: false },
  ]);
  assert.deepEqual(ordered.map((c) => c.branch), ["fix/main-reds", "feat/scripts", "feat/core", "feat/ui"]);
});

test("bisectBatch isolates one failing branch and preserves all green branches", async () => {
  const calls = [];
  const res = await bisectBatch(["a", "b", "bad", "d"], async (sub) => {
    calls.push(sub.join(","));
    return !sub.includes("bad");
  });
  assert.deepEqual(res, { passed: ["a", "b", "d"], failed: ["bad"] });
  assert.ok(calls.includes("a,b,d"), "final green combination is verified together");
  // All-green batch runs exactly once.
  let n = 0;
  assert.deepEqual(await bisectBatch(["x", "y"], async () => { n++; return true; }), { passed: ["x", "y"], failed: [] });
  assert.equal(n, 1);
  // Interaction failure: two branches green alone, red together -> keeps one cleanly.
  const inter = await bisectBatch(["p", "q"], async (sub) => !(sub.includes("p") && sub.includes("q")));
  assert.equal(inter.passed.length, 1);
  assert.equal(inter.failed.length, 1);
});

test("mergeCandidates merges clean branches and skips conflicting ones without poisoning the tree", (t) => {
  const dir = tmp("train-git-");
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const git = (...a) => { const r = spawnSync("git", ["-C", dir, ...a], { encoding: "utf8", windowsHide: true }); assert.equal(r.status, 0, r.stderr); return r.stdout.trim(); };
  git("init", "-q", "-b", "main");
  // The repo carries its own identity, so mergeCandidates' merge commits work on a machine with none (the PC runner).
  git("config", "user.name", "t"); git("config", "user.email", "t@e");
  // Bytes as written: a machine-wide core.autocrlf (the PC's) would check the merge out with CRLF.
  git("config", "core.autocrlf", "false");
  fs.writeFileSync(path.join(dir, "shared.txt"), "base\n");
  git("add", "shared.txt"); git("commit", "-q", "-m", "base");
  const base = git("rev-parse", "HEAD");
  git("update-ref", "refs/remotes/origin/main", base);

  git("checkout", "-q", "-b", "feat/a", base);
  fs.writeFileSync(path.join(dir, "shared.txt"), "from-a\n");
  git("add", "shared.txt"); git("commit", "-q", "-m", "a");

  git("checkout", "-q", "-b", "feat/conflict", base);
  fs.writeFileSync(path.join(dir, "shared.txt"), "from-conflict\n");
  git("add", "shared.txt"); git("commit", "-q", "-m", "conflict");

  git("checkout", "-q", "-b", "feat/b", base);
  fs.mkdirSync(path.join(dir, "native"), { recursive: true });
  fs.writeFileSync(path.join(dir, "native", "x.rs"), "fn x() {}\n");
  git("add", "native/x.rs"); git("commit", "-q", "-m", "b");

  const cands = discoverCandidates(dir, "origin/main");
  assert.deepEqual(cands.map((c) => [c.branch, c.native]), [["feat/a", false], ["feat/conflict", false], ["feat/b", true]]);

  const res = mergeCandidates(dir, base, ["feat/a", "feat/conflict", "feat/b"]);
  assert.deepEqual(res.merged, ["feat/a", "feat/b"]);
  assert.deepEqual(res.skipped, [{ branch: "feat/conflict", reason: "merge conflict" }]);
  assert.equal(fs.readFileSync(path.join(dir, "shared.txt"), "utf8"), "from-a\n");
  assert.ok(fs.existsSync(path.join(dir, "native", "x.rs")));
});

test("mergeCandidates calls only a conflict a conflict and names any other refusal", () => {
  const out = { "feat/c": { code: 1, out: "CONFLICT (content): Merge conflict in shared.txt\nAutomatic merge failed; fix conflicts and then commit the result.", err: "" },
    "feat/who": { code: 128, out: "", err: "Committer identity unknown\n\n*** Please tell me who you are." } };
  const runGit = (args) => (args[0] === "merge" && out[args.at(-1)]) || { code: 0, out: "", err: "" };
  const res = mergeCandidates("/r", "b", ["feat/ok", "feat/c", "feat/who"], runGit);
  assert.deepEqual(res.merged, ["feat/ok"]);
  assert.deepEqual(res.skipped, [{ branch: "feat/c", reason: "merge conflict" }, { branch: "feat/who", reason: "merge failed: Committer identity unknown" }]);
});

// `train.mjs gate` (Nov 27 2026: one gate for many lanes): merge in order, stop on the first conflict naming that lane and
// its files, and say whose files a red check names. It never pushes or merges anything.
test("mergeInOrder merges lanes in order and stops at the first conflict, naming the lane and the file", (t) => {
  const dir = tmp("train-order-");
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const git = (...a) => { const r = spawnSync("git", ["-C", dir, ...a], { encoding: "utf8", windowsHide: true }); assert.equal(r.status, 0, r.stderr); return r.stdout.trim(); };
  git("init", "-q", "-b", "main"); git("config", "user.name", "t"); git("config", "user.email", "t@e"); git("config", "core.autocrlf", "false");
  fs.writeFileSync(path.join(dir, "shared.txt"), "base\n"); git("add", "shared.txt"); git("commit", "-q", "-m", "base");
  const base = git("rev-parse", "HEAD");
  const lane = (name, file, text) => { git("checkout", "-q", "-b", name, base); fs.writeFileSync(path.join(dir, file), text); git("add", file); git("commit", "-q", "-m", name); };
  lane("lane/a", "a.txt", "a\n"); lane("lane/b", "shared.txt", "b\n"); lane("lane/c", "shared.txt", "c\n"); lane("lane/d", "d.txt", "d\n");
  git("checkout", "-q", "--detach", base);
  const r = mergeInOrder(dir, base, ["lane/a", "lane/b", "lane/c", "lane/d"]);
  assert.deepEqual(r.merged, ["lane/a", "lane/b"]);
  assert.deepEqual(r.stopped, { branch: "lane/c", reason: "merge conflict", files: ["shared.txt"] });
  assert.equal(git("status", "--porcelain"), "", "the conflict is aborted, the tree is clean");
  const clean = mergeInOrder(dir, base, ["lane/a", "lane/d"]);
  assert.deepEqual([clean.merged, clean.stopped], [["lane/a", "lane/d"], null], "control: no conflict, every lane merged");
});

test("blame names the lane whose files a red check's log names, and no lane for a file nobody touched", () => {
  const lanes = { "lane/core": ["crates/core/src/approval.rs"], "lane/ui": ["native/scenes/src/chat/real.rs", "native/scenes/src/chat/turn.rs"] };
  const packages = { "sequence-core": "crates/core", "nova-scenes": "native/scenes", "seq-peer": "crates/seq-peer" };
  assert.deepEqual(blame("error[E0308]: mismatched types\n --> crates/core/src/approval.rs:41:9", lanes, packages), ["lane/core"]);
  assert.deepEqual(blame("        FAIL [   0.283s] ( 310/1216) nova-scenes chat::real::tests::a_pick", lanes, packages), ["lane/ui"], "a red test's package");
  assert.deepEqual(blame("--> crates/seq-peer/src/lib.rs:3:1\n        FAIL [ 1s] (1/2) seq-peer tests::x", lanes, packages), [], "control: no lane touched it");
  assert.deepEqual(blame("FAIL nova-scenes x\n --> crates/core/src/approval.rs:1:1", lanes, packages), ["lane/core", "lane/ui"]);
});
