// Run: node --test scripts/authorship.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { BOT, strip, problem } from "./authorship.mjs";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "authorship.mjs");

test("strip drops co-author trailers and agent attribution lines, any case, and keeps the rest", () => {
  const msg = "Fix the thing\n\nWhy it broke.\n\nCo-Authored-By: Devin <158243242+devin-ai-integration[bot]@users.noreply.github.com>\nco-authored-by: Claude <noreply@anthropic.com>\nGenerated with [Devin](https://devin.ai)\n🤖 Generated with [Claude Code](https://claude.com/claude-code)\n";
  assert.equal(strip(msg), "Fix the thing\n\nWhy it broke.\n");
  assert.equal(strip("Generated with the brand script\n"), "Generated with the brand script\n", "an ordinary sentence stays");
});

test("BOT names the agent identities seen on main and none of the maintainer's", () => {
  for (const who of ["Devin <158243242+devin-ai-integration[bot]@users.noreply.github.com>", "Devin <devin@example.com>", "Cursor Agent <cursoragent@cursor.com>", "github-actions[bot] <x@users.noreply.github.com>"]) assert.ok(BOT.test(who), who);
  for (const who of ["devuser <you@mail.test>", "Sam Doe <you@mail.test>", "devuser <naidx0@users.noreply.github.com>"]) assert.ok(!BOT.test(who), who);
});

test("problem names each fault and passes a clean commit", () => {
  assert.equal(problem({ author: "devuser <you@mail.test>", message: "x\n" }), null);
  assert.match(problem({ author: "Devin <devin@example.com>", message: "x\n" }), /authored by Devin/);
  assert.match(problem({ author: "devuser <you@mail.test>", message: "x\n\nCo-authored-by: Devin <d@example.com>\n" }), /attribution/);
});

test("check refuses a branch with an agent commit; fix rewrites it to the maintainer's and check then passes", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "authorship-"));
  try {
    const env = { ...process.env };
    for (const k of Object.keys(env)) if (k.startsWith("GIT_")) delete env[k];
    const git = (...a) => { const r = spawnSync("git", a, { cwd: dir, env, encoding: "utf8", windowsHide: true }); assert.equal(r.status, 0, `git ${a.join(" ")}: ${r.stderr}`); return r.stdout.trim(); };
    const run = (...a) => spawnSync(process.execPath, [SCRIPT, ...a], { cwd: dir, env, encoding: "utf8", windowsHide: true });
    git("init", "-q");
    git("config", "user.name", "devuser");
    git("config", "user.email", "you@mail.test");
    git("config", "core.hooksPath", "/dev/null");
    git("commit", "-q", "--allow-empty", "-m", "base");
    const base = git("rev-parse", "HEAD");
    git("commit", "-q", "--allow-empty", "-m", "good");
    git("-c", "user.name=Devin", "-c", "user.email=devin@example.com", "commit", "-q", "--allow-empty", "-m", "agent work", "-m", "Co-Authored-By: Devin <devin@example.com>");
    assert.equal(run("check", base).status, 1, "the agent commit is refused");
    const fixed = run("fix", base);
    assert.equal(fixed.status, 0, fixed.stderr);
    assert.equal(run("check", base).status, 0, "clean after fix");
    assert.equal(git("log", "-1", "--format=%an <%ae>"), "devuser <you@mail.test>");
    assert.equal(git("log", "-1", "--format=%B"), "agent work");
    assert.equal(git("log", "-1", "--skip=1", "--format=%s"), "good", "the clean commit is kept");
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

const repo = (prefix) => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), prefix));
  const env = { ...process.env };
  for (const k of Object.keys(env)) if (k.startsWith("GIT_")) delete env[k];
  const sh = (cwd, ...a) => spawnSync("git", a, { cwd, env, encoding: "utf8", windowsHide: true });
  const git = (...a) => { const r = sh(path.join(dir, "w"), ...a); assert.equal(r.status, 0, `git ${a.join(" ")}: ${r.stderr}`); return r.stdout.trim(); };
  const run = (...a) => spawnSync(process.execPath, [SCRIPT, ...a], { cwd: path.join(dir, "w"), env, encoding: "utf8", windowsHide: true });
  sh(dir, "init", "-q", "--bare", "origin.git");
  sh(dir, "init", "-q", "-b", "main", "w");
  for (const [k, v] of [["user.name", "devuser"], ["user.email", "you@mail.test"], ["core.hooksPath", "/dev/null"]]) git("config", k, v);
  git("remote", "add", "origin", path.join(dir, "origin.git"));
  const write = (f, s) => fs.writeFileSync(path.join(dir, "w", f), s);
  return { dir, git, run, write, env };
};

// Nov 27 2026: `fix` rebased with --rebase-merges from the merge-base, which replants the lane's commits onto main's tip and
// redoes the merge: a merge resolved by hand conflicts again. A fix keeps every tree, every parent outside the range and the merge.
test("fix on a branch that merged main keeps main's commits, the merge and every tree, and only rewrites the bad commits", () => {
  const { dir, git, run, write } = repo("authorship-merge-");
  try {
    write("shared.txt", "base\n"); git("add", "shared.txt"); git("commit", "-q", "-m", "base"); git("push", "-q", "origin", "main");
    git("checkout", "-q", "-b", "lane");
    write("shared.txt", "lane\n"); git("commit", "-q", "-am", "lane edit");
    const laneEdit = git("rev-parse", "HEAD");
    write("b.txt", "b\n"); git("add", "b.txt");
    git("-c", "user.name=Devin", "-c", "user.email=devin@example.com", "commit", "-q", "-m", "agent work", "-m", "Co-Authored-By: Devin <devin@example.com>");
    git("checkout", "-q", "main"); write("shared.txt", "main\n"); git("commit", "-q", "-am", "main edit"); git("push", "-q", "origin", "main");
    const main2 = git("rev-parse", "HEAD");
    git("checkout", "-q", "lane"); git("fetch", "-q", "origin");
    assert.notEqual(spawnSync("git", ["merge", "--no-edit", "origin/main"], { windowsHide: true, cwd: path.join(dir, "w"), encoding: "utf8" }).status, 0, "the merge conflicts");
    write("shared.txt", "lane and main\n"); git("add", "shared.txt"); git("commit", "-q", "--no-edit");
    write("c.txt", "c\n"); git("add", "c.txt"); git("commit", "-q", "-m", "after the merge");
    const base = git("merge-base", "HEAD", "origin/main"), tree = git("rev-parse", "HEAD^{tree}"), count = git("rev-list", "--count", `${base}..HEAD`);
    assert.equal(run("check", base).status, 1, "control: the agent commit is refused");
    const fixed = run("fix", base);
    assert.equal(fixed.status, 0, fixed.stderr + fixed.stdout);
    assert.equal(run("check", base).status, 0, "clean after fix");
    assert.equal(git("rev-parse", "HEAD^{tree}"), tree, "the same tree");
    assert.equal(git("rev-list", "--count", `${base}..HEAD`), count, "the same commits");
    assert.equal(git("rev-parse", "HEAD~1^2"), main2, "the merge still has main's own commit as its second parent");
    assert.equal(git("rev-parse", "HEAD~1~1~1"), laneEdit, "a clean commit before the bad one keeps its sha");
    assert.equal(git("log", "-1", "--format=%an <%ae>%n%B", "HEAD~1~1"), "devuser <you@mail.test>\nagent work");
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test("fix refuses a bad commit that is already on a remote and changes nothing", () => {
  const { dir, git, run } = repo("authorship-pushed-");
  try {
    git("commit", "-q", "--allow-empty", "-m", "base"); git("push", "-q", "origin", "main");
    const base = git("rev-parse", "HEAD");
    git("checkout", "-q", "-b", "lane");
    git("commit", "-q", "--allow-empty", "-m", "agent work", "-m", "Co-authored-by: Claude <noreply@anthropic.com>");
    git("push", "-q", "origin", "lane");
    const head = git("rev-parse", "HEAD");
    const r = run("fix", base);
    assert.equal(r.status, 1);
    assert.match(r.stderr, /already on origin\/lane/);
    assert.equal(git("rev-parse", "HEAD"), head, "nothing rewritten");
    git("commit", "-q", "--allow-empty", "-m", "unpushed", "-m", "Co-authored-by: Claude <noreply@anthropic.com>");
    assert.match(run("fix", base).stderr, /already on origin\/lane/, "one published bad commit refuses the whole fix");
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

// The commit-msg hook (scripts/hooks/commit-msg, installed by setup-dev.sh): the trailer is refused when it is written, not an
// hour later at the push.
test("the commit-msg hook refuses an agent trailer or author at commit time and lets a clean commit through", () => {
  const { dir, git, write, env } = repo("authorship-hook-");
  try {
    const w = path.join(dir, "w"), hooks = path.join(dir, "hooks");
    fs.mkdirSync(path.join(w, "scripts"), { recursive: true }); fs.mkdirSync(hooks);
    fs.copyFileSync(SCRIPT, path.join(w, "scripts", "authorship.mjs"));
    fs.copyFileSync(path.join(path.dirname(SCRIPT), "hooks", "commit-msg"), path.join(hooks, "commit-msg"));
    fs.chmodSync(path.join(hooks, "commit-msg"), 0o755);
    git("config", "core.hooksPath", hooks);
    const commit = (...a) => spawnSync("git", ["commit", "-q", "--allow-empty", ...a], { windowsHide: true, cwd: w, env, encoding: "utf8" });
    const trailer = commit("-m", "work", "-m", "Co-Authored-By: Claude <noreply@anthropic.com>");
    assert.equal(trailer.status, 1, "the trailer is refused");
    assert.match(trailer.stderr, /Co-Authored-By: Claude/);
    assert.match(trailer.stderr, /COMMIT_EDITMSG/);
    const agent = spawnSync("git", ["-c", "user.name=Devin", "-c", "user.email=devin@example.com", "commit", "-q", "--allow-empty", "-m", "work"], { windowsHide: true, cwd: w, env, encoding: "utf8" });
    assert.equal(agent.status, 1, "an agent author is refused");
    assert.match(agent.stderr, /authored by Devin/);
    assert.equal(spawnSync("git", ["rev-list", "--all", "--count"], { windowsHide: true, cwd: w, encoding: "utf8" }).stdout.trim(), "0", "nothing was committed");
    assert.equal(commit("-m", "work", "-m", "# Co-authored-by in a comment is cut by git").status, 0, "negative control: a clean commit goes through");
    fs.writeFileSync(path.join(w, "scripts", "authorship.mjs"), "process.exit(9)\n");
    assert.equal(commit("-m", "older branch", "-m", "Co-authored-by: x <x@y.z>").status, 0, "a branch whose authorship.mjs has no msg mode is not held");
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test("setup-dev.sh installs the commit-msg hook into the shared hooks dir whether or not hk is there", () => {
  const src = fs.readFileSync(path.join(path.dirname(SCRIPT), "setup-dev.sh"), "utf8");
  const line = src.split("\n").find((l) => l.includes("scripts/hooks/commit-msg"));
  assert.ok(line, "setup-dev.sh copies scripts/hooks/commit-msg");
  assert.ok(!/command -v hk/.test(line), "not behind the hk check");
  assert.match(line, /--git-common-dir/);
});

test("check --push reads the pushed refs from any checkout, and never a commit a remote already holds", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "authorship-push-"));
  try {
    const env = { ...process.env };
    for (const k of Object.keys(env)) if (k.startsWith("GIT_") || k === "NOVA_PUSH_REFS" || k === "HK_TO_REF") delete env[k];
    const git = (...a) => { const r = spawnSync("git", a, { cwd: dir, env, encoding: "utf8", windowsHide: true }); assert.equal(r.status, 0, `git ${a.join(" ")}: ${r.stderr}`); return r.stdout.trim(); };
    git("init", "-q", "-b", "main");
    git("config", "user.name", "devuser");
    git("config", "user.email", "you@mail.test");
    git("config", "core.hooksPath", "/dev/null");
    git("commit", "-q", "--allow-empty", "-m", "base");
    git("update-ref", "refs/remotes/origin/main", "HEAD");
    git("switch", "-qc", "lane");
    git("commit", "-q", "--allow-empty", "-m", "work\n\nCo-authored-by: Devin <d@example.com>");
    const bad = git("rev-parse", "HEAD");
    git("switch", "-q", "main");
    const refs = path.join(dir, ".git", "nova-push-refs");
    const push = (line) => { fs.writeFileSync(refs, `${line}\n`); return spawnSync(process.execPath, [SCRIPT, "check", "--push"], { cwd: dir, env: { ...env, NOVA_PUSH_REFS: refs }, encoding: "utf8", windowsHide: true }); };
    const p = push(`refs/heads/lane ${bad} refs/heads/lane ${"0".repeat(40)}`);
    assert.equal(p.status, 1, "a lane pushed from a checkout on main is read");
    assert.match(p.stderr, /attribution/);
    git("update-ref", "refs/remotes/origin/lane", bad);
    git("switch", "-q", "lane");
    git("commit", "-q", "--allow-empty", "-m", "more");
    assert.equal(push(`refs/heads/lane ${git("rev-parse", "HEAD")} refs/heads/lane ${bad}`).status, 0, "the commit already on the remote is not read again");
    assert.equal(push(`(delete) ${"0".repeat(40)} refs/heads/lane ${bad}`).status, 0, "a delete adds nothing");
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});
