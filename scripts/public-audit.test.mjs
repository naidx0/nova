// scripts/public-audit.mjs: a planted secret fails the audit and is named; a clean tree passes; home paths, private
// emails and internal notes are listed while test domains and placeholder homes are not. Untracked files are not read.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { randomBytes } from "node:crypto";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { isFakeKey } from "./public-audit.mjs";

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

// --push: the pre-push step. A planted repository whose remotes are played by remote-tracking refs (what a push compares
// against); the ref lines are the ones git hands the hook, saved in a file as scripts/hooks/pre-push saves them. The
// test owns its git: no GIT_* from the caller and no hooks of the machine's.
const cleanEnv = () => Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("GIT_") && !["NOVA_PUSH_REFS", "NOVA_PUSH_REMOTE", "HK_TO_REF"].includes(k)));
function pushRepo() {
  const dir = mkdtempSync(path.join(tmpdir(), "public-push-"));
  const env = cleanEnv();
  const git = (...a) => {
    const r = spawnSync("git", ["-C", dir, "-c", "user.name=A", "-c", "user.email=a@test.invalid", "-c", "core.hooksPath=/dev/null", ...a], { encoding: "utf8", windowsHide: true, env });
    assert.equal(r.status, 0, r.stderr);
    return r.stdout.trim();
  };
  git("init", "-q", "-b", "main");
  writeFileSync(path.join(dir, "a.txt"), "base\n");
  git("add", "a.txt");
  git("commit", "-qm", "base");
  for (const r of ["origin", "priv"]) git("remote", "add", r, path.join(dir, "..", `${path.basename(dir)}-${r}.git`));
  git("update-ref", "refs/remotes/origin/main", "HEAD");
  const commit = (file, text, msg = `adds ${file}`) => { mkdirSync(path.dirname(path.join(dir, file)), { recursive: true }); writeFileSync(path.join(dir, file), text); git("add", file); git("commit", "-qm", msg); return git("rev-parse", "HEAD"); };
  const push = (lines, extra = {}) => {
    const refs = path.join(dir, ".git", "refs-for-test");
    writeFileSync(refs, lines.map((l) => l.join(" ")).join("\n") + "\n");
    return spawnSync(process.execPath, [SCRIPT, "--repo", dir, "--push"], { cwd: dir, encoding: "utf8", windowsHide: true, env: { ...env, NOVA_PUSH_REFS: refs, NOVA_PUSH_REMOTE: "origin", ...extra } });
  };
  return { dir, git, commit, push };
}
const ZERO = "0".repeat(40);
// Built at run time, so this file holds neither a key shape nor a name.
const rand = (n) => randomBytes(n * 2).toString("base64").replace(/[^A-Za-z0-9]/g, "").slice(0, n);
// A planted key must be read as real, or the push it is in passes: random characters sometimes hold a word the audit
// calls made up (0000, 1234, xxxx) or too few distinct ones (an 18-character GitLab tail under 12 failed main). Drawn
// again until the audit's own test calls it real.
const real = (make) => () => {
  for (let i = 0; i < 1000; i++) { const k = make(); if (!isFakeKey(k)) return k; }
  throw new Error("no real key in 1000 draws");
};
const plantKey = real(() => "sk-ant-" + "api03-" + randomBytes(30).toString("base64url"));
// The key shapes the CI scan knows, each made fresh per call. A private key block is judged by its body line instead.
const SHAPES = Object.fromEntries(Object.entries({
  "GitHub fine-grained token": () => "github_pat_" + rand(22) + "_" + rand(59),
  "OpenAI project or service key": () => "sk-proj-" + rand(20) + "-" + rand(20) + "_" + rand(20),
  "OpenRouter key": () => "sk-or-v1-" + randomBytes(32).toString("hex"),
  "GitLab token": () => "glpat-" + rand(20),
  "Hugging Face token": () => "hf_" + rand(34),
  "npm token": () => "npm_" + rand(36),
  "Stripe live key": () => "sk_live_" + rand(24),
}).map(([kind, make]) => [kind, real(make)]));

test("every planted key is real by construction: none of 2000 draws of each shape reads as made up", () => {
  for (const [kind, make] of Object.entries({ ...SHAPES, "Anthropic key": plantKey })) {
    for (let i = 0; i < 2000; i++) {
      const k = make();
      assert.ok(!isFakeKey(k), `${kind}: ${k.slice(0, 12)}... reads as made up`);
    }
  }
  // Control: the made-up keys the tests plant are read as made up.
  for (const k of ["sk-ant-api03-FAKEFAKEFAKEFAKEFAKEFAKE", "glpat-xxxxxxxxxxxxxxxxxxxx"]) assert.ok(isFakeKey(k), k);
});
const plantName = () => ["M", "ax"].join("") + " saw it";
const newBranch = (sha) => [["refs/heads/main", sha, "refs/heads/main", ZERO]];

test("--push reads every ref the push names, from any checkout, and never a commit the pushed remote already holds", () => {
  const r = pushRepo();
  try {
    // A lane's branch pushed from a checkout on main (verify train --push does this): HEAD is clean, the branch is not.
    r.git("switch", "-qc", "lane");
    const bad = r.commit("b.txt", `const K = "${plantKey()}";\n`);
    r.git("switch", "-q", "main");
    let p = r.push([["refs/heads/lane", bad, "refs/heads/lane", ZERO]]);
    assert.equal(p.status, 1, p.stdout + p.stderr);
    assert.match(p.stderr, /Anthropic key in b\.txt, commit [0-9a-f]{8}, line 1/);
    // Several refs: the second carries it.
    r.git("switch", "-qc", "clean");
    const clean = r.commit("c.txt", "fine\n");
    assert.equal(r.push([["refs/heads/clean", clean, "refs/heads/clean", ZERO]]).status, 0, "a clean branch alone passes");
    assert.equal(r.push([["refs/heads/clean", clean, "refs/heads/clean", ZERO], ["refs/heads/lane", bad, "refs/heads/lane", ZERO]]).status, 1);
    // A tag that adds the commit, and a tag whose own message holds a key.
    r.git("tag", "-a", "-m", "t", "t1", bad);
    assert.equal(r.push([["refs/tags/t1", r.git("rev-parse", "t1"), "refs/tags/t1", ZERO]]).status, 1, "a tag adds its commits");
    r.git("update-ref", "refs/remotes/origin/clean", clean);
    r.git("tag", "-a", "-m", `release ${plantKey()}`, "t2", clean);
    p = r.push([["refs/tags/t2", r.git("rev-parse", "t2"), "refs/tags/t2", ZERO]]);
    assert.equal(p.status, 1, "a tag's message is read");
    assert.match(p.stderr, /in the message of tag [0-9a-f]{8}, line 1/);
    // A delete adds nothing.
    p = r.push([["(delete)", ZERO, "refs/heads/lane", bad]]);
    assert.equal(p.status, 0);
    assert.match(p.stdout, /the push adds no commit/);
    // Once the flagged commit is on the pushed remote it is public already: a clean commit on top passes.
    r.git("switch", "-q", "lane");
    const next = r.commit("d.txt", "fine\n");
    assert.equal(r.push([["refs/heads/lane", next, "refs/heads/lane", bad]]).status, 0, "the ref's old value on the remote is held");
    // A ref line git did not write, or a sha git does not have, refuses.
    assert.match(r.push([["refs/heads/lane", "not-a-sha", "refs/heads/lane", ZERO]]).stderr, /could not read the pushed commits.*a pushed ref line git did not write/);
    assert.equal(r.push([["refs/heads/lane", "f".repeat(40), "refs/heads/lane", ZERO]]).status, 1, "a git error refuses");
  } finally { rmSync(r.dir, { recursive: true, force: true }); }
});

test("--push from a hook that gives only the first ref (an older hook copy) refuses and names the command that installs the current one", () => {
  const r = pushRepo();
  try {
    const clean = r.commit("c.txt", "fine\n");
    const p = spawnSync(process.execPath, [SCRIPT, "--repo", r.dir, "--push"], { cwd: r.dir, encoding: "utf8", windowsHide: true, env: { ...cleanEnv(), HK_TO_REF: clean } });
    assert.equal(p.status, 1, "even a clean first ref: the others are not seen");
    assert.ok(p.stderr.includes('cp scripts/hooks/pre-push "$(git rev-parse --git-common-dir)/hooks/pre-push"'), p.stderr);
  } finally { rmSync(r.dir, { recursive: true, force: true }); }
});

test("--push counts only what the pushed remote holds: another remote, a private mirror, proves nothing", () => {
  const r = pushRepo();
  try {
    const key = plantKey();
    r.git("switch", "-qc", "feat");
    const bad = r.commit("b.txt", `${key}\n`);
    r.git("update-ref", "refs/remotes/priv/feat", bad);
    assert.equal(r.push([["refs/heads/feat", bad, "refs/heads/feat", ZERO]]).status, 1, "held by priv, pushed to origin: read");
    assert.equal(r.push([["refs/heads/feat", bad, "refs/heads/feat", ZERO]], { NOVA_PUSH_REMOTE: "priv" }).status, 0, "control: pushed to priv, which holds it");
    // A key only priv's main holds, moved into a new file and pushed to origin, is new there.
    r.git("switch", "-q", "main");
    r.git("update-ref", "refs/remotes/priv/main", bad);
    const moved = r.commit("c.txt", `${key}\n`);
    assert.equal(r.push(newBranch(moved)).status, 1, "priv's main is not origin's");
    r.git("update-ref", "refs/remotes/origin/main", bad);
    assert.equal(r.push([["refs/heads/main", moved, "refs/heads/main", bad]]).status, 0, "control: origin's main holds it");
    // A push by URL: no tracking refs count, only the ref's old value.
    assert.equal(r.push([["refs/heads/main", moved, "refs/heads/main", ZERO]], { NOVA_PUSH_REMOTE: "https://example.invalid/x.git" }).status, 1);
  } finally { rmSync(r.dir, { recursive: true, force: true }); }
});

test("--push never prints any part of a line: a name beside a token of a shape it does not know shows only where", () => {
  const r = pushRepo();
  try {
    const token = "zq_" + rand(40);
    const key = plantKey();
    const sha = r.commit("b.txt", `x\n// ${plantName()}: ${token} ${key}\n`, `fix: ${plantName()} ${token}`);
    const p = r.push(newBranch(sha));
    assert.equal(p.status, 1);
    assert.match(p.stderr, /a real name in b\.txt, commit [0-9a-f]{8}, line 2/);
    assert.match(p.stderr, /a real name in the message of commit [0-9a-f]{8}, line 1/);
    const said = p.stdout + p.stderr;
    for (const secret of [token, key]) for (let i = 0; i + 8 <= secret.length; i++) assert.ok(!said.includes(secret.slice(i, i + 8)), "no 8-character slice is printed");
    // The same key moved to another file once origin's main holds it (a fixture the shapes take for real) passes.
    r.git("update-ref", "refs/remotes/origin/main", sha);
    const moved = r.commit("c.txt", `const K = "${key}";\n`, "moves the fixture");
    assert.equal(r.push([["refs/heads/main", moved, "refs/heads/main", sha]]).status, 0);
  } finally { rmSync(r.dir, { recursive: true, force: true }); }
});

test("--push reads every key shape the CI scan knows, and passes the made-up ones", () => {
  const shapes = {
    ...SHAPES,
    "private key block": () => `"private_key": "-----BEGIN ${"PRIVATE"} KEY-----\\n${randomBytes(48).toString("base64")}\\n"`,
  };
  const r = pushRepo();
  try {
    for (const [kind, make] of Object.entries(shapes)) {
      const sha = r.commit("k.txt", `${make()}\n`);
      const p = r.push(newBranch(sha));
      assert.equal(p.status, 1, kind);
      assert.ok(p.stderr.includes(`${kind} in k.txt`), `${kind}: ${p.stderr}`);
      r.git("update-ref", "refs/remotes/origin/main", sha);
    }
    // An encrypted block: its next line says so.
    let sha = r.commit("e.pem", `-----BEGIN RSA ${"PRIVATE"} KEY-----\nProc-Type: 4,ENCRYPTED\n`);
    assert.equal(r.push(newBranch(sha)).status, 1, "an encrypted block");
    r.git("update-ref", "refs/remotes/origin/main", sha);
    // Every key on a line: a made-up one first does not hide a real one after it.
    sha = r.commit("f.txt", `"sk-ant-api03-FAKEFAKEFAKEFAKEFAKEFAKE" "${plantKey()}"\n`);
    assert.equal(r.push(newBranch(sha)).status, 1, "the second key on the line");
    r.git("update-ref", "refs/remotes/origin/main", sha);
    // Made-up values of each shape pass.
    sha = r.commit("g.txt", ["github_pat_" + "x".repeat(60), "hf_" + "EXAMPLE".repeat(5), "npm_" + "0".repeat(36), "sk_live_" + "1234".repeat(6), `-----BEGIN ${"PRIVATE"} KEY-----`].join("\n") + "\n");
    assert.equal(r.push(newBranch(sha)).status, 0, "fixtures pass");
  } finally { rmSync(r.dir, { recursive: true, force: true }); }
});

test("--push reads keys in every added line; only the name rule skips what no_person skips", () => {
  const r = pushRepo();
  try {
    const nameLine = `    ${["M", "ax"].join("")},\n`;
    const vendored = r.commit("native/vendor/x/src/a.rs", nameLine);
    assert.equal(r.push(newBranch(vendored)).status, 0, "a vendored name line passes, as on GitHub");
    const locked = r.commit("x/Cargo.lock", nameLine);
    assert.equal(r.push(newBranch(locked)).status, 0, "a name in a .lock file passes too");
    const own = r.commit("crates/x/src/a.rs", nameLine);
    assert.equal(r.push(newBranch(own)).status, 1, "the same line in a crate does not");
    r.git("reset", "-q", "--hard", locked);
    r.git("update-ref", "refs/remotes/origin/main", locked);
    writeFileSync(path.join(r.dir, ".gitattributes"), "*.cfg binary\n");
    r.git("add", ".gitattributes");
    r.git("commit", "-qm", "attributes");
    r.git("update-ref", "refs/remotes/origin/main", "HEAD");
    for (const [file, text] of [["site/dist/app.js", `k="${plantKey()}"\n`], ["crates/x/gen/k.rs", `${plantKey()}\n`], ["native/vendor/y/k.rs", `${plantKey()}\n`], ["Cargo2.lock", `${plantKey()}\n`], ["t/node_modules/p/i.js", `${plantKey()}\n`], ["notes.txt", `a\0b\n${plantKey()}\n`], ["x.cfg", `${plantKey()}\n`]]) {
      const base = r.git("rev-parse", "HEAD");
      const sha = r.commit(file, text);
      const p = r.push([["refs/heads/main", sha, "refs/heads/main", base]]);
      assert.equal(p.status, 1, `${file}: ${p.stdout}${p.stderr}`);
      assert.ok(p.stderr.includes(`Anthropic key in ${file}, commit`), `${file}: ${p.stderr}`);
      r.git("reset", "-q", "--hard", base);
    }
  } finally { rmSync(r.dir, { recursive: true, force: true }); }
});

test("--push reads a merge's resolution, refuses a merge of more than two, reads any file name, and fails closed on one it cannot", () => {
  const r = pushRepo();
  try {
    // A key typed into a conflict's resolution.
    r.git("switch", "-qc", "side");
    r.commit("m.txt", "side\n");
    r.git("switch", "-q", "main");
    r.commit("m.txt", "main\n");
    spawnSync("git", ["-C", r.dir, "-c", "user.name=A", "-c", "user.email=a@test.invalid", "merge", "-q", "side"], { windowsHide: true, env: cleanEnv() });
    writeFileSync(path.join(r.dir, "m.txt"), `${plantKey()}\n`);
    r.git("add", "m.txt");
    r.git("commit", "-qm", "merge side");
    const merge = r.git("rev-parse", "HEAD");
    r.git("update-ref", "refs/remotes/origin/main", "HEAD~1");
    r.git("update-ref", "refs/remotes/origin/side", "side");
    assert.equal(r.push(newBranch(merge)).status, 1, "the merge's resolution is read");
    r.git("update-ref", "refs/remotes/origin/main", merge);
    // A merge of three: refused, whatever it holds.
    for (const b of ["o1", "o2"]) { r.git("switch", "-qc", b, merge); r.commit(`${b}.txt`, "x\n"); r.git("update-ref", `refs/remotes/origin/${b}`, "HEAD"); }
    r.git("switch", "-q", "main");
    r.git("merge", "-q", "--no-ff", "-m", "octopus", "o1", "o2");
    assert.equal(r.git("rev-list", "--parents", "-1", "HEAD").split(" ").length, 4, "three parents");
    let p = r.push([["refs/heads/main", r.git("rev-parse", "HEAD"), "refs/heads/main", merge]]);
    assert.equal(p.status, 1);
    assert.match(p.stderr, /merges 3 branches at once/);
    r.git("reset", "-q", "--hard", merge);
    // A name with a space or outside ASCII, under any diff prefix setting, is read and named.
    r.git("config", "diff.noprefix", "true");
    const odd = r.commit("é k.txt", `${plantKey()}\n`);
    p = r.push([["refs/heads/main", odd, "refs/heads/main", merge]]);
    assert.equal(p.status, 1);
    assert.ok(p.stderr.includes("Anthropic key in é k.txt, commit"), p.stderr);
    r.git("reset", "-q", "--hard", merge);
    // A name git quotes (a tab in it) is not passed unread.
    // Build the tree directly. Both Windows and Git for Windows reject tabs in working-tree paths.
    // The content must be new or Git will report a pure rename with no added lines.
    const added = spawnSync("git", ["-C",r.dir,"hash-object","-w","--stdin"], {
      encoding:"utf8", windowsHide:true, env:cleanEnv(), input:"new line\n"
    });
    assert.equal(added.status,0,added.stderr);
    const blob = added.stdout.trim();
    const tree = spawnSync("git", ["-C",r.dir,"mktree","-z"],{
      encoding:"utf8",windowsHide:true,env:cleanEnv(),input:"100644 blob "+blob+"\todd\tname.txt\0"
    });
    assert.equal(tree.status,0,tree.stderr);
    const tab = r.git("commit-tree",tree.stdout.trim(),"-p",merge,"-m","tab in path");
    p = r.push([["refs/heads/main", tab, "refs/heads/main", merge]]);
    assert.equal(p.status, 1);
    assert.match(p.stderr, /could not read the pushed commits/);
  } finally { rmSync(r.dir, { recursive: true, force: true }); }
});

test("the guard's skip lists are read whole or not at all: a comment adds nothing, a count that disagrees throws", async () => {
  const { guardStrings } = await import("./public-audit.mjs");
  const src = 'const SKIP_DIRS: [&str; 2] = [\n    "gen", // not "src"\n    "vendor",\n];\nconst SELF: &str = "a/b.rs";\n';
  assert.deepEqual(guardStrings(src, "SKIP_DIRS"), ["gen", "vendor"]);
  assert.deepEqual(guardStrings(src, "SELF"), ["a/b.rs"]);
  assert.throws(() => guardStrings(src.replace("[&str; 2]", "[&str; 3]"), "SKIP_DIRS"), /holds 2 strings, not 3/);
  assert.throws(() => guardStrings(src.replace("const SKIP_DIRS", "static SKIP_DIRS"), "SKIP_DIRS"), /no const SKIP_DIRS/);
});

test("--push takes a key as already public only when the remote holds that same whole credential: a key block's header alone exempts nothing", () => {
  const r = pushRepo();
  try {
    const header = `-----BEGIN ${"PRIVATE"} KEY-----`;
    const body = () => randomBytes(48).toString("base64");
    const a = body(), key = plantKey();
    // The remote's main holds a bare header (as the redaction tests do), a block with body A, and a key inside a longer token.
    const held = r.commit("held.txt", `${header}\n\n${header}\n${a}\n-----END ${"PRIVATE"} KEY-----\nx${key}x\n`.replace(`x${key}x`, `${key}Z9`));
    r.git("update-ref", "refs/remotes/origin/main", held);
    const block = (b) => `${header}\n${b}\n-----END ${"PRIVATE"} KEY-----\n`;
    let sha = r.commit("new.pem", block(body()));
    let p = r.push([["refs/heads/main", sha, "refs/heads/main", held]]);
    assert.equal(p.status, 1, "a new block whose header main holds is refused");
    assert.match(p.stderr, /private key block in new\.pem, commit [0-9a-f]{8}, line 1/);
    r.git("reset", "-q", "--hard", held);
    sha = r.commit("moved.pem", block(a));
    assert.equal(r.push([["refs/heads/main", sha, "refs/heads/main", held]]).status, 0, "body A, moved, is already public");
    r.git("reset", "-q", "--hard", held);
    sha = r.commit("k.txt", `const K = "${key}";\n`);
    assert.equal(r.push([["refs/heads/main", sha, "refs/heads/main", held]]).status, 1, "a key main holds only inside a longer token is new");
  } finally { rmSync(r.dir, { recursive: true, force: true }); }
});

test("--push refuses what it does not read: a ref to a blob or a tree, a tag of a tag; no ref lines adds nothing", () => {
  const r = pushRepo();
  try {
    const sha = r.commit("c.txt", "fine\n");
    const none = r.push([]);
    assert.equal(none.status, 0, "no ref lines is an up-to-date push: it adds nothing");
    assert.match(none.stdout, /the push adds no commit/);
    const blob = r.git("rev-parse", `${sha}:c.txt`), tree = r.git("rev-parse", `${sha}^{tree}`);
    assert.match(r.push([["refs/heads/b", blob, "refs/heads/b", ZERO]]).stderr, /points at a blob/);
    assert.match(r.push([["refs/heads/t", tree, "refs/heads/t", ZERO]]).stderr, /points at a tree/);
    r.git("tag", "-a", "-m", "inner", "in1", sha);
    r.git("tag", "-a", "-m", "outer", "out1", "in1");
    assert.match(r.push([["refs/tags/out1", r.git("rev-parse", "out1"), "refs/tags/out1", ZERO]]).stderr, /tag of something other than a commit/);
    assert.equal(r.push([["refs/tags/in1", r.git("rev-parse", "in1"), "refs/tags/in1", ZERO]]).status, 0, "control: a tag of a commit is read and passes");
  } finally { rmSync(r.dir, { recursive: true, force: true }); }
});

test("the real pre-push hook: an up-to-date push (git hands it no ref lines) passes; refs it cannot save refuse", () => {
  const dir = mkdtempSync(path.join(tmpdir(), "public-hook-"));
  try {
    const env = { ...cleanEnv(), TMPDIR: tmpdir() };
    const git = (args, extra = {}) => spawnSync("git", ["-C", path.join(dir, "w"), "-c", "user.name=A", "-c", "user.email=a@test.invalid", ...args], { encoding: "utf8", windowsHide: true, env: { ...env, ...extra } });
    spawnSync("git", ["init", "-q", "--bare", path.join(dir, "remote.git")], { windowsHide: true, env });
    spawnSync("git", ["init", "-q", "-b", "main", path.join(dir, "w")], { windowsHide: true, env });
    // The hook as setup-dev installs it, and a stand-in for hk that runs the public step the way hk.pkl does.
    const hooks = path.join(dir, "hooks"), bin = path.join(dir, "bin");
    mkdirSync(hooks); mkdirSync(bin);
    writeFileSync(path.join(hooks, "pre-push"), readFileSync(path.join(path.dirname(SCRIPT), "hooks", "pre-push")), { mode: 0o755 });
    writeFileSync(path.join(bin, "hk"), `#!/bin/sh\nexec "${process.execPath}" "${SCRIPT}" --push\n`, { mode: 0o755 });
    const PATH = `${bin}${path.delimiter}${process.env.PATH}`;
    writeFileSync(path.join(dir, "w", "a.txt"), "fine\n");
    git(["add", "a.txt"]); git(["commit", "-qm", "base"]);
    git(["remote", "add", "origin", path.join(dir, "remote.git")]);
    const push = (extra = {}) => git(["-c", `core.hooksPath=${hooks}`, "push", "origin", "main"], { PATH, ...extra });
    let p = push();
    assert.equal(p.status, 0, p.stdout + p.stderr);
    assert.match(p.stdout + p.stderr, /no key or real name in the pushed commits/);
    p = push();
    assert.equal(p.status, 0, `an up-to-date push passes: ${p.stdout}${p.stderr}`);
    assert.match(p.stdout + p.stderr, /the push adds no commit/);
    // Control: refs the hook cannot save (no temp folder to write to) refuse.
    writeFileSync(path.join(dir, "w", "b.txt"), "more\n");
    git(["add", "b.txt"]); git(["commit", "-qm", "more"]);
    p = push({ TMPDIR: path.join(dir, "no-such-folder") });
    assert.notEqual(p.status, 0);
    assert.match(p.stderr, /could not save the pushed refs/);
  } finally { rmSync(dir, { recursive: true, force: true }); }
});
