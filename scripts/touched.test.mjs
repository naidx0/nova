// Run: node --test scripts/touched.test.mjs
// Covers scripts/touched.mjs: plan, changedPaths, repoPlan and the helpers it exports.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { relativeImports, plan, buildContext, changedPaths, repoPlan, GUARD_ROOTS, WIDE, CHECKS, literals, stripLineComments, pathRefs, crateInfo, npmCliPath, SITE_INPUTS, gateCacheInputs } from "./touched.mjs";

const ctx = (over = {}) => ({
  crates: { "crates/core": "sequence-core", "crates/daemon": "sequence-daemon" },
  deps: { "sequence-core": new Set(["sequence-daemon"]) },
  files: new Set(["crates/core/src/x.rs", "scripts/a.test.mjs", "scripts/b.test.mjs"]),
  scriptUsers: () => [],
  references: () => ({ crates: [], scripts: [] }),
  diffLines: () => "",
  baseText: () => null,
  ...over,
});

test("the native window's checks run for its own folder and the crates it links, and for nothing else", () => {
  const c = ctx({ appCrates: ["crates/core"] });
  for (const f of ["app/src/state.rs", "app/Cargo.lock", "app/shaders/pack.mjs"]) {
    const p = plan([f], c);
    assert.equal(p.rules[0].rule, "app", f);
    assert.deepEqual([p.run.app, p.everything, p.run.fmt], [true, false, []], `${f}: checked in its own workspace, not by the root's rustfmt`);
    assert.ok(p.selected["app tests"], f);
  }
  assert.ok(plan(["crates/core/src/x.rs"], c).run.app, "a crate it links");
  assert.ok(plan(["unknown.xyz"], c).run.app, "a path no rule knows");
  for (const f of ["app/ui/package.json", "crates/daemon/src/main.rs", "docs/USING.md"]) assert.ok(!plan([f], c).run.app, f);
  assert.deepEqual(gateCacheInputs({ ...plan(["app/src/state.rs"], c), inputs: { app: ["app"] } }), ["app"]);
});

test("the crates the native window links are read from its manifest", () => {
  const root = path.resolve(import.meta.dirname, "..");
  assert.deepEqual(buildContext(root).appCrates, ["crates/nova-link", "crates/nova-model"]);
});

test("no app paths survive in the planner's tables", () => {
  for (const g of GUARD_ROOTS) assert.ok(!g.startsWith("app/"), g);
  for (const w of WIDE) assert.ok(!String(w.re).includes("app"), String(w.re));
  for (const c of CHECKS) assert.ok(!/ui|scene|layout/.test(c), c);
});

test("a crate change selects clippy and tests for the crate and its dependents", () => {
  const p = plan(["crates/core/src/x.rs"], ctx());
  assert.deepEqual([...p.run.test].sort(), ["sequence-core", "sequence-daemon"]);
  assert.ok(p.selected.clippy);
  assert.ok(p.selected["rust tests"]);
  assert.ok(p.selected.fmt, "a changed .rs file is formatted");
  assert.ok(p.selected.guards, "crates/ is a guard root");
  assert.equal(p.rules[0].rule, "rust-crate");
});

test("a deleted .rs file is not a fmt target", () => {
  const p = plan(["crates/core/src/gone.rs"], ctx());
  assert.deepEqual(p.run.fmt, [], "rustfmt --check cannot check a file that is gone");
});

test("a scripts change with no importer selects every script test", () => {
  const p = plan(["scripts/tool.mjs"], ctx());
  assert.equal(p.rules[0].rule, "scripts");
  assert.ok(p.run.scriptTests);
});

test("a site change selects the script tests and the site tests", () => {
  for (const f of ["site/src/App.tsx", "site-nova/public/factory.html", "site/tests/ship.test.mjs"]) {
    const p = plan([f], ctx());
    assert.equal(p.rules[0].rule, "site", f);
    assert.ok(p.run.scriptTests, f);
    assert.ok(p.run.siteTests, `${f}: site/tests and site-nova/tests run (#392, #399)`);
    assert.ok(p.selected["site tests"], f);
  }
});

test("a non-site change does not select the site tests", () => {
  for (const f of ["docs/INDEX.md", "scripts/tool.mjs", "crates/core/src/x.rs"]) {
    const p = plan([f], ctx());
    assert.ok(!p.run.siteTests, f);
    assert.ok(!p.selected["site tests"], f);
    assert.ok(p.skipped["site tests"], f);
  }
});

test("the site tests' cache inputs are the two site folders", () => {
  // Changed contract (Nov 19 2026): docs/factory/site-screenshots.md was deleted and no site test read it.
  assert.deepEqual(SITE_INPUTS, ["site", "site-nova"]);
});

test("npm's CLI is found in the Windows layout and the Linux and macOS layout", () => {
  const node = path.join("/opt", "node", "bin", "node");
  const win = path.join("/opt", "node", "bin", "node_modules", "npm", "bin", "npm-cli.js");
  const unix = path.join("/opt", "node", "lib", "node_modules", "npm", "bin", "npm-cli.js");
  assert.equal(npmCliPath(node, (p) => p === win), win);
  assert.equal(npmCliPath(node, (p) => p === unix), unix);
  assert.equal(npmCliPath(node, () => false), win, "with neither, the step runs the missing path and fails");
});

test("a docs change selects only the guards", () => {
  const p = plan(["docs/INDEX.md"], ctx());
  assert.equal(p.rules[0].rule, "docs");
  assert.ok(p.selected.guards);
  assert.ok(!p.selected["rust tests"]);
});

test("retired documentation artifacts do not select everything", () => {
  for (const f of ["TICKET.txt", "design/memory-options.html", "shots/01-empty-light.png"]) {
    const p = plan([f], ctx());
    assert.equal(p.rules[0].rule, "docs", f);
    assert.ok(!p.everything, f);
    assert.ok(!p.selected["desktop tests"], f);
  }
});

test("a Pages compat stub selects the script tests, not everything", () => {
  for (const f of ["app/ui/package.json", "package.json", "package-lock.json", ".nvmrc"]) {
    const p = plan([f], ctx());
    assert.equal(p.rules[0].rule, "pages-compat", f);
    assert.ok(p.run.scriptTests, f);
    assert.ok(!p.everything, f);
  }
});

test("the git hook config and .gitignore select the script tests, not everything", () => {
  for (const [f, rule] of [["hk.pkl", "hooks"], [".config/hk/Config.pkl", "hooks"], [".gitignore", "gitignore"]]) {
    const p = plan([f], ctx());
    assert.equal(p.rules[0].rule, rule, f);
    assert.ok(p.run.scriptTests, f);
    assert.ok(!p.everything, f);
    assert.ok(!p.run.desktop, f);
  }
});

test("agent skill files and their lock select guards and the skill eval tests, not everything", () => {
  for (const f of [".claude/skills/poteto-mode/SKILL.md", ".agents/skills/statechart/scripts/statechart", "skills-lock.json"]) {
    const p = plan([f], ctx());
    assert.equal(p.rules[0].rule, "agent-skills", f);
    assert.ok(p.selected.guards, f);
    assert.ok(p.run.scripts.has("scripts/skill-evals.test.mjs"), f);
    assert.ok(!p.everything, f);
  }
  const p = plan([".claude/agents/builder.md"], ctx());
  assert.equal(p.rules[0].rule, "agent-docs");
  assert.ok(!p.everything);
});

test("a Nova Connect Worker change runs the Worker's own tests, not everything, and their cached result sees the Worker", () => {
  // The Worker's tests (deploy/nova-connect/test) ran in no check: its paths matched no rule, so a change selected
  // everything, and everything still left those tests out.
  const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
  const c = buildContext(root, { meta: { packages: [], workspace_members: [] } });
  const worker = [...c.files].filter((f) => /^deploy\/nova-connect\/test\/[^/]+\.test\.mjs$/.test(f)).sort();
  assert.ok(worker.length >= 5, `control: the Worker's tests are on the tree: ${worker}`);
  for (const f of ["deploy/nova-connect/src/relay.js", "deploy/nova-connect/test/fakes.mjs", "deploy/nova-connect/wrangler.toml", "deploy/nova-connect/migrations/0001_init.sql", "deploy/nova-connect/README.md"]) {
    const p = plan([f], c);
    assert.equal(p.rules[0].rule, "nova-connect", f);
    assert.ok(!p.everything, f);
    for (const t of worker) assert.ok(p.run.scripts.has(t), `${f} runs ${t}`);
    assert.ok(p.selected["script tests"], f);
    assert.ok(gateCacheInputs({ ...p, inputs: c.inputs() }).includes("deploy/nova-connect"), `${f}: a cached green is keyed on the Worker too`);
  }
  // Negative control: the other Workers under deploy/ keep the rule they had.
  assert.equal(plan(["deploy/member-relay/worker.js"], c).rules[0].rule, "unmapped");
});

test("a Worker change with no Worker test to run fails closed to every script test", () => {
  const p = plan(["deploy/nova-connect/src/relay.js"], ctx());
  assert.equal(p.rules[0].rule, "nova-connect");
  assert.equal(p.run.scriptTests, true, "no Worker test found: every script test runs, never none");
  assert.ok(p.selected["script tests"]);
  assert.ok(!p.everything);
});

test("an unmapped path selects everything", () => {
  const p = plan(["LICENSE"], ctx());
  assert.equal(p.everything, true);
  assert.equal(p.rules[0].rule, "unmapped");
  assert.ok(p.selected["rust tests"]);
  assert.ok(p.run.fmtAll);
});

test("a shared Rust input widens to the workspace", () => {
  const p = plan(["Cargo.toml"], ctx());
  assert.ok(p.run.workspace);
  for (const f of ["Cargo.lock", "Cargo.toml", "rust-toolchain.toml", ".config/nextest.toml"]) {
    const q = plan([f], ctx());
    assert.ok(q.run.workspace, f);
    assert.ok(!q.everything, `${f}: the Rust workspace, not the site, tools and desktop too`);
    assert.ok(!q.run.desktop && !q.run.siteTests, f);
  }
  assert.ok(p.widened.length > 0);
  assert.ok(p.selected.clippy);
});

test("a guard reference selects the guards", () => {
  const c = ctx({ references: (f) => f === "docs/x.md" ? { crates: [{ pkg: "seq-guards", why: `names ${f}` }], scripts: [] } : { crates: [], scripts: [] } });
  const p = plan(["docs/x.md"], c);
  assert.ok(p.selected.guards);
});

test("literals pulls string contents", () => {
  assert.deepEqual(literals(`a "one" b 'two' c \`three\``), ["one", "two", "three"]);
});

test("stripLineComments drops // lines", () => {
  assert.equal(stripLineComments("keep\n// drop\nkeep2"), "keep\nkeep2");
});

test("pathRefs reads a bare root file name only where the source climbs to the repo root", () => {
  const climbs = `let root = Path::new(env!("CARGO_MANIFEST_DIR"))\n    .ancestors()\n    .nth(2)\n    .unwrap();\nread(root.join("AGENTS.md"))`;
  assert.ok(pathRefs(climbs).has("AGENTS.md"), "seq-mcp's repo.rs shape");
  assert.ok(pathRefs(`Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join("AGENTS.md")`).has("AGENTS.md"), "seq-guards' shape");
  assert.ok(!pathRefs(`std::fs::write(tmp.join("AGENTS.md"), "x")`).has("AGENTS.md"), "a temp dir's AGENTS.md is not the repo's");
  assert.ok(!pathRefs(`let f = env!("CARGO_MANIFEST_DIR"); tmp.join("AGENTS.md")`).has("AGENTS.md"), "the manifest dir alone is not the root");
});

test("pathRefs finds repo paths in literals", () => {
  const refs = pathRefs(`spawn("tests/fixtures/x") and "crates/core" and "Cargo.toml"`);
  assert.ok(refs.has("tests/fixtures/x"));
  assert.ok(refs.has("Cargo.toml"));
});

test("pathRefs reads a folder named with its trailing slash, the bare roots too, as a walk of it (#1758)", () => {
  const refs = pathRefs(`const WALKED = ["crates/", "desktop/src/", "scripts/"]; read("docs/brand/v2/")`);
  for (const d of ["crates", "desktop/src", "scripts", "docs/brand/v2"]) assert.ok(refs.has(d), d);
  assert.ok(![...refs].some((p) => p.endsWith("/")), "no ref keeps its slash");
  assert.deepEqual([...pathRefs(`format!("tools/{}", name)`)], [], "a format string's folder prefix names no folder");
});

test("a new Rust module, desktop file or script selects codemap.test.mjs on the real tree (#1194, #1758)", () => {
  const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
  const ctx = buildContext(root, { meta: {} });
  for (const f of ["crates/seq-shell/src/brand_new.rs", "desktop/src/brand_new.tsx", "crates/core/src/brand_new.rs"]) {
    const scripts = ctx.references(f).scripts.map((x) => x.test);
    assert.ok(scripts.includes("scripts/codemap.test.mjs"), `${f} selects ${scripts.join(", ") || "no script test"}`);
  }
});

test("crateInfo builds name and dependent maps", () => {
  const meta = {
    workspace_root: "C:/r",
    workspace_members: ["a", "b"],
    packages: [
      { id: "a", name: "pa", manifest_path: "C:/r/crates/a/Cargo.toml", dependencies: [] },
      { id: "b", name: "pb", manifest_path: "C:/r/crates/b/Cargo.toml", dependencies: [{ name: "pa" }] },
    ],
  };
  const { crates, deps } = crateInfo(meta);
  assert.equal(crates["crates/a"], "pa");
  assert.ok(deps.pa.has("pb"));
});

test("a path a site test names selects the site tests; a path none names does not (#452)", () => {
  const c = ctx({ references: (f) => ({ crates: [], scripts: [], sites: f === "docs/factory/inv.md" ? [{ test: "site/tests/inv.test.mjs", why: `names ${f}` }] : [] }) });
  assert.equal(plan(["docs/factory/inv.md"], c).run.siteTests, true);
  assert.ok(!plan(["docs/INDEX.md"], c).run.siteTests);
});

test("site tests are scanned for the paths they name, outside the site folders only (#452)", (t) => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "touched-452-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const specimen = {
    "site/tests/inv.test.mjs": `path.join(root, 'docs/factory/inv.md'); read('site/public/own.html');`,
    "site-nova/tests/rel.test.mjs": `new URL('../../desktop/src/p.tsx', import.meta.url); walk("docs/shots");`,
    "scripts/z.test.mjs": `read("docs/other.md"); read("../docs/rel.md");`,
  };
  for (const [f, text] of Object.entries(specimen)) { fs.mkdirSync(path.dirname(path.join(root, f)), { recursive: true }); fs.writeFileSync(path.join(root, f), text); }
  const c = buildContext(root, { meta: {} });
  const sites = (f) => c.references(f).sites.map((s) => s.test);
  assert.deepEqual(sites("docs/factory/inv.md"), ["site/tests/inv.test.mjs"]);
  assert.deepEqual(sites("desktop/src/p.tsx"), ["site-nova/tests/rel.test.mjs"], "a path relative to the test's folder counts");
  assert.deepEqual(sites("docs/shots/a.png"), ["site-nova/tests/rel.test.mjs"], "a named folder covers what it holds");
  assert.deepEqual(sites("docs/other.md"), [], "a script test's reference is not a site test's");
  assert.deepEqual(sites("site/public/own.html"), [], "the site rule already covers the site folders");
  assert.deepEqual(c.references("docs/rel.md").scripts, [], "script tests keep their own scan");
  const inputs = c.inputs().site;
  for (const p of ["docs/factory/inv.md", "desktop/src/p.tsx", "docs/shots"]) assert.ok(inputs.includes(p), `${p}: a cached green run must not hide a change to it`);
  assert.ok(!inputs.includes("docs/other.md"));
  assert.ok(!inputs.includes("site/public/own.html"));
});

test("a base that moved on plans only the lane's own paths and warns (#630)", (t) => {
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "touched-630-"));
  t.after(() => fs.rmSync(tmp, { recursive: true, force: true }));
  fs.writeFileSync(path.join(tmp, "gitconfig"), "");
  const env = { ...process.env, GIT_AUTHOR_NAME: "t", GIT_AUTHOR_EMAIL: "t@example.com", GIT_COMMITTER_NAME: "t", GIT_COMMITTER_EMAIL: "t@example.com", GIT_CONFIG_GLOBAL: path.join(tmp, "gitconfig"), GIT_CONFIG_NOSYSTEM: "1" };
  const repo = path.join(tmp, "repo");
  const git = (...args) => { const r = spawnSync("git", ["-C", repo, "-c", "core.autocrlf=false", ...args], { encoding: "utf8", windowsHide: true, env }); assert.equal(r.status, 0, r.stderr); return r.stdout; };
  const put = (rel, text) => { const f = path.join(repo, rel); fs.mkdirSync(path.dirname(f), { recursive: true }); fs.writeFileSync(f, text); };
  const commit = (msg) => { git("add", "-A"); git("-c", "commit.gpgsign=false", "commit", "-q", "-m", msg); };

  fs.mkdirSync(repo);
  git("init", "-q", "-b", "main");
  put("docs/base.md", "# base\n");
  commit("base");
  const baseSha = git("rev-parse", "HEAD").trim();

  git("checkout", "-q", "-b", "lane");
  git("rm", "-q", "docs/base.md");
  put("docs/lane.md", "# lane\n");
  commit("lane work");

  git("checkout", "-q", "main");
  put("docs/design/phantom/spike.rs", "fn main() {}\n");
  put("docs/design/phantom/notes.md", "# phantom\n");
  commit("main moves on");
  const movedSha = git("rev-parse", "HEAD").trim();
  git("checkout", "-q", "lane");

  const expected = `base ${movedSha} is not an ancestor of HEAD: 2 changed paths are not in this worktree`;
  const paths = changedPaths(repo, movedSha);
  assert.deepEqual([...paths].sort(), ["docs/base.md", "docs/lane.md"], "the lane's own diff: its change and its deletion, nothing main added");
  assert.equal(paths.baseWarning, expected);

  const printed = [];
  const log = console.log;
  console.log = (m) => printed.push(String(m));
  let p;
  try { p = repoPlan(repo, movedSha, { cargo: "cargo-that-does-not-exist" }); } finally { console.log = log; }
  assert.equal(printed.filter((l) => l.includes("not an ancestor of HEAD")).length, 1, "the warning prints once");
  assert.ok(printed.includes(expected));
  assert.deepEqual([...p.changed].sort(), ["docs/base.md", "docs/lane.md"], "the plan holds the same lane-only paths");
  assert.equal(p.changed.baseWarning, expected);

  const quiet = changedPaths(repo, baseSha);
  assert.deepEqual([...quiet].sort(), ["docs/base.md", "docs/lane.md"], "an ancestor base is unchanged");
  assert.equal(quiet.baseWarning, undefined, "no warning when the base is an ancestor");
});

test("a scripts change runs the tests that import it, directly or through another script, and the tests that walk scripts/", () => {
  const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
  const c = buildContext(root, { meta: { packages: [], workspace_members: [] } });
  const tests = (f) => [...plan([f], c).run.scripts].map((t) => path.posix.basename(t));
  const rg = tests("scripts/remote-gate.mjs");
  assert.ok(rg.includes("remote-gate.test.mjs"), `its own test, by a relative import: ${rg}`);
  assert.ok(rg.includes("verify.test.mjs"), "verify.test.mjs imports verify.mjs, which imports remote-gate.mjs");
  assert.ok(rg.includes("spawn-flags.test.mjs"), "spawn-flags walks scripts/ by join(root, \"scripts\")");
  assert.ok(tests("scripts/verify.mjs").includes("spawn-flags.test.mjs"), "the #2114/#2117 miss");
  assert.deepEqual([...relativeImports('import { a } from "./a.mjs";\nconst b = await import("../tools/b.mjs");\n// import "./c.mjs"', "scripts/x.test.mjs")], ["scripts/a.mjs", "tools/b.mjs"]);
  // Negative control: Rust sources keep the slash rule, so a doc change still selects no crate.
  assert.deepEqual([...plan(["docs/WORKFLOW.md"], c).run.test], []);
});

test("Rust source scans run when their renderer inputs change", () => {
  const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
  const c = buildContext(root, { meta: {} });
  const sources = [...c.files].filter(f=>/^desktop\/src\/.+\.(tsx?|css)$/.test(f));
  assert.ok(sources.length>4);
  for(const file of sources) {
    const p=plan([file],c);
    assert.ok(p.selected.guards && p.selected["desktop tests"],file);
    assert.ok(!p.selected["site tests"],file);
  }
  assert.ok(!plan(["docs/unrelated.md"],c).selected["desktop tests"]);
});

test("every bridge or guard test selected by the planner belongs to the Cargo package, including test modules", () => {
  const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
  const meta = spawnSync("cargo", ["metadata","--no-deps","--offline","--format-version","1"], {cwd:root,encoding:"utf8",windowsHide:true});
  assert.equal(meta.status,0,meta.stderr);
  const parsed=JSON.parse(meta.stdout);
  const ctx=buildContext(root,{meta:parsed});
  const checked = new Set();
  for(const pkg of parsed.packages) {
    const dir=path.relative(root,path.dirname(pkg.manifest_path)).replaceAll("\\","/");
    const files=[...ctx.files].filter(f=>f.startsWith(dir+"/tests/")&&f.endsWith(".rs"));
    for(const file of files) {
      const run=plan([file],ctx).run;
      assert.ok(run.workspace||run.test.has(pkg.name),file);
      checked.add(pkg.name);
    }
    if(pkg.name==="seq-guards"){
      const names=pkg.targets.filter(t=>t.kind.includes("test")).map(t=>t.name);
      assert.ok(names.includes("guards_suite") && !names.includes("token_map"));
    }
  }
  assert.ok(checked.has("seq-guards")&&checked.has("sequence-core"));
});

