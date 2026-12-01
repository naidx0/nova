// Run: node --test scripts/touched.test.mjs
// Covers scripts/touched.mjs: plan, changedPaths, repoPlan and the helpers it exports.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { nativeArea, nativeFilter, nativeTestTargets, scenesReach, scenesModule, nativePackages, relativeImports, plan, buildContext, changedPaths, repoPlan, GUARD_ROOTS, WIDE, CHECKS, literals, stripLineComments, pathRefs, crateInfo, npmCliPath, SITE_INPUTS } from "./touched.mjs";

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

test("a native change selects the native tests only", () => {
  const p = plan(["native/scenes/src/x.rs"], ctx());
  assert.equal(p.rules[0].rule, "native");
  assert.ok(p.selected["native tests"]);
  assert.ok(p.selected.guards, "native/ is a guard root");
  assert.ok(!p.selected["rust tests"], "native is its own workspace");
  assert.ok(!p.selected.fmt, "native/ was never rustfmt-conformed: per-file rustfmt recurses whole module trees");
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
    assert.ok(!p.selected["native tests"], f);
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
    assert.ok(!p.run.native, f);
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
    assert.ok(!q.everything, `${f}: the Rust workspace, not the site, tools and native/ too`);
    assert.ok(!q.run.native && !q.run.siteTests && !q.run.fidelity, f);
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
  const refs = pathRefs(`const WALKED = ["crates/", "native/app/src/", "scripts/"]; read("docs/brand/pilot/states/")`);
  for (const d of ["crates", "native/app/src", "scripts", "docs/brand/pilot/states"]) assert.ok(refs.has(d), d);
  assert.ok(![...refs].some((p) => p.endsWith("/")), "no ref keeps its slash");
  assert.deepEqual([...pathRefs(`format!("tools/{}", name)`)], [], "a format string's folder prefix names no folder");
});

test("a new Rust module, native app file or script selects codemap.test.mjs on the real tree (#1194, #1758)", () => {
  const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
  const ctx = buildContext(root, { meta: {} });
  for (const f of ["crates/seq-shell/src/brand_new.rs", "native/app/src/brand_new.rs", "crates/core/src/brand_new.rs"]) {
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
    "site-nova/tests/rel.test.mjs": `new URL('../../native/kit/src/p.rs', import.meta.url); walk("docs/shots");`,
    "scripts/z.test.mjs": `read("docs/other.md"); read("../docs/rel.md");`,
  };
  for (const [f, text] of Object.entries(specimen)) { fs.mkdirSync(path.dirname(path.join(root, f)), { recursive: true }); fs.writeFileSync(path.join(root, f), text); }
  const c = buildContext(root, { meta: {} });
  const sites = (f) => c.references(f).sites.map((s) => s.test);
  assert.deepEqual(sites("docs/factory/inv.md"), ["site/tests/inv.test.mjs"]);
  assert.deepEqual(sites("native/kit/src/p.rs"), ["site-nova/tests/rel.test.mjs"], "a path relative to the test's folder counts");
  assert.deepEqual(sites("docs/shots/a.png"), ["site-nova/tests/rel.test.mjs"], "a named folder covers what it holds");
  assert.deepEqual(sites("docs/other.md"), [], "a script test's reference is not a site test's");
  assert.deepEqual(sites("site/public/own.html"), [], "the site rule already covers the site folders");
  assert.deepEqual(c.references("docs/rel.md").scripts, [], "script tests keep their own scan");
  const inputs = c.inputs().site;
  for (const p of ["docs/factory/inv.md", "native/kit/src/p.rs", "docs/shots"]) assert.ok(inputs.includes(p), `${p}: a cached green run must not hide a change to it`);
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

test("native selection follows the crate graph: a scenes change never reaches kit's tests, the app and a test file are leaves, a reader is kept", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "native-graph-"));
  const put = (f, t) => { fs.mkdirSync(path.dirname(path.join(root, f)), { recursive: true }); fs.writeFileSync(path.join(root, f), t); };
  put("native/Cargo.toml", '[workspace]\nmembers = ["kit", "shell", "scenes", "app"]\n[workspace.dependencies]\nnova-kit = { path = "kit" }\n');
  put("native/kit/Cargo.toml", '[package]\nname = "nova-kit"\n');
  put("native/shell/Cargo.toml", '[package]\nname = "nova-shell"\n[dependencies]\nnova-kit.workspace = true\n');
  put("native/scenes/Cargo.toml", '[package]\nname = "nova-scenes"\n[dependencies]\nnova-kit.workspace = true\nnova-shell = { path = "../shell" }\n[dev-dependencies]\nnova-scenes = { path = ".", features = ["catalog"] }\n');
  put("native/app/Cargo.toml", '[package]\nname = "sequence"\n[dependencies]\nnova-scenes = { path = "../scenes" }\n');
  for (const f of ["native/kit/src/card.rs", "native/scenes/src/lib.rs", "native/scenes/src/pages/surfaces/doc.rs", "native/scenes/src/pages/tokens.rs", "native/app/src/main.rs", "native/Cargo.lock"]) put(f, "");
  put("native/kit/tests/fonts.rs", "#[test] fn f() {}");
  // A kit test that scans a scenes file: a change there must still run it.
  put("native/kit/tests/token_scan.rs", 'const T: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../scenes/src/pages/tokens.rs"));');
  const c = buildContext(root, { meta: { packages: [], workspace_members: [] } });
  const sel = (...fs) => { const p = plan(fs, c); return [nativePackages(p.run).join(","), nativeFilter(p.run)]; };
  assert.deepEqual(sel("native/scenes/src/pages/surfaces/doc.rs"), ["nova-scenes,sequence", "(package(nova-scenes) & kind(lib) & (test(/^pages::surfaces::/))) | (package(nova-scenes) & kind(test)) | package(sequence)"]);
  assert.deepEqual(sel("native/scenes/src/lib.rs"), ["nova-scenes,sequence", "package(nova-scenes) | package(sequence)"], "scenes reaches the app, never kit");
  assert.deepEqual(sel("native/kit/src/card.rs"), ["nova-kit,nova-scenes,nova-shell,sequence", "package(nova-kit) | package(nova-scenes) | package(nova-shell) | package(sequence)"]);
  assert.deepEqual(sel("native/app/src/main.rs"), ["sequence", "package(sequence)"], "the app is a leaf");
  assert.deepEqual(sel("native/kit/tests/fonts.rs"), ["nova-kit", "(package(nova-kit) & binary(fonts))"], "a test file is a leaf");
  assert.deepEqual(sel("native/scenes/src/pages/tokens.rs"), ["nova-kit,nova-scenes,sequence", "package(nova-scenes) | package(sequence) | (package(nova-kit) & binary(token_scan))"], "the kit test that reads it runs, alone");
  assert.equal(sel("native/Cargo.lock")[1], null, "workspace configuration: every native test");
  assert.equal(sel("LICENSE", "native/scenes/src/pages/surfaces/doc.rs")[1], null, "an unmapped path: everything");
  // Without the native graph (no checkout to read), the old area rule stands and shared code runs everything.
  assert.match(nativeFilter(plan(["native/scenes/src/pages/home.rs", "native/scenes/src/chat/view/row.rs"], ctx()).run), /test\(\/\^chat::\/\) \| test\(\/\^pages::home::\/\)/);
  assert.equal(nativeFilter(plan(["native/kit/src/card.rs"], ctx()).run), null);
  assert.equal(nativeArea("native/scenes/tests/two_line_cards.rs"), null);
  fs.rmSync(root, { recursive: true, force: true });
});

test("a test that reads another crate's source is selected by a change there (#2168: chat/mod.rs turned kit's brand_icons red)", () => {
  const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
  const c = buildContext(root, { meta: {} });
  const filter = (...fs) => nativeFilter(plan(fs, c).run) ?? "";
  // brand_icons walks root().join("native") (two up from kit); fonts and kit's icons.rs name "scenes/src" one up.
  const chat = filter("native/scenes/src/chat/mod.rs");
  for (const want of ["(package(nova-kit) & binary(integration) & test(/^brand_icons::/))", "(package(nova-kit) & binary(integration) & test(/^fonts::/))", "(package(nova-kit) & kind(lib) & test(/^icons::/))", "(package(nova-scenes) & kind(lib) & test(/^copy_rules::/))"]) assert.ok(chat.includes(want), `chat/mod.rs selects ${want}`);
  // Negative controls: kit's other tests stay out, the readers' own modules run alone, and a path no native test reads selects none.
  assert.ok(!/package\(nova-kit\)(?! &)/.test(chat), "kit is not run whole");
  assert.ok(!filter("crates/core/src/lib.rs").includes("brand_icons"), "a crates change selects no kit scan");
  assert.ok(!chat.includes("test(/^button::/)"), "a kit test that reads no scenes source is not selected");
});

test("native source readers: a climb to native/ or the repo root, an own-crate walk, and a read outside #[cfg(test)]", () => {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "native-readers-"));
  const put = (f, t) => { fs.mkdirSync(path.dirname(path.join(root, f)), { recursive: true }); fs.writeFileSync(path.join(root, f), t); };
  put("native/Cargo.toml", '[workspace]\nmembers = ["kit", "scenes", "data"]\n');
  put("native/kit/Cargo.toml", '[package]\nname = "nova-kit"\n');
  put("native/data/Cargo.toml", '[package]\nname = "nova-data"\n');
  put("native/scenes/Cargo.toml", '[package]\nname = "nova-scenes"\n[dependencies]\nnova-kit = { path = "../kit" }\n');
  for (const f of ["native/scenes/src/lib.rs", "native/scenes/src/pages/home/mod.rs", "native/scenes/src/pages/settings/mod.rs", "native/data/src/lib.rs"]) put(f, "");
  const M = 'std::path::Path::new(env!("CARGO_MANIFEST_DIR"))';
  put("native/kit/tests/walk_all.rs", `#[test] fn t() { let r = ${M}.join("../.."); let _ = r.join("native"); }`);
  put("native/kit/tests/walk_src.rs", `#[test] fn t() { let r = ${M}.join("../.."); for k in r.join("native").read_dir() { let _ = k.join("src"); } }`);
  put("native/scenes/tests/flow.rs", "");
  put("native/kit/tests/named.rs", `#[test] fn t() { let r = ${M}.join(".."); for d in ["scenes/src/pages/home"] { let _ = r.join(d); } }`);
  put("native/kit/tests/no_climb.rs", '#[test] fn t() { let _ = std::path::Path::new("native"); let _ = "scenes/src"; }');
  put("native/kit/src/scan.rs", `pub fn f() {}\n#[cfg(test)]\nmod tests { #[test] fn t() { let _ = ${M}.join("..").join("scenes/src"); } }`);
  put("native/kit/src/loader.rs", `pub fn load() -> std::path::PathBuf { ${M}.join("..").join("data/src") }`);
  put("native/scenes/src/copy_rules.rs", `#[cfg(test)]\nmod tests { #[test] fn t() { let _ = ${M}.join("src"); } }`);
  put("native/scenes/src/pages/surfaces.rs", `#[cfg(test)]\nmod tests { #[test] fn t() { let _ = ${M}; let open = ["src", "src/signup/x.tsx"]; } }`);
  const c = buildContext(root, { meta: { packages: [], workspace_members: [] } });
  const readers = (f) => c.nativeReaders(f);
  assert.deepEqual(readers("native/scenes/src/pages/home/mod.rs"), ["lib:nova-kit:scan", "lib:nova-scenes:copy_rules", "nova-kit:named", "nova-kit:walk_all", "nova-kit:walk_src"]);
  assert.deepEqual(readers("native/scenes/src/pages/settings/mod.rs"), ["lib:nova-kit:scan", "lib:nova-scenes:copy_rules", "nova-kit:walk_all", "nova-kit:walk_src"], "named.rs reads only home");
  assert.deepEqual(readers("native/scenes/tests/flow.rs"), ["nova-kit:walk_all"], "a walk that joins each crate's src reads no tests/ file");
  assert.deepEqual(readers("native/data/src/lib.rs"), ["nova-kit", "nova-kit:walk_all", "nova-kit:walk_src"], "a read in runtime code runs its crate whole");
  assert.ok(!readers("native/scenes/src/pages/home/mod.rs").some((r) => /no_climb|surfaces/.test(r)), "no climb, no read; a bare \"src\" outside a join and a path that is not there name nothing");
  assert.deepEqual(readers("native/scenes/src/copy_rules.rs"), ["lib:nova-kit:scan", "nova-kit:walk_all", "nova-kit:walk_src"], "a file is not its own reader");
  assert.equal(nativeFilter(plan(["native/scenes/src/pages/settings/mod.rs"], c).run).includes("(package(nova-scenes) & kind(lib) & test(/^copy_rules::/))"), true);
  fs.rmSync(root, { recursive: true, force: true });
});

test("every native binary(name) the planner names is a real cargo test target; a module file selects the binary that includes it", () => {
  const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
  // The oracle is cargo itself: the test targets `cargo metadata` lists for the native workspace (#2124's gate failed to parse
  // `binary(rev1244)`: kit's tests/*.rs are modules of its one `integration` binary, autotests = false).
  const meta = spawnSync("cargo", ["metadata", "--manifest-path", path.join(root, "native/Cargo.toml"), "--no-deps", "--offline", "--format-version", "1"], { encoding: "utf8", windowsHide: true });
  assert.equal(meta.status, 0, meta.stderr);
  const real = new Set(JSON.parse(meta.stdout).packages.flatMap((p) => p.targets.filter((t) => t.kind.includes("test")).map((t) => `${p.name}:${t.name}`)));
  const ctx = buildContext(root, { meta: {} });
  const filter = (fs) => nativeFilter(plan(fs, ctx).run) ?? "";
  const named = (fs) => [...filter(fs).matchAll(/package\(([\w-]+)\) & binary\(([\w-]+)\)/g)].map((m) => `${m[1]}:${m[2]}`);
  // Every file under a native crate's tests/, and #2124's two scenes paths (the ones kit's module files read).
  const testFiles = [...ctx.files].filter((f) => /^native\/[^/]+\/tests\/.+\.rs$/.test(f));
  assert.ok(testFiles.length > 20, `the subject set is the real tree's (${testFiles.length} files)`);
  const all = new Set();
  for (const f of [...testFiles, "native/scenes/src/pages/home/tests_real.rs", "native/scenes/tests/profile_usage.rs"]) for (const b of named([f])) { all.add(b); assert.ok(real.has(b), `${f} names binary ${b}, which cargo does not build`); }
  // The module file selects the binary that includes it, narrowed to its own module's tests; a crate root still selects its own whole.
  assert.equal(filter(["native/kit/tests/rev1244.rs"]), "(package(nova-kit) & binary(integration) & test(/^rev1244::/))");
  assert.equal(filter(["native/kit/tests/rev1244.rs", "native/kit/tests/integration.rs"]), "(package(nova-kit) & binary(integration))", "the whole binary covers its module");
  assert.deepEqual(named(["native/scenes/tests/sidebar_folds.rs"]), ["nova-scenes:sidebar_folds"]);
  // Negative control: a module-only file never becomes binary(<its file name>), and a tests/ file in no binary runs its package whole.
  for (const m of ["glide", "hairline_cards", "rev1244", "shared_mark"]) assert.ok(![...all].includes(`nova-kit:${m}`), m);
  const loose = nativeTestTargets('[package]\nname = "k"\nautotests = false\n[[test]]\nname = "integration"\npath = "tests/integration.rs"\n',
    ["tests/integration.rs", "tests/glide.rs", "tests/stray.rs", "tests/deep.rs", "tests/deep/inner.rs"],
    (f) => ({ "tests/integration.rs": '#[path = "glide.rs"]\nmod glide;\n// mod stray;\nmod deep;', "tests/deep.rs": "mod inner;" })[f] ?? "");
  assert.deepEqual(Object.fromEntries(loose), { "tests/integration.rs": ["integration"], "tests/glide.rs": ["integration@glide"], "tests/deep.rs": ["integration@deep"], "tests/deep/inner.rs": ["integration@deep::inner"] }, "a commented-out mod is not a module");
  // A helper two binaries include is in both.
  const shared = nativeTestTargets('[package]\nname = "s"\n', ["tests/a.rs", "tests/b.rs", "tests/common/mod.rs"], (f) => (f === "tests/common/mod.rs" ? "" : "mod common;"));
  assert.deepEqual(shared.get("tests/common/mod.rs"), ["a@common", "b@common"]);
});

test("a scenes change reaches the files that name its module, through shared files, and stops at a page area or a re-export", () => {
  const S = (f) => `native/scenes/src/${f}`;
  const tree = (extra = {}) => new Map(Object.entries({
    "lib.rs": "pub mod pages;\npub use hub::{Hub, run};", "hub.rs": "use crate::pages::foundations::meter::bar;",
    "pages/foundations/meter.rs": "pub fn bar() {}", "pages/home/view.rs": "use crate::Hub;", "pages/settings/x.rs": "fn f() { meter::bar(); }",
    "pages/chat_free.rs": "", "other.rs": "", ...extra }).map(([k, v]) => [S(k), v]));
  const r = scenesReach(S("pages/foundations/meter.rs"), tree(), { limit: 1 });
  // meter is named by hub.rs and settings; hub (no area) is named through lib.rs's re-export (crate::Hub) by home.
  assert.deepEqual([...r].sort(), [S("hub.rs"), S("pages/foundations/meter.rs"), S("pages/home/view.rs"), S("pages/settings/x.rs")]);
  assert.equal(scenesModule(S("pages/foundations/meter.rs")), "pages::foundations::meter::");
  assert.equal(scenesModule(S("pages/foundations/mod.rs")), "pages::foundations::");
  // Negative controls: a crate root, a macro export and an in-crate `pub use` of the module run every scenes test.
  assert.equal(scenesReach(S("pages/foundations/mod.rs"), tree()), null);
  assert.equal(scenesReach(S("pages/foundations/meter.rs"), tree({ "pages/foundations/meter.rs": "#[macro_export]\nmacro_rules! m {}" }), { limit: 1 }), null);
  assert.equal(scenesReach(S("pages/foundations/meter.rs"), tree({ "pages/foundations/mod.rs": "pub use meter::bar;" }), { limit: 1 }), null);
  assert.equal(scenesReach(S("pages/foundations/meter.rs"), tree(), { limit: 0.2 }), null, "a reach over the limit runs everything");
});
