// The factory-flow judge fails closed: only reds that main already has are accepted.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";

const SCRIPT = path.join(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, "$1")), "factory-flow.py");

function git(cwd, ...args) {
  const o = spawnSync("git", args, { cwd, encoding: "utf8", windowsHide: true });
  assert.equal(o.status, 0, o.stderr);
  return o.stdout.trim();
}

function landingRepo() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ff-land-"));
  const repo = path.join(dir, "repo");
  fs.mkdirSync(repo);
  git(repo, "init", "-q", "-b", "main");
  git(repo, "config", "user.email", "factory@example.test");
  git(repo, "config", "user.name", "Factory Test");
  fs.writeFileSync(path.join(repo, "base"), "base\n");
  git(repo, "add", "base");
  git(repo, "commit", "-qm", "base");
  const base = git(repo, "rev-parse", "HEAD");
  const candidate = path.join(dir, "candidate");
  git(repo, "worktree", "add", "-qb", "ticket-169", candidate);
  fs.writeFileSync(path.join(candidate, "landed"), "landed\n");
  git(candidate, "add", "landed");
  git(candidate, "commit", "-qm", "candidate");
  return { dir, repo, candidate, base, head: git(candidate, "rev-parse", "HEAD") };
}

function land(repo, branch) {
  return spawnSync("python3", [SCRIPT, "--land", repo, branch, "--known", path.join(os.tmpdir(), "factory-unused-known")], { encoding: "utf8", windowsHide: true });
}

function judge(report, known) {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "ff-judge-"));
  const r = path.join(d, "r.md");
  const k = path.join(d, "known.txt");
  fs.writeFileSync(r, report);
  fs.writeFileSync(k, known);
  const o = spawnSync("python3", [SCRIPT, "--judge", r, "--known", k], { encoding: "utf8", windowsHide: true });
  fs.rmSync(d, { recursive: true, force: true });
  return { code: o.status, out: o.stdout };
}

// Windows spawns no #!/bin/sh script: there a shim is node under the tool's name, whose preload runs `body` and exits.
// Node resolves its first argument as a script path; the tools' first argument is a bare subcommand, so its basename is it.
function nodeShim(dir, name, body) {
  const preload = path.join(dir, `${name}-shim.cjs`);
  fs.writeFileSync(preload, `const fs = require("fs"), path = require("path"), cp = require("child_process");\nconst args = [path.basename(process.argv[1]), ...process.argv.slice(2)];\n${body}\n`);
  const exe = path.join(dir, `${name}.exe`);
  try { fs.linkSync(process.execPath, exe); } catch { fs.copyFileSync(process.execPath, exe); }
  return { NODE_OPTIONS: `--require "${preload.replaceAll("\\", "/")}"` };
}

const row = (n, name, st) => `| ${n} | ${name} | ${st === "pass" ? 0 : 101} | 3.0 s | ${st} |`;
const head = "# Verify report\n\n| # | Step | Exit | Time | Result | Log |\n|---|---|---|---|---|---|\n";

test("green landing advances local main without contacting a remote", () => {
  const r = landingRepo();
  const gitBin = path.join(r.dir, "bin");
  fs.mkdirSync(gitBin);
  const calls = path.join(r.dir, "git-calls");
  const shim = path.join(gitBin, "git");
  fs.writeFileSync(path.join(r.dir, "known"), "");
  const realGit = spawnSync(process.platform === "win32" ? "where" : "which", ["git"], { encoding: "utf8", windowsHide: true }).stdout.split(/\r?\n/)[0].trim();
  let shimEnv = {};
  if (process.platform === "win32") {
    shimEnv = nodeShim(gitBin, "git", `fs.appendFileSync(${JSON.stringify(calls)}, args.join(" ") + "\\n");\nprocess.exit(cp.spawnSync(${JSON.stringify(realGit)}, args, { stdio: "inherit" }).status ?? 1);`);
  } else {
    fs.writeFileSync(shim, `#!/bin/sh\nprintf '%s\\n' "$*" >> "${calls}"\nexec "${realGit}" "$@"\n`);
    fs.chmodSync(shim, 0o755);
  }
  const o = spawnSync("python3", [SCRIPT, "--land", r.candidate, "ticket-169", "--known", path.join(r.dir, "known")], {
    encoding: "utf8", windowsHide: true, env: { ...process.env, ...shimEnv, PATH: `${gitBin}${path.delimiter}${process.env.PATH}` },
  });
  assert.equal(o.status, 0, o.stderr + o.stdout);
  assert.equal(git(r.repo, "rev-parse", "main"), r.head);
  assert.equal(git(r.repo, "rev-parse", "ticket-169"), r.head);
  assert.doesNotMatch(fs.readFileSync(calls, "utf8"), /\b(push|fetch|pull|clone|remote|ls-remote)\b/);
  fs.rmSync(r.dir, { recursive: true, force: true });
});

test("local landing leaves main unchanged when it cannot fast-forward", () => {
  const r = landingRepo();
  fs.writeFileSync(path.join(r.repo, "main-only"), "main\n");
  git(r.repo, "add", "main-only");
  git(r.repo, "commit", "-qm", "main diverged");
  const diverged = git(r.repo, "rev-parse", "main");
  const o = land(r.candidate, "ticket-169");
  assert.notEqual(o.status, 0);
  assert.match(o.stdout + o.stderr, /fast-forward|main moved/);
  assert.equal(git(r.repo, "rev-parse", "main"), diverged);
  assert.equal(git(r.repo, "rev-parse", "ticket-169"), r.head);
  fs.rmSync(r.dir, { recursive: true, force: true });

  const c = landingRepo();
  fs.writeFileSync(path.join(c.candidate, "base"), "candidate\n");
  git(c.candidate, "add", "base");
  git(c.candidate, "commit", "-qm", "conflicting candidate");
  fs.writeFileSync(path.join(c.repo, "base"), "main\n");
  git(c.repo, "add", "base");
  git(c.repo, "commit", "-qm", "conflicting main");
  const before = git(c.repo, "rev-parse", "main");
  const conflict = land(c.candidate, "ticket-169");
  assert.notEqual(conflict.status, 0);
  assert.match(conflict.stdout + conflict.stderr, /fast-forward|main moved/);
  assert.equal(git(c.repo, "rev-parse", "main"), before);
  fs.rmSync(c.dir, { recursive: true, force: true });
});

test("a failed cargo test step that names no failing test is red (compile error, crash, timeout)", () => {
  const o = judge(head + row("02", "cargo test -p sequence-core", "FAIL") + "\n", "");
  assert.equal(o.code, 1);
  assert.match(o.out, /unclassified/);
});

test("a failed cargo test step whose named failures are all known is green", () => {
  const rep = head + row("02", "cargo test -p sequence-core", "FAIL") + "\n\n- failed: a_known_red\n";
  const o = judge(rep, "a_known_red\n");
  assert.equal(o.code, 0, o.out);
});

test("a named failure that main does not have is red", () => {
  const rep = head + row("02", "cargo test -p sequence-core", "FAIL") + "\n\n- failed: a_new_red\n";
  const o = judge(rep, "a_known_red\n");
  assert.equal(o.code, 1);
  assert.match(o.out, /a_new_red/);
});

test("a failed guards step with no base-compared red test is red", () => {
  const o = judge(head + row("03", "guards (seq-guards)", "FAIL") + "\n", "");
  assert.equal(o.code, 1);
});

test("a failed fmt or clippy step is never accepted", () => {
  const o = judge(head + row("01", "rustfmt changed files", "FAIL") + "\n", "x\n");
  assert.equal(o.code, 1);
  assert.match(o.out, /failed:/);
});

test("a gate whose tier 2 was skipped is red even when its reds are main's", () => {
  const rep = head + "| Tiers | two; tier 2 SKIPPED: tier 1 red (rust tests, ui tsc and build) |\n" + row("04", "script tests (11 files)", "FAIL") + "\n\n| Test | Where | Step | Verdict |\n|---|---|---|---|\n| a_test | scripts/x.test.mjs | 04 | already red on base |\n";
  const o = judge(rep, "");
  assert.equal(o.code, 1);
  assert.match(o.out, /tier 2 was skipped/);
});

function boardRun(record, binDir, shimEnv = {}) {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "ff-board-"));
  const status = path.join(d, "status.json");
  fs.writeFileSync(status, JSON.stringify(record));
  const o = spawnSync("python3", [SCRIPT, "--board-dry-run", status, "--known", path.join(d, "unused"), "--seqd", "seqd"], {
    encoding: "utf8", windowsHide: true, env: { ...process.env, ...shimEnv, SEQUENCE_DATA: path.join(d, "seqd-data"), PATH: `${binDir}${path.delimiter}${process.env.PATH}` },
  });
  fs.rmSync(d, { recursive: true, force: true });
  assert.equal(o.status, 0, o.stderr);
  return JSON.parse(o.stdout);
}

function fakeSeqd(d) {
  if (process.platform === "win32") return nodeShim(d, "seqd", `fs.appendFileSync(process.env.CALLS, args.join(" ") + "\\n");\nif (args[0] + " " + args[1] === "ticket show") fs.writeSync(1, '{"status":"review"}\\n');\nprocess.exit(0);`);
  const script = path.join(d, "seqd");
  fs.writeFileSync(script, `#!/bin/sh\nprintf '%s\\n' "$*" >> "$CALLS"\nif [ "$1 $2" = "ticket show" ]; then echo '{"status":"review"}'; fi\n`);
  fs.chmodSync(script, 0o755);
  return {};
}

test("board reporter marks landed tickets done with the commit link", () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "ff-board-call-"));
  const calls = path.join(d, "calls");
  const shimEnv = fakeSeqd(d);
  const old = process.env.CALLS;
  process.env.CALLS = calls;
  const rec = boardRun({ worktree: d, board_id: "41", result: "landed", head: "abc123" }, d, shimEnv);
  process.env.CALLS = old;
  assert.equal(rec.board, "ok");
  assert.match(fs.readFileSync(calls, "utf8"), /ticket move 41 done --link commit=abc123 --repo/);
  fs.rmSync(d, { recursive: true, force: true });
});

test("board reporter fails red tickets with the gate detail", () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "ff-board-call-"));
  const calls = path.join(d, "calls");
  const shimEnv = fakeSeqd(d);
  const old = process.env.CALLS;
  process.env.CALLS = calls;
  const rec = boardRun({ worktree: d, board_id: "42", result: "red", detail: "gate failed" }, d, shimEnv);
  process.env.CALLS = old;
  assert.equal(rec.board, "ok");
  assert.match(fs.readFileSync(calls, "utf8"), /ticket fail 42 --reason gate failed/);
  fs.rmSync(d, { recursive: true, force: true });
});

test("board reporting skips a result with no board id", () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "ff-board-call-"));
  const calls = path.join(d, "calls");
  const shimEnv = fakeSeqd(d);
  const old = process.env.CALLS;
  process.env.CALLS = calls;
  const rec = boardRun({ worktree: d, result: "landed", head: "abc123" }, d, shimEnv);
  process.env.CALLS = old;
  assert.equal(rec.board, "skipped: no board id");
  assert.equal(fs.existsSync(calls), false);
  fs.rmSync(d, { recursive: true, force: true });
});

test("the flow worker source honours a <queue>.hold file (a held branch is never gated or landed)", () => {
  const src = fs.readFileSync(SCRIPT, "utf8");
  assert.match(src, /\.hold/);
  assert.match(src, /result="held"/);
});

function simplicityRun(repo, extra = "") {
  const code = `import importlib.util, json, sys\ns=importlib.util.spec_from_file_location('flow', sys.argv[1])\nm=importlib.util.module_from_spec(s); s.loader.exec_module(m)\n${extra || "print(json.dumps(m.simplicity(sys.argv[2])))"}`;
  return spawnSync("python3", ["-c", code, SCRIPT, repo], { encoding: "utf8", windowsHide: true, timeout: 10000 });
}

test("simplicity source line budget respects boundary and excludes tests", () => {
  const r = landingRepo();
  git(r.candidate, "update-ref", "refs/remotes/origin/main", r.base);
  for (const [i, ext] of ["rs", "ts", "tsx", "js", "mjs", "py"].entries()) {
    fs.writeFileSync(path.join(r.candidate, `source${i}.${ext}`), "value\n".repeat(i === 0 ? 395 : 1));
  }
  fs.mkdirSync(path.join(r.candidate, "tests"));
  fs.writeFileSync(path.join(r.candidate, "tests", "large.py"), "# test\n".repeat(500));
  fs.writeFileSync(path.join(r.candidate, "large.test.ts"), "# test\n".repeat(500));
  fs.writeFileSync(path.join(r.candidate, "test_large.py"), "# test\n".repeat(500));
  git(r.candidate, "add", ".");
  git(r.candidate, "commit", "-qm", "400 lines");
  let o = simplicityRun(r.candidate);
  assert.equal(o.status, 0, o.stderr);
  assert.deepEqual(JSON.parse(o.stdout), []);
  fs.appendFileSync(path.join(r.candidate, "source5.py"), "value\n");
  git(r.candidate, "add", ".");
  git(r.candidate, "commit", "-qm", "401 lines");
  o = simplicityRun(r.candidate);
  assert.equal(o.status, 0, o.stderr);
  assert.match(JSON.parse(o.stdout).join(" "), /401/);
  fs.rmSync(r.dir, { recursive: true, force: true });
});

test("simplicity comment budget respects boundary", () => {
  const r = landingRepo();
  git(r.candidate, "update-ref", "refs/remotes/origin/main", r.base);
  fs.writeFileSync(path.join(r.candidate, "comments.py"), "# comment\n".repeat(8));
  git(r.candidate, "add", ".");
  git(r.candidate, "commit", "-qm", "eight comments");
  let o = simplicityRun(r.candidate);
  assert.equal(o.status, 0, o.stderr);
  assert.deepEqual(JSON.parse(o.stdout), []);
  fs.appendFileSync(path.join(r.candidate, "comments.py"), "# ninth\n");
  git(r.candidate, "add", ".");
  git(r.candidate, "commit", "-qm", "nine comments");
  o = simplicityRun(r.candidate);
  assert.equal(o.status, 0, o.stderr);
  assert.match(JSON.parse(o.stdout).join(" "), /9.*comment|comment.*9/);
  fs.rmSync(r.dir, { recursive: true, force: true });
});

test("simplicity fails loudly when diff is unavailable", () => {
  const r = landingRepo();
  const o = simplicityRun(r.candidate);
  assert.notEqual(o.status, 0, o.stdout);
  assert.match(o.stderr, /diff|origin\/main/);
  fs.rmSync(r.dir, { recursive: true, force: true });
});

test("worker reports simplicity red before the gate", () => {
  const r = landingRepo();
  const bare = path.join(r.dir, "origin.git");
  git(r.repo, "clone", "-q", "--bare", r.repo, bare);
  git(r.candidate, "remote", "add", "origin", bare);
  fs.writeFileSync(path.join(r.candidate, "large.py"), "value\n".repeat(401));
  git(r.candidate, "add", ".");
  git(r.candidate, "commit", "-qm", "large");
  const queue = path.join(r.dir, "queue");
  const known = path.join(r.dir, "known");
  fs.writeFileSync(known, "");
  const code = `from pathlib import Path\nq=Path(sys.argv[3]); calls=Path(sys.argv[4]); known=sys.argv[5]\nm.autoformat=lambda *a: calls.open('a', newline='\\n').write('format\\n')\nm.prepare=lambda *a: calls.open('a', newline='\\n').write('prepare\\n')\nm.gate=lambda *a: (calls.open('a', newline='\\n').write('gate\\n') and (0, None, 0))\nm.land=lambda *a: (calls.open('a', newline='\\n').write('land\\n') and (True, 'landed'))\nm.board_report=lambda *a: (q.parent.joinpath('STOP').touch() or 'ok')\nsys.argv=['flow', str(q), '--known', known, '--target', str(q.parent / 'target')]\nm.main()`;
  const run = () => spawnSync("python3", ["-c", `import importlib.util, sys\ns=importlib.util.spec_from_file_location('flow', sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m)\n${code}`, SCRIPT, r.candidate, queue, path.join(r.dir, "calls"), known], { cwd: r.repo, encoding: "utf8", windowsHide: true, timeout: 10000 });
  fs.writeFileSync(queue, `${r.candidate} 9223 ticket-169\n`);
  let o = run();
  assert.equal(o.status, 0, o.stderr);
  let status = JSON.parse(fs.readFileSync(`${queue}.status.jsonl`, "utf8").trim());
  assert.equal(status.result, "red");
  assert.match(status.detail, /^simplicity: .*401/);
  assert.equal(fs.existsSync(path.join(r.dir, "calls")), false);
  assert.equal(git(r.repo, "rev-parse", "main"), r.base);
  fs.unlinkSync(path.join(r.dir, "STOP"));
  fs.unlinkSync(`${queue}.status.jsonl`);
  git(r.candidate, "reset", "--hard", r.head);
  fs.writeFileSync(queue, `${r.candidate} 9223 ticket-169\n`);
  o = run();
  assert.equal(o.status, 0, o.stderr);
  status = JSON.parse(fs.readFileSync(`${queue}.status.jsonl`, "utf8").trim());
  assert.equal(status.result, "landed");
  assert.equal(fs.readFileSync(path.join(r.dir, "calls"), "utf8"), "format\nprepare\ngate\nland\n");
  fs.rmSync(r.dir, { recursive: true, force: true });
});


test("UI product paths pass product-change check", () => {
  for (const [file, expected] of [["native/scenes/src/view.rs", false], ["native/kit/src/view.rs", false], ["docs/x.md", true]]) {
    const r = landingRepo();
    git(r.candidate, "update-ref", "refs/remotes/origin/main", r.base);
    const target = path.join(r.candidate, file);
    fs.mkdirSync(path.dirname(target), { recursive: true });
    fs.writeFileSync(target, "value\n");
    git(r.candidate, "add", file);
    git(r.candidate, "commit", "-qm", "change");
    const o = simplicityRun(r.candidate, "print(json.dumps(m.simplicity(sys.argv[2], 'ui')))" );
    assert.equal(o.status, 0, o.stderr);
    assert.equal(JSON.parse(o.stdout).includes("no product change"), expected);
    fs.rmSync(r.dir, { recursive: true, force: true });
  }
});

test("typed queue decisions run before the gate and exempt other tickets", () => {
  const r = landingRepo();
  const bare = path.join(r.dir, "origin.git");
  git(r.repo, "clone", "-q", "--bare", r.repo, bare);
  git(r.candidate, "remote", "add", "origin", bare);
  const decision = path.join(r.candidate, "docs/factory/proposals/decision.md");
  fs.mkdirSync(path.dirname(decision), { recursive: true });
  fs.writeFileSync(decision, "decision\n");
  git(r.candidate, "add", "docs/factory/proposals/decision.md");
  git(r.candidate, "commit", "-qm", "decision");
  const queue = path.join(r.dir, "queue");
  const known = path.join(r.dir, "known");
  const calls = path.join(r.dir, "calls");
  fs.writeFileSync(known, "");
  const code = `import importlib.util, sys
from pathlib import Path
s=importlib.util.spec_from_file_location('flow', sys.argv[1]); m=importlib.util.module_from_spec(s); s.loader.exec_module(m)
q=Path(sys.argv[3]); calls=Path(sys.argv[4]); known=sys.argv[5]
m.autoformat=lambda *a: calls.open('a', newline='\\n').write('format\\n')
m.prepare=lambda *a: calls.open('a', newline='\\n').write('prepare\\n')
m.gate=lambda *a: (calls.open('a', newline='\\n').write('gate\\n') and (0, None, 0))
m.judge=lambda *a: (True, 'ok', [])
m.land=lambda *a: (calls.open('a', newline='\\n').write('land\\n') and (True, 'landed'))
m.board_report=lambda *a: (q.parent.joinpath('STOP').touch() or 'ok')
sys.argv=['flow', str(q), '--known', known, '--target', str(q.parent / 'target')]
m.main()`;
  for (const [suffix, red, board] of [["type=ui", true, false], ["board-1 type=backend", false, true], ["type=docs", false, false], ["board-1", false, true], ["", false, false]]) {
    fs.writeFileSync(queue, `${r.candidate} 9833 ticket-169 ${suffix}\n`);
    const o = spawnSync("python3", ["-c", code, SCRIPT, r.candidate, queue, calls, known], { cwd: r.repo, encoding: "utf8", windowsHide: true, timeout: 10000 });
    assert.equal(o.status, 0, o.stderr);
    const status = JSON.parse(fs.readFileSync(`${queue}.status.jsonl`, "utf8").trim());
    assert.equal(status.result, red ? "red" : "landed");
    assert.equal(status.detail.includes("no product change"), red);
    assert.equal(status.board_id, board ? "board-1" : undefined);
    assert.equal(fs.existsSync(calls), !red);
    if (!red) assert.equal(fs.readFileSync(calls, "utf8"), "format\nprepare\ngate\nland\n");
    fs.rmSync(calls, { force: true });
    fs.unlinkSync(path.join(r.dir, "STOP"));
    fs.unlinkSync(`${queue}.status.jsonl`);
  }
  fs.writeFileSync(queue, `${r.candidate} 9833 ticket-169 type=invalid\n`);
  const o = spawnSync("python3", ["-c", code, SCRIPT, r.candidate, queue, calls, known], { cwd: r.repo, encoding: "utf8", windowsHide: true, timeout: 10000 });
  assert.notEqual(o.status, 0);
  assert.match(o.stderr, /type/);
  fs.rmSync(r.dir, { recursive: true, force: true });
});
