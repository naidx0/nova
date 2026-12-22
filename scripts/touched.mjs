#!/usr/bin/env node
// Which checks a changed path needs, one rule per path (the table a touched report prints). The rules:
//   rust-crate      crates/<c>/**                              clippy + test for <c> and its direct dependents
//   desktop         desktop/**, Nova-Electron.cmd              the Electron desktop check
//   scripts         scripts/**                                 the script tests that import or name it, else all of them
//   tools-verify    tools/verify/**                            tools tests
//   tools          tools/** (the rest)                        tools tests
//   site            site/**, site-nova/**                      the site checks (deploy config and the site page tests)
//   nova-connect    deploy/nova-connect/**                     the Worker's own tests (deploy/nova-connect/test), as script tests
//   app             app/** (but ui/)                           the native window's own workspace: fmt, clippy and tests there
//   pages-compat    app/ui/**, root package*.json, .nvmrc      the hosted-Pages compat stubs (site script tests)
//   agent-skills    .claude/skills/**, .agents/skills/**,      guards and the skill eval tests
//                   skills-lock.json
//   agent-docs      .claude/**, .agents/** (the rest)          no checks
//   docs            docs/**, *.md, TICKET.txt, design/**, shots/**
//   gitignore       .gitignore                                 script tests (it names untracked files only)
//   hooks           hk.pkl, .config/hk/**                      script tests (the hooks only call scripts/*.mjs)
//   ci              .github/**                                 script tests (scripts/ci-workflow.test.mjs walks .github)
//   fixtures        tests/fixtures/**                          script tests and the guards
//   shared inputs   Cargo.toml, Cargo.lock, toolchain files    the whole workspace
//   unmapped        anything else                              everything (a path no rule knows cannot be assumed safe)
// Any changed path under a guard scan root also selects the guards; a script test, site test or crate whose source names the path joins in.
// A crate the native window links (app/Cargo.toml names them) also selects the window's checks.
// A path that reaches the Electron desktop (reachesDesktop, and the crates it links) also selects the desktop tests.

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const norm = (p) => p.replaceAll("\\", "/");

/** Directories the source guards scan (crates/seq-guards/tests), so a change there needs the guards. */
export const GUARD_ROOTS = ["crates/", "tests/", "docs/", "scripts/", "desktop/", ".claude/skills/", ".agents/skills/", "Cargo.toml", "skills-lock.json"];

/** The folders and files each kind of check reads, before the paths its code names (the result cache's inputs). */
export const RUST_INPUTS = ["crates", "Cargo.toml", "Cargo.lock", ".cargo", "rust-toolchain", "rust-toolchain.toml", "clippy.toml", "rustfmt.toml", "tests"];
export const SCRIPT_INPUTS = ["scripts", "tests/fixtures", "deploy/nova-connect"];
/** The Nova Connect Worker's tests, which run with the script tests (ci.yml's scripts job runs both). */
export const WORKER_TESTS = /^deploy\/nova-connect\/test\/[^/]+\.test\.mjs$/;
export const SITE_INPUTS = ["site", "site-nova"];
export const DESKTOP_INPUTS = ["desktop", "Nova-Electron.cmd", "scripts/desktop-check.mjs", ".claude/skills/verify-nova/verify-nova.mjs", "docs/design/v2", "docs/brand", "assets", "tests/fixtures"];

/** npm's CLI beside this node: next to node.exe on Windows, under ../lib elsewhere. With neither, the Windows path fails the step. */
export function npmCliPath(execPath, exists) {
  const dir = path.dirname(execPath), cli = path.join("node_modules", "npm", "bin", "npm-cli.js");
  const win = path.join(dir, cli), unix = path.join(dir, "..", "lib", cli);
  return !exists(win) && exists(unix) ? unix : win;
}

/** Shared inputs that widen the selection beyond their own rule. */
export const WIDE = [
  { re: /^(Cargo\.(toml|lock)|rust-toolchain|\.cargo\/)/, why: "a shared Rust input (lockfile, root manifest, toolchain): the whole workspace", workspace: true },
  // The root nextest config decides which crate tests run and how (tiers, threads): every crate test, not the site or desktop/.
  { re: /^\.config\/nextest\.toml$/, why: "the crate tests' nextest config: the whole workspace", workspace: true },
];

/** Every check `touched` can select, in report order. */
export const CHECKS = ["fmt", "clippy", "dependency check", "guards", "script tests", "formal checks", "site tests", "tools tests", "rust tests", "desktop tests", "app tests"];

// The formal checks' inputs and modelled state machines: one list, which ci.yml's formal job reaches by too.
import { FORMAL_PATHS } from "./ci-changes.mjs";

/** The contents of the string literals in a source text, one per entry. */
export function literals(text) {
  const out = [];
  for (const m of text.matchAll(/"((?:[^"\\\n]|\\.)*)"|'((?:[^'\\\n]|\\.)*)'|`((?:[^`\\]|\\.)*)`/g)) out.push((m[1] ?? m[2] ?? m[3]).replace(/\$\{[^}]*\}/g, " "));
  return out;
}

/** Rust or JS text without its line comments, so a path named in a comment is not a reference. */
export const stripLineComments = (text) => text.split("\n").filter((l) => !/^\s*\/\//.test(l)).join("\n");

/** The repository's top-level folders a test may walk by bare name. */
export const ROOT_FOLDERS = ["crates", "docs", "scripts", "tools", "site", "site-nova", ".github", "shots"];

/** The repo-relative modules a script imports by relative path (`./x.mjs`, `../tools/y.mjs`), from the file at `file`. */
export function relativeImports(text, file) {
  const out = new Set();
  for (const m of stripLineComments(text).matchAll(/(?:\bfrom\s*|\bimport\s*\(\s*|\bimport\s+)["'](\.{1,2}\/[^"']+)["']/g)) {
    const p = path.posix.normalize(path.posix.join(path.posix.dirname(file), m[1]));
    if (!p.startsWith("..")) out.add(p);
  }
  return out;
}

/** Repo-relative paths a source text names (tests/fixtures/..., crates/..., docs/...), forward-slashed. */
export function pathRefs(text) {
  const out = new Set();
  const code = stripLineComments(text);
  // A source that climbs from its crate to the repo root (CARGO_MANIFEST_DIR two up) names a root file by its bare name ("AGENTS.md"):
  // seq-mcp's command list test reads AGENTS.md that way. A bare name alone is a file in some temp dir, not a reference.
  const atRoot = /CARGO_MANIFEST_DIR/.test(code) && /"\.\.\/\.\."|\.ancestors\(\)\s*\.nth\(2\)|\.parent\(\)\s*\.unwrap\(\)\s*\.parent\(\)/.test(code);
  for (const lit of literals(code)) {
    // A folder named with its slash ("crates/", "desktop/src/") is a walk of that folder: codemap.test.mjs walks the
    // unit roots, and with the slash kept it never matched a path, so a new module turned main red (#1758).
    for (const m of lit.matchAll(/(?:^|[\s"'`(=])((?:crates|tests|docs|scripts|desktop|tools|site|site-nova|assets|app|\.github|shots)\/[\w./-]*|Cargo\.toml|Cargo\.lock|install\.(?:sh|ps1))/g)) {
      // ...but only a whole one: "tools/{}" in a format string names no folder.
      if (m[1].endsWith("/") && /[^\s,;)]/.test(lit[m.index + m[0].length] ?? " ")) continue;
      out.add(norm(m[1]).replace(/\/+$/, ""));
    }
    if (atRoot && /^[A-Za-z][\w-]*\.(?:md|pkl|json|toml|ya?ml)$/.test(lit)) out.add(lit);
  }
  return out;
}

export function* walkFiles(dir, root) {
  let entries;
  try { entries = fs.readdirSync(dir, { withFileTypes: true }); } catch { return; }
  for (const e of entries) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) { if (!["node_modules", "target", "dist", ".git"].includes(e.name)) yield* walkFiles(p, root); }
    else if (e.isFile()) yield norm(path.relative(root, p));
  }
}

const trim = (xs, n) => xs.length <= n ? xs.join(", ") : `${xs.slice(0, n).join(", ")} and ${xs.length - n} more`;

/** Workspace crates from `cargo metadata`: package name -> crate dir, and name -> direct dependents' names. */
export function crateInfo(meta) {
  const crates = {}, deps = {}, uses = {};
  const memberDirs = new Set();
  for (const p of meta.packages ?? []) {
    const dir = norm(path.dirname(path.relative(meta.workspace_root ?? "", p.manifest_path)));
    crates[dir] = p.name;
    memberDirs.add(dir);
  }
  for (const n of meta.workspace_members ?? []) {
    const pkg = (meta.packages ?? []).find((p) => p.id === n);
    if (!pkg) continue;
    const dir = norm(path.dirname(path.relative(meta.workspace_root ?? "", pkg.manifest_path)));
    for (const d of pkg.dependencies ?? []) {
      const target = Object.entries(crates).find(([dd]) => crates[dd] === d.name);
      if (target) { (deps[target[1]] ??= new Set()).add(crates[dir]); (uses[crates[dir]] ??= new Set()).add(target[1]); }
    }
  }
  return { crates, deps, uses };
}

/** The checks a set of changed paths needs: { changed, rules, widened, run, selected, skipped, everything }. */
export const reachesDesktop = (f) => /^(desktop\/|Nova-Electron\.cmd$|scripts\/desktop-check\.mjs$|\.claude\/skills\/verify-nova\/verify-nova\.mjs$|docs\/design\/v2\/|docs\/brand\/|assets\/|tests\/fixtures\/fake-bins\/)/.test(f);
export function plan(changed, ctx) {
  const why = {}, rules = [], widened = [];
  const run = { fmt: [], fmtAll: false, clippy: new Set(), test: new Set(), workspace: false, depCheck: false, guards: false, scriptTests: false, formal: false, siteTests: false, scripts: new Set(), tools: false, desktop: false, app: false };
  const add = (check, w) => { (why[check] ??= []).push(w); };
  let everything = null;

  const workspace = (w) => { run.workspace = true; add("clippy", w); add("rust tests", w); };
  const pkgTests = (names, w) => { for (const n of names) { run.clippy.add(n); run.test.add(n); } add("clippy", w); add("rust tests", w); };
  const scriptTest = (t, w) => { run.scripts.add(t); add("script tests", w); };

  const scriptTests = [...ctx.files].filter((f) => /^scripts\/.*\.test\.mjs$/.test(f));
  const fixtureFiles = [...ctx.files].filter((f) => f.startsWith("tests/fixtures/"));

  for (const f of changed) {
    let rule = null;
    const base = ctx.baseText?.(f);
    const diff = ctx.diffLines?.(f) ?? "";
    // A path that no longer exists (the change deleted it, or the base's rename did) has nothing to check.
    if (/\.rs$/.test(f) && !/^app\//.test(f) && ctx.files.has(f)) run.fmt.push(f);
    const crateDir = Object.keys(ctx.crates).find((d) => f === `${d}/Cargo.toml` || f.startsWith(`${d}/`));
    const desktopInput = reachesDesktop(f);
    if (desktopInput || /^crates\/(seq-bridge|seq-shell|daemon|core|seq-providers)\//.test(f)) {
      run.desktop = true;
      add("desktop tests", f + " reaches the Electron desktop");
    }
    if (ctx.appCrates?.includes(crateDir)) { run.app = true; add("app tests", `${f} is in a crate the native window links`); }
    if (f.startsWith("desktop/") || f === "Nova-Electron.cmd") {
      rule = "desktop";
    } else if (crateDir) {
      rule = "rust-crate";
      const name = ctx.crates[crateDir];
      const withDeps = [name, ...[...(ctx.deps[name] ?? [])]];
      pkgTests(withDeps, `${f} is under ${crateDir} (${withDeps.length > 1 ? "and its direct dependents" : "its own tests"})`);
    } else if (/^scripts\//.test(f)) {
      rule = "scripts";
      const users = scriptTests.filter((t) => t === f || (ctx.references?.(f).scripts ?? []).some((x) => x.test === t));
      const direct = ctx.scriptUsers?.(f) ?? [];
      const all = [...new Set([...direct, ...users])];
      if (all.length) for (const t of all) scriptTest(t, `${path.posix.basename(t)} imports or names ${f}`);
      else { run.scriptTests = true; add("script tests", `${f} (scripts: no test imports or names it, so every script test)`); }
    } else if (/^tools\/verify\//.test(f)) { rule = "tools-verify"; run.tools = true; add("tools tests", `${f} (tools-verify)`); }
    else if (/^tools\//.test(f)) { rule = "tools"; run.tools = true; add("tools tests", `${f} (tools)`); }
    else if (/^(site|site-nova)\//.test(f)) { rule = "site"; run.scriptTests = true; run.siteTests = true; add("script tests", `${f} (site pages, deploy config and tests live under site/)`); add("site tests", `${f} (site pages and deploy config live under site/)`); }
    else if (/^deploy\/nova-connect\//.test(f)) {
      rule = "nova-connect";
      const worker = [...ctx.files].filter((x) => WORKER_TESTS.test(x));
      for (const t of worker) scriptTest(t, `${f} is the Nova Connect Worker, which its own tests cover`);
      if (!worker.length) { run.scriptTests = true; add("script tests", `${f} (no Worker test found, so every script test)`); }
    }
    else if (/^\.(claude|agents)\/skills\//.test(f) || f === "skills-lock.json") { rule = "agent-skills"; scriptTest("scripts/skill-evals.test.mjs", `${f} is checked by the skill eval tests`); }
    else if (/^\.(claude|agents)\//.test(f)) rule = "agent-docs";
    else if (/^docs\//.test(f) || /\.md$/.test(f) || /^(design|shots)\//.test(f) || f === "TICKET.txt") rule = "docs";
    else if (f === ".gitignore") { rule = "gitignore"; run.scriptTests = true; add("script tests", `${f} (only untracked files: no build or test reads it)`); }
    else if (/^(hk\.pkl|\.config\/hk\/)/.test(f)) { rule = "hooks"; run.scriptTests = true; add("script tests", `${f} (git hooks: they only run scripts, whose tests cover them)`); }
    else if (/^\.github\//.test(f)) { rule = "ci"; run.scriptTests = true; add("script tests", `${f} (.github: the workflow tests walk it)`); }
    else if (/^tests\//.test(f)) { rule = "fixtures"; run.scriptTests = true; add("script tests", `${f} (fixtures)`); }
    else if (/^install\.(sh|ps1)$/.test(f)) rule = "installer";
    else if (/^app\/(?!ui\/)/.test(f)) { rule = "app"; run.app = true; add("app tests", `${f} is the native window's, a workspace of its own`); }
    // #387: the hosted-Pages compat stubs (a retired-shell npm manifest, the root
    // delegation manifest) are guarded by the site script tests, not the Rust suite.
    else if (/^app\//.test(f) || /^(package(-lock)?\.json|\.nvmrc)$/.test(f)) { rule = "pages-compat"; run.scriptTests = true; add("script tests", `${f} (Pages compat surface: the site script tests guard it)`); }
    // The root Cargo.lock, Cargo.toml and toolchain: the whole Rust workspace (WIDE, below), not the site or tools.
    if (!rule && WIDE.some((x) => x.workspace && x.re.test(f))) rule = "shared inputs";
    if (!rule) { everything = everything ?? `${f} matches no rule`; rule = "unmapped"; }

    for (const w of WIDE.filter((x) => x.re.test(f))) {
      widened.push({ path: f, why: w.why });
      if (w.workspace) workspace(`${f} (widened: ${w.why})`);
    }
    const refs = ctx.references?.(f);
    if (refs) {
      for (const { pkg, why: w } of refs.crates) {
        if (pkg === "seq-guards") { run.guards = true; add("guards", `${pkg} ${w}`); } else pkgTests([pkg], `${pkg} ${w}`);
      }
      for (const { test: t, why: w } of refs.scripts) scriptTest(t, `${path.posix.basename(t)} ${w}`);
      for (const { test: t, why: w } of refs.sites ?? []) { run.siteTests = true; add("site tests", `${path.posix.basename(t)} ${w}`); }
    }
    if (GUARD_ROOTS.some((g) => f.startsWith(g))) { run.guards = true; add("guards", `${f} is under a guard scan root`); }
    if (FORMAL_PATHS.test(f)) { run.formal = true; add("formal checks", `${f} touches a formal spec or modelled state machine`); }
    rules.push({ path: f, rule });
  }

  if (everything) {
    run.fmt = []; run.fmtAll = true; run.workspace = true; run.depCheck = true; run.guards = true; run.scriptTests = true; run.formal = true; run.siteTests = true; run.tools = true; run.desktop = true; run.app = true;
    for (const c of CHECKS) add(c, `everything: ${everything}`);
  }
  if (run.fmt.length) add("fmt", `changed .rs files: ${trim(run.fmt, 4)}`);

  const selected = {}, skipped = {};
  const on = { fmt: run.fmt.length > 0 || run.fmtAll, clippy: run.clippy.size > 0 || run.workspace, "rust tests": run.test.size > 0 || run.workspace, "dependency check": run.depCheck, guards: run.guards, "script tests": run.scriptTests || run.scripts.size > 0, "formal checks": run.formal, "site tests": run.siteTests, "tools tests": run.tools, "desktop tests": run.desktop, "app tests": run.app };
  const paths = changed.map((p) => `${p} [${rules.find((r) => r.path === p).rule}]`);
  for (const c of CHECKS) {
    if (on[c]) selected[c] = trim([...new Set(why[c] ?? ["selected"])], 4);
    else if (c !== "dependency check") skipped[c] = `not affected: ${skipReason(c)}`;
  }
  return { everything: !!everything, changed, rules, widened, run, selected, skipped };
}

export function gateCacheInputs(p) {
  const inputs = p.inputs ?? {};
  const out = new Set();
  const add = (xs) => { for (const x of xs ?? []) out.add(x); };
  const whole = ["."];
  const rust = inputs.rust ?? whole, scripts = inputs.scripts ?? whole, site = inputs.site ?? whole;
  const sel = p.selected ?? {};
  if (sel.fmt || sel.clippy || sel["rust tests"] || sel["dependency check"]) {
    const names = [...new Set([...(p.run?.clippy ?? []), ...(p.run?.test ?? [])])];
    add(typeof inputs.rustFor === "function" ? inputs.rustFor(names, !!(p.run?.workspace || p.run?.depCheck)) ?? whole : rust);
    if (sel["dependency check"]) add(["scripts/deps-check.mjs"]);
  }
  if (sel.guards) add(inputs.guards ?? whole);
  if (sel["script tests"]) add(scripts);
  if (sel["formal checks"]) add(["docs/formal", "scripts/formal-check.mjs", "crates/core/src/approval.rs", "crates/core/src/failover.rs", "crates/seq-providers/src/failover.rs"]);
  if (sel["site tests"]) add(site);
  if (sel["tools tests"]) add(["tools"]);
  if (sel["desktop tests"]) add(inputs.desktop ?? whole);
  if (sel["app tests"]) add(inputs.app ?? whole);
  return [...out].sort();
}

function skipReason(check) {
  const need = {
    fmt: "no changed .rs file",
    clippy: "no changed path under crates/, and no Cargo.lock or shared input",
    "rust tests": "no changed path under crates/, no fixture or shared input, and no crate names a changed path",
    guards: "no changed path under a guard scan root (crates/, tests/, docs/, scripts/, desktop/, Cargo.toml)",
    "script tests": "no changed path under scripts/, site/, .github/, tests/ or deploy/nova-connect/, and no script names a changed path",
    "formal checks": "no formal spec or modelled state machine changed",
    "site tests": "no changed path under site/ or site-nova/",
    "tools tests": "no changed path under tools/",
    "app tests": "no changed path under app/ (but app/ui/) or in a crate the native window links",
    "desktop tests": "no changed path reaches the Electron desktop (desktop/, the crates it links, its assets and fake agents)",
  };
  return need[check] ?? "no rule selected it";
}

/** The source texts of the repo the changed paths touch: who references what. */
export function buildContext(root, { meta, diffLines = () => "", baseText = () => null } = {}) {
  const { crates, deps, uses } = crateInfo(meta ?? {});
  const files = new Set(walkFiles(root, root));
  const read = (f) => { try { return fs.readFileSync(path.join(root, f), "utf8"); } catch { return ""; } };
  const appCrates = [...read("app/Cargo.toml").matchAll(/\bpath = "\.\.\/(crates\/[\w-]+)"/g)].map((m) => m[1]);
  const scriptTests = [...files].filter((f) => /^scripts\/.*\.test\.mjs$/.test(f));
  const siteTests = [...files].filter((f) => /^(site|site-nova)\/tests\/.*\.test\.mjs$/.test(f));
  const inSite = (p) => /^(site|site-nova)\//.test(p);
  const relRefs = (f, base, text) => {
    const out = new Set(), stripped = stripLineComments(text);
    for (const m of stripped.matchAll(/include(?:_str|_bytes)!\(\s*"([^"]+)"/g)) {
      const p = path.posix.normalize(path.posix.join(path.posix.dirname(f), m[1])).replace(/\/+$/, "");
      if (p && p !== "." && !p.startsWith("..")) out.add(p);
    }
    for (const lit of literals(stripped)) {
      if (!/^\/?(?:\.\.\/)+[\w.-][\w./-]*$/.test(lit)) continue;
      const p = path.posix.normalize(path.posix.join(base, lit.replace(/^\//, ""))).replace(/\/+$/, "");
      if (p && p !== "." && !p.startsWith("..")) out.add(p);
    }
    return out;
  };
  const scriptRefs = new Map();
  // What a script test reaches through its imports, transitively: verify.test.mjs imports verify.mjs, which imports remote-gate.mjs,
  // so a remote-gate.mjs change runs verify.test.mjs too.
  const importClosure = (t) => {
    const seen = new Set(), todo = [t];
    while (todo.length) { const f = todo.pop(); for (const p of relativeImports(read(f), f)) if (!seen.has(p) && files.has(p)) { seen.add(p); todo.push(p); } }
    return seen;
  };
  const refsOfScript = (t) => {
    if (!scriptRefs.has(t)) {
      const refs = { files: new Set(), dirs: new Set() };
      // Site tests also name paths relative to their own folder (../../docs/x).
      const text = inSite(t) ? read(t).replace(/(?<=["'`])(?:\.\.\/)+/g, "") : read(t);
      for (const p of pathRefs(text)) (p.includes(".") ? refs.files : refs.dirs).add(p);
      if (!inSite(t)) {
        for (const p of importClosure(t)) refs.files.add(p);
        // A root folder named bare (`join(root, "scripts")`) is a walk of it too: spawn-flags.test.mjs walks scripts/ that way, and with
        // no slash it named nothing, so a scripts change never ran it (Nov 23: a windowsHide red reached main via #2114 and #2117).
        // Script tests only: in Rust sources a bare "docs" or "tools" is rarely a walk, and would run crates for every doc change.
        for (const lit of literals(stripLineComments(text))) if (ROOT_FOLDERS.includes(lit)) refs.dirs.add(lit);
      }
      scriptRefs.set(t, refs);
    }
    return scriptRefs.get(t);
  };
  const crateDirs = Object.keys(crates);
  const crateRefs = new Map();
  const refsOfCrate = (d) => {
    if (!crateRefs.has(d)) {
      const refs = { files: new Set(), dirs: new Set() };
      try {
        for (const f of walkFiles(path.join(root, d), root)) {
          const text = read(f);
          for (const p of new Set([...pathRefs(text), ...relRefs(f, d, text)])) (p.includes(".") ? refs.files : refs.dirs).add(p);
        }
      } catch {}
      crateRefs.set(d, refs);
    }
    return crateRefs.get(d);
  };
  const scriptUsers = (f) => scriptTests.filter((t) => refsOfScript(t).files.has(f));
  const references = (f) => {
    const cratesOut = [];
    for (const d of crateDirs) {
      const r = refsOfCrate(d);
      if (r.files.has(f)) cratesOut.push({ pkg: crates[d], why: `names ${f}` });
      else if (r.dirs.has(f)) cratesOut.push({ pkg: crates[d], why: `walks ${f}`, walked: f });
      else { const w = [...r.dirs].find((x) => f.startsWith(`${x}/`)); if (w) cratesOut.push({ pkg: crates[d], why: `walks ${w}, which holds ${f}`, walked: w }); }
    }
    const testsNaming = (tests) => tests.flatMap((t) => {
      const r = refsOfScript(t);
      if (r.files.has(f)) return [{ test: t, why: `names ${f}` }];
      const w = [...r.dirs].find((x) => f.startsWith(`${x}/`));
      return w ? [{ test: t, why: `walks ${w}, which holds ${f}`, walked: w }] : [];
    });
    return { crates: cratesOut, scripts: testsNaming(scriptTests), sites: inSite(f) ? [] : testsNaming(siteTests) };
  };
  // The input paths of each kind of check, for the result cache.
  const inputs = () => {
    const outside = (own, refs) => [...new Set(refs)].filter((p) => !own.some((o) => p === o || p.startsWith(`${o}/`))).sort();
    const rustRefs = crateDirs.flatMap((d) => [...refsOfCrate(d).files, ...refsOfCrate(d).dirs]);
    const scriptRefsAll = scriptTests.flatMap((t) => [...refsOfScript(t).files, ...refsOfScript(t).dirs]);
    const guardDir = Object.entries(crates).find(([, n]) => n === "seq-guards")?.[0];
    const guardBase = [...new Set(GUARD_ROOTS.map((p) => p.replace(/\/+$/, "")))];
    const guardRefs = guardDir ? [...refsOfCrate(guardDir).files, ...refsOfCrate(guardDir).dirs] : [];
    const guards = guardDir ? [...guardBase, ...outside(guardBase, guardRefs)] : ["."];
    const shared = RUST_INPUTS.filter((p) => !["crates", "tests"].includes(p));
    const rustFor = (names, workspace = false) => {
      const known = new Set(Object.values(crates));
      const seed = workspace ? [...known] : [...new Set(names)];
      if (!known.size || !seed.length || seed.some((n) => !known.has(n))) return null;
      const closure = new Set(seed);
      for (let grew = true; grew;) {
        grew = false;
        for (const n of [...closure]) for (const dep of uses?.[n] ?? []) if (!closure.has(dep)) { closure.add(dep); grew = true; }
      }
      const dirs = Object.entries(crates).filter(([, n]) => closure.has(n)).map(([d]) => d);
      const refs = dirs.flatMap((d) => [...refsOfCrate(d).files, ...refsOfCrate(d).dirs]);
      const own = [...new Set([...shared, "tests", ...dirs])];
      return [...own, ...outside(own, refs)];
    };
    return {
      rust: [...RUST_INPUTS, ...outside(RUST_INPUTS, rustRefs)],
      rustFor,
      scripts: [...SCRIPT_INPUTS, ...outside(SCRIPT_INPUTS, scriptRefsAll)],
      site: [...SITE_INPUTS],
      guards,
      app: ["app", "Cargo.toml", ...appCrates],
      // The desktop check builds seq-bridge and seqd: those crates, what they link, and the paths their sources name.
      desktop: [...DESKTOP_INPUTS, ...(rustFor(["seq-bridge", "sequence-daemon"]) ?? ["."])],
    };
  };
  const siteRefs = () => [...new Set(siteTests.flatMap((t) => [...refsOfScript(t).files, ...refsOfScript(t).dirs]))].filter((p) => !inSite(p)).sort();
  return { crates, deps, files, appCrates, scriptUsers, references, diffLines, baseText, inputs: () => { const i = inputs(); return { ...i, site: [...(i.site ?? []), ...siteRefs()] }; } };
}

// ---------------------------------------------------------------- from a git checkout

function git(root, args) {
  const r = spawnSync("git", ["-C", root, ...args], { encoding: "utf8", windowsHide: true, maxBuffer: 1 << 28 });
  return (r.stdout ?? "").trim();
}

/** The commit this checkout's own diff is measured from: `base` while it stays an ancestor of HEAD, else the
 *  merge-base, so a base that moved ahead after the last fetch cannot name paths this worktree does not have. */
function laneBase(root, base) {
  const anc = spawnSync("git", ["-C", root, "merge-base", "--is-ancestor", base, "HEAD"], { encoding: "utf8", windowsHide: true });
  if (anc.status === 0) return { ref: base, stale: false };
  const mb = git(root, ["merge-base", base, "HEAD"]);
  return mb ? { ref: mb, stale: true } : { ref: base, stale: false };
}

/** Paths changed against `base`: committed and uncommitted plus untracked, renames as delete and add.
 *  A `base` that is not an ancestor of HEAD diffs against the merge-base instead; the array then carries
 *  `diffBase` and `baseWarning` (non-enumerable) for repoPlan to reuse and print. */
export function changedPaths(root, base) {
  const { ref, stale } = laneBase(root, base);
  const names = (r) => git(root, ["diff", "--name-only", "--no-renames", r]).split("\n").map((x) => x.trim()).filter(Boolean);
  const untracked = git(root, ["ls-files", "--others", "--exclude-standard"]).split("\n").map((x) => x.trim()).filter(Boolean);
  const paths = [...new Set([...names(ref), ...untracked])];
  const extra = { diffBase: ref };
  if (stale) {
    const lane = new Set(paths);
    const missing = names(base).filter((p) => !lane.has(p) && !fs.existsSync(path.join(root, p))).length;
    extra.baseWarning = `base ${git(root, ["rev-parse", "--verify", `${base}^{commit}`]) || base} is not an ancestor of HEAD: ${missing} changed paths are not in this worktree`;
  }
  for (const [k, v] of Object.entries(extra)) Object.defineProperty(paths, k, { value: v });
  return paths;
}

/** The changed lines of one file (both sides of the diff; the whole file when untracked). */
export const diffLinesFor = (root, base) => (f) => {
  const d = git(root, ["diff", "-U0", "--no-renames", base, "--", f]);
  if (d) return d.split("\n").filter((l) => /^[+-]/.test(l) && !/^(\+\+\+|---)/.test(l)).join("\n");
  try { return fs.readFileSync(path.join(root, f), "utf8"); } catch { return ""; }
};

/** A file's text at `base`, or null when it did not exist there. */
export const baseTextFor = (root, base) => (f) => {
  const r = spawnSync("git", ["-C", root, "show", `${base}:${f}`], { encoding: "utf8", windowsHide: true, maxBuffer: 1 << 28 });
  return r.status === 0 ? r.stdout : null;
};

/** The plan for the checkout at `root` against `base`. */
export function repoPlan(root, base, { env = process.env, cargo = "cargo" } = {}) {
  const changed = changedPaths(root, base);
  if (changed.baseWarning) console.log(changed.baseWarning);
  const ref = changed.diffBase ?? base;
  const r = spawnSync(cargo, ["metadata", "--no-deps", "--format-version", "1"], { cwd: root, env, encoding: "utf8", windowsHide: true, maxBuffer: 1 << 28 });
  let meta;
  try { if (r.status === 0) meta = JSON.parse(r.stdout); } catch {}
  if (!meta?.packages) {
    const p = plan(changed, { crates: {}, deps: {}, files: new Set(walkFiles(root, root)), references: () => ({ crates: [], scripts: [] }), diffLines: () => "", baseText: () => null });
    if (changed.some((f) => RUST_INPUTS.some((input) => f === input || f.startsWith(`${input}/`)))) { p.run.workspace = true; p.selected.clippy = "cargo metadata unavailable: selecting the whole workspace"; p.selected["rust tests"] = "cargo metadata unavailable: selecting the whole workspace"; delete p.skipped.clippy; delete p.skipped["rust tests"]; }
    return p;
  }
  const ctx = buildContext(root, { meta, diffLines: diffLinesFor(root, ref), baseText: baseTextFor(root, ref) });
  const p = plan(changed, ctx);
  Object.defineProperty(p, "inputs", { get: ctx.inputs, enumerable: false });
  return p;
}

// `node scripts/touched.mjs --json <changed path> [...]`: the plan for explicit paths on stdout (the seq-mcp `repo
// affected` tool's answer). verify.mjs keeps planning diffs through repoPlan; this reads no git state, so an agent
// can ask what paths it has not written yet would select. With cargo metadata unavailable the crate rules are empty
// and a crates/ path fails closed to "everything".
if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  const paths = process.argv.slice(3);
  if (process.argv[2] !== "--json" || !paths.length) {
    console.error("usage: node scripts/touched.mjs --json <changed path> [...]");
    process.exit(64);
  }
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  const r = spawnSync("cargo", ["metadata", "--no-deps", "--format-version", "1"], { cwd: root, encoding: "utf8", windowsHide: true, maxBuffer: 1 << 28 });
  let meta;
  try { if (r.status === 0) meta = JSON.parse(r.stdout); } catch {}
  const p = plan(paths.map(norm), buildContext(root, { meta: meta?.packages ? meta : {} }));
  console.log(JSON.stringify({ everything: p.everything, changed: p.changed, rules: p.rules, selected: p.selected, skipped: p.skipped }));
}
