// scripts/public-audit.mjs: a planted secret fails the audit and is named; a clean tree passes; home paths, private
// emails and internal notes are listed while test domains and placeholder homes are not. Untracked files are not read.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { randomBytes } from "node:crypto";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "public-audit.mjs");

function repo(files) {
  const dir = mkdtempSync(path.join(tmpdir(), "public-audit-"));
  const git = (...a) => spawnSync("git", ["-C", dir, ...a], { encoding: "utf8", windowsHide: true });
  git("init", "-q");
  for (const [f, text] of Object.entries(files)) {
    mkdirSync(path.dirname(path.join(dir, f)), { recursive: true });
    writeFileSync(path.join(dir, f), text);
    git("add", f);
  }
  return dir;
}
const audit = (dir) => {
  const r = spawnSync(process.execPath, [SCRIPT, "--repo", dir, "--json"], { encoding: "utf8", windowsHide: true });
  return { status: r.status, out: JSON.parse(r.stdout) };
};

test("a planted secret fails the audit and is named by file and line", () => {
  // Built at run time, so this test file itself holds no key shape.
  const key = "sk-ant-" + "api03-" + randomBytes(30).toString("base64url");
  const dir = repo({ "src/a.rs": "fn main() {}\n", "src/config.rs": `const K: &str = "${key}";\n` });
  try {
    const { status, out } = audit(dir);
    assert.equal(status, 1);
    assert.deepEqual(out.secrets, [{ at: "src/config.rs:1", kind: "Anthropic key" }]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("a clean tree passes; placeholders and test domains are not listed", () => {
  const dir = repo({ "README.md": "Install to /Users/you/Applications. Mail bot@example.com or x@users.noreply.github.com.\n" });
  try {
    const { status, out } = audit(dir);
    assert.equal(status, 0);
    assert.deepEqual([out.secrets, out.homePaths, out.emails, out.internal], [[], [], [], []]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("home paths, private emails and internal notes are listed, and untracked files are not read", () => {
  const dir = repo({
    // Built at run time, so this test file itself holds no home path.
    "docs/a.md": `see ${"/Users/" + "dana"}/dev/x and ${"C:/Users/" + "dana"}/y\nmail person@gmail.com\n`,
    "HANDOFF.md": "next step\n",
    "docs/verify-reports/r1.md": "rating\n",
  });
  writeFileSync(path.join(dir, "untracked.rs"), `const K: &str = "${"gh" + "p_" + randomBytes(30).toString("hex").slice(0, 36)}";\n`);
  try {
    const { status, out } = audit(dir);
    assert.equal(status, 0, "untracked secrets are not part of what would be pushed");
    assert.deepEqual(out.homePaths, ["docs/a.md:1"]);
    assert.deepEqual(out.emails, [{ at: "docs/a.md:2", email: "person@gmail.com" }]);
    assert.deepEqual(out.internal.sort(), ["HANDOFF.md", "docs/verify-reports/r1.md"]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("a test fixture shaped like a key is counted, not failed; a real-looking PEM body still fails", () => {
  const body = randomBytes(48).toString("base64");
  const dir = repo({
    "tests/redact.rs": [
      `const A: &str = "${"sk-ant-" + "api03-abcdefghijklmnopqrstuvwxyz0123456789"}";`,
      `const B: &str = "${"gh" + "p_" + "FAKE".repeat(9)}";`,
      `const C: &str = "-----BEGIN RSA ${"PRIVATE"} KEY-----\\n{body}\\n-----END RSA PRIVATE KEY-----";`,
    ].join("\n") + "\n",
    "keys/id_rsa": `-----BEGIN RSA ${"PRIVATE"} KEY-----\n${body}\n-----END RSA PRIVATE KEY-----\n`,
  });
  try {
    const { status, out } = audit(dir);
    assert.equal(status, 1);
    assert.equal(out.fixtures, 3);
    assert.deepEqual(out.secrets, [{ at: "keys/id_rsa:1", kind: "private key block" }]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("specimens and code are not notes; an agent file is a note unless it declares itself public", () => {
  const dir = repo({
    "tests/fixtures/brain/CLAUDE.md": "fixture\n",
    "scripts/bench-tasks-team/t/solution/HANDOFF.md": "fixture\n",
    "crates/daemon/tests/handoff_files.rs": "fn t() {}\n",
    "scripts/ledger.mjs": "export {};\n",
    "AGENTS.md": "<!-- audience: public -->\n# AGENTS.md\n",
    "docs/AGENTS.md": "# private rules\n",
    "docs/LEDGER.md": "rows\n",
  });
  try {
    const { out } = audit(dir);
    assert.deepEqual(out.internal.sort(), ["docs/AGENTS.md", "docs/LEDGER.md"]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("a source folder named home, a dot folder and the fixture names are not home paths", () => {
  const dir = repo({
    "a.rs": [
      "// see native/scenes/src/pages/home/mod.rs",
      'mkdir "$P/home/.local/bin"',
      "let t = `${dir}/home/Applications/Nova.app`;",
      'let p = "/Users/sam/x"; let q = "C:\\\\Users\\\\someone\\\\y"; let r = "/home/linuxbrew/.linuxbrew";',
      'let s = "/Users/devuser/a /home/pcuser/b /Users/Alex/c /Users/owner/d";',
    ].join("\n") + "\n",
    "b.rs": `let leak = "${"/Users/" + "dana"}/x";\n`,
  });
  try {
    const { out } = audit(dir);
    assert.deepEqual(out.homePaths, ["b.rs:1"]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("the built-in agent profiles the core compiles are not notes; the rest of .claude is", () => {
  const dir = repo({ ".claude/agents/council.md": "---\nname: council\n---\n", ".claude/skills/x/SKILL.md": "x\n", ".agents/skills/x/a.tsx": "export {};\n" });
  try {
    assert.deepEqual(audit(dir).out.internal.sort(), [".agents/skills/x/a.tsx", ".claude/skills/x/SKILL.md"]);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

test("--commits reads only the new commits: a key or a real name in a message or an added line fails, naming the commit", () => {
  // Built at run time, so this file holds neither a key shape nor a name.
  const key = "sk-ant-" + "api03-" + randomBytes(30).toString("base64url");
  const name = ["M", "ax"].join("") + " saw it";
  const dir = repo({ "a.txt": `old line ${key}\n` });
  const git = (...a) => spawnSync("git", ["-C", dir, "-c", "user.name=A", "-c", "user.email=a@test.invalid", ...a], { encoding: "utf8", windowsHide: true });
  try {
    git("commit", "-qm", "base");
    const base = git("rev-parse", "HEAD").stdout.trim();
    const run = () => spawnSync(process.execPath, [SCRIPT, "--repo", dir, "--commits", base], { encoding: "utf8", windowsHide: true });
    writeFileSync(path.join(dir, "b.txt"), "a clean line\n");
    git("add", "b.txt");
    git("commit", "-qm", "clean: the key already on main is not this push's");
    assert.equal(run().status, 0, "a clean push passes, and a line already on the base is not read");
    writeFileSync(path.join(dir, "b.txt"), `a clean line\nconst K = "${key}";\n`);
    git("commit", "-qam", "adds a key");
    let r = run();
    assert.equal(r.status, 1);
    assert.match(r.stderr, /Anthropic key in b\.txt, commit [0-9a-f]{8}/);
    git("reset", "-q", "--hard", "HEAD~1");
    git("commit", "-q", "--allow-empty", "-m", `fix: what ${name}`);
    r = run();
    assert.equal(r.status, 1);
    assert.match(r.stderr, /a real name in the message of commit [0-9a-f]{8}/);
    git("reset", "-q", "--hard", "HEAD~1");
    writeFileSync(path.join(dir, "b.txt"), `// ${name}\n`);
    git("commit", "-qam", "names in a line");
    assert.match(run().stderr, /a real name in b\.txt, commit [0-9a-f]{8}/);
    // The guard's own file plants names for its controls, and seq-guards skips it and its baseline: so does this.
    git("reset", "-q", "--hard", "HEAD~1");
    mkdirSync(path.join(dir, "crates/seq-guards/tests"), { recursive: true });
    writeFileSync(path.join(dir, "crates/seq-guards/tests/no_person.rs"), `// ${name}\n`);
    git("add", "crates");
    git("commit", "-qm", "the guard's control");
    assert.equal(run().status, 0, "an added line in the guard itself is not read");
  } finally { rmSync(dir, { recursive: true, force: true }); }
});

// --push: the pre-push step. A planted repository whose remote is played by remote-tracking refs (what a push compares
// against); the ref lines are the ones git hands the hook, saved where scripts/hooks/pre-push saves them.
function pushRepo() {
  const dir = repo({ "a.txt": "base\n" });
  const git = (...a) => {
    const r = spawnSync("git", ["-C", dir, "-c", "user.name=A", "-c", "user.email=a@test.invalid", ...a], { encoding: "utf8", windowsHide: true });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  git("commit", "-qm", "base");
  git("branch", "-M", "main"); // whatever init.defaultBranch says on this machine
  git("update-ref", "refs/remotes/origin/main", "HEAD");
  const commit = (file, text, msg = `adds ${file}`) => { mkdirSync(path.dirname(path.join(dir, file)), { recursive: true }); writeFileSync(path.join(dir, file), text); git("add", file); git("commit", "-qm", msg); return git("rev-parse", "HEAD"); };
  const push = (lines, env = {}) => {
    const refs = path.join(dir, ".git", "nova-push-refs");
    writeFileSync(refs, lines.map((l) => l.join(" ")).join("\n") + "\n");
    return spawnSync(process.execPath, [SCRIPT, "--repo", dir, "--push"], { encoding: "utf8", windowsHide: true, env: { ...process.env, NOVA_PUSH_REFS: refs, ...env } });
  };
  return { dir, git, commit, push };
}
const ZERO = "0".repeat(40);
// Built at run time, so this file holds neither a key shape nor a name.
const plantKey = () => "sk-ant-" + "api03-" + randomBytes(30).toString("base64url");
const plantName = () => ["M", "ax"].join("") + " saw it";

test("--push reads every ref the push names, from any checkout, and never a commit a remote already holds", () => {
  const r = pushRepo();
  try {
    // A lane's branch pushed from a checkout on main (verify train --push does this): HEAD is clean, the branch is not.
    r.git("switch", "-qc", "lane");
    const bad = r.commit("b.txt", `const K = "${plantKey()}";\n`);
    r.git("switch", "-q", "main");
    let p = r.push([["refs/heads/lane", bad, "refs/heads/lane", ZERO]]);
    assert.equal(p.status, 1, p.stdout + p.stderr);
    assert.match(p.stderr, /Anthropic key in b\.txt, commit [0-9a-f]{8}/);
    // Several refs: the second carries it.
    r.git("switch", "-qc", "clean");
    const clean = r.commit("c.txt", "fine\n");
    assert.equal(r.push([["refs/heads/clean", clean, "refs/heads/clean", ZERO]]).status, 0, "a clean branch alone passes");
    assert.equal(r.push([["refs/heads/clean", clean, "refs/heads/clean", ZERO], ["refs/heads/lane", bad, "refs/heads/lane", ZERO]]).status, 1);
    // A tag that adds the commit.
    r.git("tag", "-a", "-m", "t", "t1", bad);
    assert.equal(r.push([["refs/tags/t1", r.git("rev-parse", "t1"), "refs/tags/t1", ZERO]]).status, 1, "a tag adds its commits");
    // A delete adds nothing.
    p = r.push([["(delete)", ZERO, "refs/heads/lane", bad]]);
    assert.equal(p.status, 0);
    assert.match(p.stdout, /the push adds no commit/);
    // Once the flagged commit is on the remote it is public already: a clean commit on top passes.
    r.git("update-ref", "refs/remotes/origin/lane", bad);
    r.git("switch", "-q", "lane");
    const next = r.commit("d.txt", "fine\n");
    p = r.push([["refs/heads/lane", next, "refs/heads/lane", bad]]);
    assert.equal(p.status, 0, p.stderr);
    // A hook installed before the refs file: hk's one ref (HK_TO_REF).
    const fallback = spawnSync(process.execPath, [SCRIPT, "--repo", r.dir, "--push"], { encoding: "utf8", windowsHide: true, env: { ...process.env, NOVA_PUSH_REFS: "", HK_TO_REF: clean } });
    assert.equal(fallback.status, 0, fallback.stderr);
  } finally { rmSync(r.dir, { recursive: true, force: true }); }
});

test("--push never prints a key, even on a line that also names a person; a key a remote's main holds is not new", () => {
  const r = pushRepo();
  try {
    const key = plantKey();
    const sha = r.commit("b.txt", `// ${plantName()}: ${key}\n`, `fix: ${plantName()} ${key}`);
    const p = r.push([["refs/heads/main", sha, "refs/heads/main", ZERO]]);
    assert.equal(p.status, 1);
    assert.match(p.stderr, /a real name in b\.txt, commit/);
    assert.match(p.stderr, /a real name in the message of commit/);
    for (let i = 0; i + 16 <= key.length; i++) assert.ok(!(p.stdout + p.stderr).includes(key.slice(i, i + 16)), "no slice of the key is printed");
    // The same key moved to another file once main holds it (a fixture the shapes take for real) passes.
    r.git("update-ref", "refs/remotes/origin/main", sha);
    const moved = r.commit("c.txt", `const K = "${key}";\n`, "moves the fixture");
    assert.equal(r.push([["refs/heads/main", moved, "refs/heads/main", sha]]).status, 0);
  } finally { rmSync(r.dir, { recursive: true, force: true }); }
});

test("--push skips what no_person skips (vendored code, binaries) and reads a merge's resolution; an unnamed file fails closed", () => {
  const r = pushRepo();
  try {
    const line = `    ${["M", "ax"].join("")},\n`;
    const vendored = r.commit("native/vendor/x/src/a.rs", line);
    assert.equal(r.push([["refs/heads/main", vendored, "refs/heads/main", ZERO]]).status, 0, "a vendored line passes, as on GitHub");
    const own = r.commit("crates/x/src/a.rs", line);
    assert.equal(r.push([["refs/heads/main", own, "refs/heads/main", ZERO]]).status, 1, "the same line in a crate does not");
    r.git("reset", "-q", "--hard", vendored);
    // A key typed into a conflict's resolution.
    r.git("switch", "-qc", "side");
    r.commit("m.txt", "side\n");
    r.git("switch", "-q", "main");
    r.commit("m.txt", "main\n");
    spawnSync("git", ["-C", r.dir, "-c", "user.name=A", "-c", "user.email=a@test.invalid", "merge", "-q", "side"], { windowsHide: true });
    writeFileSync(path.join(r.dir, "m.txt"), `${plantKey()}\n`);
    r.git("add", "m.txt");
    r.git("commit", "-qm", "merge side");
    const merge = r.git("rev-parse", "HEAD");
    r.git("update-ref", "refs/remotes/origin/main", "HEAD~1");
    r.git("update-ref", "refs/remotes/origin/side", "side");
    assert.equal(r.push([["refs/heads/main", merge, "refs/heads/main", ZERO]]).status, 1, "the merge's resolution is read");
    // A file whose name git quotes (a tab in it) is not passed unread.
    r.git("update-ref", "refs/remotes/origin/main", merge);
    const odd = r.commit("odd\tname.txt", "x\n");
    const p = r.push([["refs/heads/main", odd, "refs/heads/main", merge]]);
    assert.equal(p.status, 1);
    assert.match(p.stderr, /could not read the pushed commits/);
  } finally { rmSync(r.dir, { recursive: true, force: true }); }
});
