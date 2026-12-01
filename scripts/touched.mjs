#!/usr/bin/env node
// Which checks a changed path needs, one rule per path (the table a touched report prints). The rules:
//   rust-crate      crates/<c>/**                              clippy + test for <c> and its direct dependents
//   native          native/**                                  the native app's cargo tests (its own workspace)
//   scripts         scripts/**                                 the script tests that import or name it, else all of them
//   tools-verify    tools/verify/**                            tools tests
//   tools-fidelity  tools/fidelity/**                          fidelity tests
//   tools           tools/** (the rest)                        tools tests
//   site            site/**, site-nova/**                      the site checks (deploy config and the site page tests)
//   pages-compat    app/**, root package*.json, .nvmrc         the hosted-Pages compat stubs (site script tests)
//   agent-skills    .claude/skills/**, .agents/skills/**,      guards and the skill eval tests
//                   skills-lock.json
//   agent-docs      .claude/**, .agents/** (the rest)          no checks
//   docs            docs/**, *.md, TICKET.txt, design/**, shots/**
//   gitignore       .gitignore                                 script tests (it names untracked files only)
//   hooks           hk.pkl, .config/hk/**                      script tests (the hooks only call scripts/verify.mjs)
//   ci              .github/**                                 script tests (scripts/ci-workflow.test.mjs walks .github)
//   fixtures        tests/fixtures/**                          script tests and the guards
//   shared inputs   Cargo.toml, Cargo.lock, toolchain files    the whole workspace
//   unmapped        anything else                              everything (a path no rule knows cannot be assumed safe)
// Any changed path under a guard scan root also selects the guards; a script test, site test or crate whose source names the path joins in.

import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

export const norm = (p) => p.replaceAll("\\", "/");

/** Directories the source guards scan (crates/seq-guards/tests), so a change there needs the guards. */
export const GUARD_ROOTS = ["crates/", "tests/", "docs/", "scripts/", "native/", ".claude/skills/", ".agents/skills/", "Cargo.toml", "skills-lock.json"];

/** The folders and files each kind of check reads, before the paths its code names (the result cache's inputs). */
export const RUST_INPUTS = ["crates", "Cargo.toml", "Cargo.lock", ".cargo", "rust-toolchain", "rust-toolchain.toml", "clippy.toml", "rustfmt.toml", "tests"];
export const SCRIPT_INPUTS = ["scripts", "tests/fixtures"];
export const SITE_INPUTS = ["site", "site-nova"];

/** npm's CLI beside this node: next to node.exe on Windows, under ../lib elsewhere. With neither, the Windows path fails the step. */
export function npmCliPath(execPath, exists) {
  const dir = path.dirname(execPath), cli = path.join("node_modules", "npm", "bin", "npm-cli.js");
  const win = path.join(dir, cli), unix = path.join(dir, "..", "lib", cli);
  return !exists(win) && exists(unix) ? unix : win;
}

/** Shared inputs that widen the selection beyond their own rule. */
export const WIDE = [
  { re: /^(Cargo\.(toml|lock)|rust-toolchain|\.cargo\/)/, why: "a shared Rust input (lockfile, root manifest, toolchain): the whole workspace", workspace: true },
  // The root nextest config decides which crate tests run and how (tiers, threads): every crate test, not the site or native/.
  { re: /^\.config\/nextest\.toml$/, why: "the crate tests' nextest config: the whole workspace", workspace: true },
];

/** Every check `touched` can select, in report order. */
export const CHECKS = ["fmt", "clippy", "dependency check", "guards", "script tests", "formal checks", "site tests", "tools tests", "fidelity tests", "rust tests", "native tests"];

const FORMAL_PATHS = /^(docs\/formal\/|scripts\/formal-check\.mjs$|crates\/core\/src\/(approval|failover)\.rs$|crates\/seq-providers\/src\/failover\.rs$)/;

/** The contents of the string literals in a source text, one per entry. */
export function literals(text) {
  const out = [];
  for (const m of text.matchAll(/"((?:[^"\\\n]|\\.)*)"|'((?:[^'\\\n]|\\.)*)'|`((?:[^`\\]|\\.)*)`/g)) out.push((m[1] ?? m[2] ?? m[3]).replace(/\$\{[^}]*\}/g, " "));
  return out;
}

/** Rust or JS text without its line comments, so a path named in a comment is not a reference. */
export const stripLineComments = (text) => text.split("\n").filter((l) => !/^\s*\/\//.test(l)).join("\n");

/** The repository's top-level folders a test may walk by bare name. */
export const ROOT_FOLDERS = ["crates", "docs", "scripts", "native", "tools", "site", "site-nova", ".github", "shots"];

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
    // A folder named with its slash ("crates/", "native/app/src/") is a walk of that folder: codemap.test.mjs walks the
    // three unit roots, and with the slash kept it never matched a path, so a new module turned main red (#1758).
    for (const m of lit.matchAll(/(?:^|[\s"'`(=])((?:crates|tests|docs|scripts|native|tools|site|site-nova|assets|app|\.github|shots)\/[\w./-]*|Cargo\.toml|Cargo\.lock|install\.(?:sh|ps1))/g)) {
      // ...but only a whole one: "tools/{}" in a format string names no folder.
      if (m[1].endsWith("/") && /[^\s,;)]/.test(lit[m.index + m[0].length] ?? " ")) continue;
      out.add(norm(m[1]).replace(/\/+$/, ""));
    }
    if (atRoot && /^[A-Za-z][\w-]*\.(?:md|pkl|json|toml|ya?ml)$/.test(lit)) out.add(lit);
  }
  return out;
}

/** The scenes area a native file belongs to, as the test path prefix its unit tests carry, or null for shared native code (kit,
 *  shell, data, the scenes crate's own top-level files, pages/mod.rs, tokens and foundations, any Cargo file), which every native test covers.
 *  Owner, Nov 20 2026: a push runs the checks its change can reach; the whole native suite is for shared code and the batch. */
export function nativeArea(f) {
  const m = f.match(/^native\/scenes\/src\/(?:(pages)\/([a-z_]+)(?:\/|\.rs$)|(chat)\/)/);
  if (!m) return null;
  if (m[3]) return "chat::";
  return ["mod", "tokens", "foundations"].includes(m[2]) ? null : `pages::${m[2]}::`;
}

/** The lib-test module path of a crate-relative source file (src/pages/home/mod.rs -> pages::home), or null for a crate root
 *  (src/lib.rs, src/main.rs) or a file outside src/. */
export function libModule(rel) {
  if (!/^src\/.+\.rs$/.test(rel) || /^src\/(lib|main)\.rs$/.test(rel)) return null;
  return rel.slice(4, -3).replace(/\/mod$/, "").split("/").join("::");
}

/** The lib-test name prefix of a scenes source file: src/pages/foundations/usage_corner.rs -> pages::foundations::usage_corner::. */
export function scenesModule(f) {
  const rel = f.replace(/^native\/scenes\/src\//, "").replace(/\.rs$/, "").replace(/\/mod$/, "");
  return `${rel.split("/").join("::")}::`;
}

/**
 * The scenes source files a change to `start` can reach. Scenes reaches another module's items only by its path (no `pub use`
 * re-exports them), so a file reaches every scenes file that names its module (`usage_corner::`, `::usage_corner`), and through a file
 * in no page area (foundations, chat.rs, a shared helper) every file that names that one in turn. A page area's file stops the walk: the
 * area's tests run whole. `files` maps path -> comment-stripped text. Null, for every scenes test, for the crate's roots (lib.rs, a
 * mod.rs, tokens.rs), a file that exports a macro, a module some file re-exports with `pub use`, and a reach over half the crate.
 */
export function scenesReach(start, files, { areaOf = nativeArea, limit = 0.5 } = {}) {
  if (/(?:^native\/scenes\/src\/lib\.rs|\/mod\.rs|\/tokens\.rs)$/.test(start)) return null;
  const reached = new Set([start]), queue = [start];
  while (queue.length) {
    const f = queue.shift(), stem = path.posix.basename(f, ".rs");
    if (/#\[macro_export\]/.test(files.get(f) ?? "")) return null;
    // lib.rs's `pub use x::{A, B}` hands A and B to other crates (sequence, scenes/tests: the area clause runs them) and to this crate
    // as crate::A; any other `pub use` of x hands its items out under a path this walk does not follow.
    const reexport = new RegExp(`^\\s*pub(?:\\([^)]*\\))?\\s+use\\b([^;]*\\b${stem}\\b[^;]*);`, "m");
    const lib = files.get("native/scenes/src/lib.rs")?.match(reexport)?.[1];
    const aliases = lib ? [...(lib.match(/\{([^}]*)\}/)?.[1] ?? lib.split("::").at(-1)).matchAll(/\w+/g)].map((m) => m[0]).filter((w) => w !== "self") : [];
    const names = new RegExp(`\\b${stem}::|::${stem}\\b${aliases.length ? `|\\bcrate::(?:\\{[^}]*\\b)?(?:${aliases.join("|")})\\b` : ""}`);
    for (const [g, text] of files) {
      if (reached.has(g) || g.endsWith("/src/lib.rs") || !names.test(text)) continue;
      // A parent's `pub mod x;` only declares it; a `pub use ...x...` hands its items out under another path.
      if (reexport.test(text)) return null;
      reached.add(g);
      if (!areaOf(g)) queue.push(g);
    }
    if (reached.size > files.size * limit) return null;
  }
  return reached;
}

/**
 * The native workspace's crate graph, from native/Cargo.toml's members and each member's manifest: dir -> package name, and name ->
 * every member that depends on it, itself included, transitively. A change in kit reaches shell, scenes and the app; one in scenes
 * never reaches kit; the app and a test file are leaves (Nov 23 2026: 203 of 271 native steps ran the whole suite).
 */
export function nativeGraph(workspace, manifests) {
  const members = (workspace.match(/^\s*members\s*=\s*\[([^\]]*)\]/m)?.[1] ?? "").match(/"[^"]+"/g)?.map((m) => `native/${m.slice(1, -1)}`) ?? [];
  const crates = {};
  for (const d of members) { const n = (manifests[d] ?? "").match(/^\s*name\s*=\s*"([^"]+)"/m)?.[1]; if (n) crates[d] = n; }
  const names = Object.values(crates), uses = {};
  for (const [d, n] of Object.entries(crates)) {
    const deps = (manifests[d] ?? "").split(/^\s*\[/m).filter((s) => /^[^\]]*dependencies\]/.test(s)).join("\n");
    uses[n] = names.filter((o) => o !== n && new RegExp(`^\\s*${o.replace(/[-.]/g, "\\$&")}\\s*(?:\\.workspace\\s*)?=`, "m").test(deps));
  }
  const dependents = {};
  for (const n of names) {
    const out = new Set([n]);
    for (let grew = true; grew;) { grew = false; for (const m of names) if (!out.has(m) && uses[m].some((u) => out.has(u))) { out.add(m); grew = true; } }
    dependents[n] = out;
  }
  return { crates, dependents };
}

/**
 * Which test binary each file under a native crate's tests/ is compiled into, from the crate's manifest: its `[[test]]` targets, the
 * `tests/<name>.rs` files cargo finds itself unless `autotests = false`, and every module file a target root pulls in with `mod x;` or
 * `#[path = "x.rs"] mod x;`. A file in no binary is absent: nextest's `binary(name)` must name a real target or the filterset fails to
 * parse (Nov 23 2026: kit's tests/glide.rs, rev1244.rs, ... are modules of its one `integration` binary). `files` are crate-relative.
 */
export function nativeTestTargets(manifest, files, read) {
  const have = new Set(files), roots = new Map(), out = new Map();
  for (const block of manifest.split(/^\s*\[\[test\]\]\s*$/m).slice(1)) {
    const body = block.split(/^\s*\[/m)[0], name = body.match(/^\s*name\s*=\s*"([^"]+)"/m)?.[1];
    if (name) roots.set(body.match(/^\s*path\s*=\s*"([^"]+)"/m)?.[1] ?? `tests/${name}.rs`, name);
  }
  if (!/^\s*autotests\s*=\s*false\b/m.test(manifest)) {
    for (const f of files) { const n = f.match(/^tests\/([\w-]+)(?:\.rs|\/main\.rs)$/)?.[1]; if (n && ![...roots.values()].includes(n)) roots.set(f, n); }
  }
  // Each entry is `bin` for a target root and `bin@a::b` for a module file (its test names start `a::b::`); a file two binaries
  // include (a shared helper) is in both.
  const queue = [...roots].map(([f, name]) => [path.posix.normalize(f), name, true, ""]);
  while (queue.length) {
    const [f, name, root, mod] = queue.shift();
    const entry = mod ? `${name}@${mod}` : name;
    if (!have.has(f) || out.get(f)?.includes(entry)) continue;
    out.set(f, [...(out.get(f) ?? []), entry]);
    // A root's (or a mod.rs's) `mod x;` sits beside it; any other module's sits in its own folder.
    const dir = root || /\/(?:mod|main|lib)\.rs$/.test(f) ? path.posix.dirname(f) : f.replace(/\.rs$/, "");
    for (const m of stripLineComments(read(f) ?? "").matchAll(/(?:#\[path\s*=\s*"([^"]+)"\]\s*)?(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;/g)) {
      const at = m[1] ? [path.posix.join(path.posix.dirname(f), m[1])] : [`${dir}/${m[2]}.rs`, `${dir}/${m[2]}/mod.rs`];
      for (const g of at) queue.push([path.posix.normalize(g), name, false, mod ? `${mod}::${m[2]}` : m[2]]);
    }
  }
  return out;
}

/** The native packages a push's nextest run names with -p: the whole packages it selected, the scenes and app packages an area
 *  change runs, and each single test binary's package. */
export function nativePackages(run) {
  const out = new Set(run.nativePkgs ?? []);
  if (run.nativeAreas.size) { out.add("nova-scenes"); out.add("sequence"); }
  for (const b of [...(run.nativeBins ?? []), ...(run.nativeLibs ?? [])]) out.add(b.split(":")[0]);
  return [...out].sort();
}

/** The nextest filter a push runs in native/: each selected package whole, the changed scenes areas' unit tests with every scenes
 *  integration test (the cross-page scans) and the app's, and each changed test file's own binary; null for the whole suite. */
export function nativeFilter(run) {
  if (!run.native || run.nativeAll) return null;
  const pkgs = run.nativePkgs ?? new Set(), parts = [...pkgs].sort().map((p) => `package(${p})`);
  if (run.nativeAreas.size) {
    const areas = [...run.nativeAreas].sort().map((a) => `test(/^${a}/)`).join(" | ");
    if (!pkgs.has("nova-scenes")) parts.push(`(package(nova-scenes) & kind(lib) & (${areas}))`, "(package(nova-scenes) & kind(test))");
    if (!pkgs.has("sequence")) parts.push("package(sequence)");
  }
  // A unit-test module that reads a changed path (`pkg:a::b`) runs alone, unless its package is selected whole.
  for (const l of [...(run.nativeLibs ?? [])].sort()) {
    const p = l.slice(0, l.indexOf(":")), m = l.slice(p.length + 1);
    if (!pkgs.has(p)) parts.push(`(package(${p}) & kind(lib) & test(/^${m}::/))`);
  }
  // A module file's entry (`pkg:bin@a::b`) runs only that module's tests, unless its whole binary is selected too.
  const bins = new Set(run.nativeBins ?? []);
  for (const b of [...bins].sort()) {
    const p = b.slice(0, b.indexOf(":")), [bin, mod] = b.slice(b.indexOf(":") + 1).split("@");
    if (pkgs.has(p) || (mod && bins.has(`${p}:${bin}`))) continue;
    parts.push(mod ? `(package(${p}) & binary(${bin}) & test(/^${mod}::/))` : `(package(${p}) & binary(${bin}))`);
  }
  return parts.length ? parts.join(" | ") : null;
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
export function plan(changed, ctx) {
  const why = {}, rules = [], widened = [];
  const run = { fmt: [], fmtAll: false, clippy: new Set(), test: new Set(), workspace: false, depCheck: false, guards: false, scriptTests: false, formal: false, siteTests: false, scripts: new Set(), tools: false, fidelity: false, native: false, nativeAll: false, nativeAreas: new Set(), nativePkgs: new Set(), nativeBins: new Set(), nativeLibs: new Set() };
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
    // native/ is its own workspace and was never rustfmt-conformed (CI's cargo fmt covers the root
    // workspace only); per-file rustfmt also recurses into whole module trees. Exempt until a mass fmt.
    // A path that no longer exists (the change deleted it, or the base's rename did) has nothing to check.
    if (/\.rs$/.test(f) && !/^(app|native)\//.test(f) && ctx.files.has(f)) run.fmt.push(f);
    const crateDir = Object.keys(ctx.crates).find((d) => f === `${d}/Cargo.toml` || f.startsWith(`${d}/`));
    if (crateDir) {
      rule = "rust-crate";
      const name = ctx.crates[crateDir];
      const withDeps = [name, ...[...(ctx.deps[name] ?? [])]];
      pkgTests(withDeps, `${f} is under ${crateDir} (${withDeps.length > 1 ? "and its direct dependents" : "its own tests"})`);
    } else if (/^native\//.test(f)) {
      rule = "native"; run.native = true; let reached;
      const g = ctx.native, dir = g && Object.keys(g.crates).find((d) => f.startsWith(`${d}/`)), name = dir && g.crates[dir];
      const rel = dir && f.slice(dir.length + 1), area = nativeArea(f), inTests = !!rel?.startsWith("tests/");
      const bins = inTests ? g.tests?.[dir]?.get(rel) ?? [] : [];
      if (!g && area) { run.nativeAreas.add(area); add("native tests", `${f} is in ${area} (that area's tests and the scenes scans)`); }
      else if (!name) { run.nativeAll = true; add("native tests", `${f} is native workspace configuration: every native test`); }
      else if (bins.length) { for (const b of bins) run.nativeBins.add(`${name}:${b}`); add("native tests", `${f} is a test file: ${bins.map((b) => b.includes("@") ? `the ${b.split("@")[1]} tests of ${name} ${b.split("@")[0]}` : `its own binary (${name} ${b})`).join(", ")}`); }
      else if (inTests) { run.nativePkgs.add(name); add("native tests", `${f} is in ${name}'s tests but in no test binary found: the tests of ${name}`); }
      else if (area) { run.nativeAreas.add(area); add("native tests", `${f} is in ${area} (that area's tests and the scenes scans)`); }
      else if (name === "nova-scenes" && rel.startsWith("src/") && ctx.scenesReach && (reached = ctx.scenesReach(f))) {
        const prefixes = [...new Set([...reached].map((x) => nativeArea(x) ?? scenesModule(x)))].sort();
        for (const a of prefixes) run.nativeAreas.add(a);
        add("native tests", `${f} is named by ${reached.size - 1} other scenes file(s): the ${prefixes.join(", ")} tests and the scenes scans`);
      } else { const reach = [...g.dependents[name]].sort(); for (const n of reach) run.nativePkgs.add(n); add("native tests", `${f} is in ${name}: the tests of ${reach.join(", ")}`); }
    } else if (/^scripts\//.test(f)) {
      rule = "scripts";
      const users = scriptTests.filter((t) => t === f || (ctx.references?.(f).scripts ?? []).some((x) => x.test === t));
      const direct = ctx.scriptUsers?.(f) ?? [];
      const all = [...new Set([...direct, ...users])];
      if (all.length) for (const t of all) scriptTest(t, `${path.posix.basename(t)} imports or names ${f}`);
      else { run.scriptTests = true; add("script tests", `${f} (scripts: no test imports or names it, so every script test)`); }
    } else if (/^tools\/verify\//.test(f)) { rule = "tools-verify"; run.tools = true; add("tools tests", `${f} (tools-verify)`); }
    else if (/^tools\/fidelity\//.test(f)) { rule = "tools-fidelity"; run.fidelity = true; add("fidelity tests", `${f} (tools-fidelity)`); }
    else if (/^tools\//.test(f)) { rule = "tools"; run.tools = true; add("tools tests", `${f} (tools)`); }
    else if (/^(site|site-nova)\//.test(f)) { rule = "site"; run.scriptTests = true; run.siteTests = true; add("script tests", `${f} (site pages, deploy config and tests live under site/)`); add("site tests", `${f} (site pages and deploy config live under site/)`); }
    else if (/^\.(claude|agents)\/skills\//.test(f) || f === "skills-lock.json") { rule = "agent-skills"; scriptTest("scripts/skill-evals.test.mjs", `${f} is checked by the skill eval tests`); }
    else if (/^\.(claude|agents)\//.test(f)) rule = "agent-docs";
    else if (/^docs\//.test(f) || /\.md$/.test(f) || /^(design|shots)\//.test(f) || f === "TICKET.txt") rule = "docs";
    else if (f === ".gitignore") { rule = "gitignore"; run.scriptTests = true; add("script tests", `${f} (only untracked files: no build or test reads it)`); }
    else if (/^(hk\.pkl|\.config\/hk\/)/.test(f)) { rule = "hooks"; run.scriptTests = true; add("script tests", `${f} (git hooks: they only run scripts/verify.mjs, whose tests cover it)`); }
    else if (/^\.github\//.test(f)) { rule = "ci"; run.scriptTests = true; add("script tests", `${f} (.github: the workflow tests walk it)`); }
    else if (/^tests\//.test(f)) { rule = "fixtures"; run.scriptTests = true; add("script tests", `${f} (fixtures)`); }
    else if (/^install\.(sh|ps1)$/.test(f)) rule = "installer";
    // #387: the hosted-Pages compat stubs (a retired-shell npm manifest, the root
    // delegation manifest) are guarded by the site script tests, not the Rust suite.
    else if (/^app\//.test(f) || /^(package(-lock)?\.json|\.nvmrc)$/.test(f)) { rule = "pages-compat"; run.scriptTests = true; add("script tests", `${f} (Pages compat surface: the site script tests guard it)`); }
    // The root Cargo.lock, Cargo.toml and toolchain: the whole Rust workspace (WIDE, below), not the site, tools or native/ (its own lockfile).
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
    for (const n of ctx.nativeReaders?.(f) ?? []) {
      run.native = true;
      if (n.startsWith("lib:")) { const pm = n.slice(4), p = pm.slice(0, pm.indexOf(":")), m = pm.slice(p.length + 1); run.nativeLibs.add(pm); add("native tests", `${p}'s ${m}:: unit tests read ${f}`); continue; }
      (n.includes(":") ? run.nativeBins : run.nativePkgs).add(n); add("native tests", `${n.replace(":", " ")} reads ${f}`);
    }
    if (GUARD_ROOTS.some((g) => f.startsWith(g))) { run.guards = true; add("guards", `${f} is under a guard scan root`); }
    if (FORMAL_PATHS.test(f)) { run.formal = true; add("formal checks", `${f} touches a formal spec or modelled state machine`); }
    rules.push({ path: f, rule });
  }

  if (everything) {
    run.fmt = []; run.fmtAll = true; run.workspace = true; run.depCheck = true; run.guards = true; run.scriptTests = true; run.formal = true; run.siteTests = true; run.tools = true; run.fidelity = true; run.native = true; run.nativeAll = true;
    for (const c of CHECKS) add(c, `everything: ${everything}`);
  }
  if (run.fmt.length) add("fmt", `changed .rs files: ${trim(run.fmt, 4)}`);

  const selected = {}, skipped = {};
  const on = { fmt: run.fmt.length > 0 || run.fmtAll, clippy: run.clippy.size > 0 || run.workspace, "rust tests": run.test.size > 0 || run.workspace, "dependency check": run.depCheck, guards: run.guards, "script tests": run.scriptTests || run.scripts.size > 0, "formal checks": run.formal, "site tests": run.siteTests, "tools tests": run.tools, "fidelity tests": run.fidelity, "native tests": run.native };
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
  if (sel["tools tests"] || sel["fidelity tests"]) add(["tools"]);
  if (sel["native tests"]) add(inputs.native ?? whole);
  return [...out].sort();
}

function skipReason(check) {
  const need = {
    fmt: "no changed .rs file",
    clippy: "no changed path under crates/, and no Cargo.lock or shared input",
    "rust tests": "no changed path under crates/, no fixture or shared input, and no crate names a changed path",
    guards: "no changed path under a guard scan root (crates/, tests/, docs/, scripts/, native/, Cargo.toml)",
    "script tests": "no changed path under scripts/, site/, .github/ or tests/, and no script names a changed path",
    "formal checks": "no formal spec or modelled state machine changed",
    "site tests": "no changed path under site/ or site-nova/",
    "tools tests": "no changed path under tools/ (fidelity and verify have their own selection)",
    "fidelity tests": "no changed path under tools/fidelity/",
    "native tests": "no changed path under native/",
  };
  return need[check] ?? "no rule selected it";
}

/** The source texts of the repo the changed paths touch: who references what. */
export function buildContext(root, { meta, diffLines = () => "", baseText = () => null } = {}) {
  const { crates, deps, uses } = crateInfo(meta ?? {});
  const files = new Set(walkFiles(root, root));
  const read = (f) => { try { return fs.readFileSync(path.join(root, f), "utf8"); } catch { return ""; } };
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
  // The native workspace (its own Cargo workspace, not in `cargo metadata` here) and the paths each native crate's sources read:
  // `native/...` literals, and `../<crate>/...` ones relative to the crate (CARGO_MANIFEST_DIR).
  const nativeManifests = Object.fromEntries([...files].filter((f) => /^native\/[^/]+\/Cargo\.toml$/.test(f)).map((f) => [path.posix.dirname(f), read(f)]));
  const native = files.has("native/Cargo.toml") ? nativeGraph(read("native/Cargo.toml"), nativeManifests) : null;
  if (native) native.tests = Object.fromEntries(Object.keys(native.crates).map((d) => [d, nativeTestTargets(nativeManifests[d] ?? "", [...files].filter((f) => f.startsWith(`${d}/tests/`)).map((f) => f.slice(d.length + 1)), (p) => read(`${d}/${p}`))]));
  // Each read is kept with its reader: a test file's (`tests/<bin>.rs`) reaches only that binary, a source file's the whole crate.
  let nativeRefs = null;
  const refsOfNative = () => {
    if (!nativeRefs) {
      nativeRefs = [];
      for (const [d, name] of Object.entries(native?.crates ?? {})) {
        for (const f of files) {
          if (!f.startsWith(`${d}/`) || !f.endsWith(".rs")) continue;
          const bins = f.startsWith(`${d}/tests/`) ? native.tests[d]?.get(f.slice(d.length + 1)) ?? [] : [];
          const text = read(f), refs = new Set([...pathRefs(text), ...relRefs(f, d, text)]), lits = literals(stripLineComments(text));
          // A source that climbs out of its crate names paths from where it lands (Nov 24 2026: #2168 changed scenes/src/chat/mod.rs,
          // which kit's brand_icons walks as root().join("native"), and main went red). One level up (`".."`) is native/: a literal
          // that starts with a member's folder ("scenes/src", "app/src") is native/<it>. Two levels up (`"../.."`) is the repo root: a
          // bare root folder ("native") is a walk of it.
          const climbs = /CARGO_MANIFEST_DIR/.test(text), up = (n) => lits.some((l) => l.replace(/\/+$/, "") === Array(n).fill("..").join("/"));
          if (climbs && up(1)) for (const lit of lits) { const m = lit.match(/^([\w-]+)(?:\/[\w./-]*)?$/); if (m && native.crates[`native/${m[1]}`] && lit.includes("/")) refs.add(`native/${lit}`.replace(/\/+$/, "")); }
          // A walk that then joins each entry's "src" (brand_icons: native/<crate>/src) reads only those.
          const srcOnly = /\.join\(\s*"src"\s*\)/.test(text);
          if (climbs && (up(2) || /\.ancestors\(\)\s*\.nth\(2\)/.test(text))) for (const lit of lits) if (ROOT_FOLDERS.includes(lit)) refs.add(srcOnly ? `${lit}/*/src` : lit);
          // A source file whose reads all sit in its #[cfg(test)] part is read by its own unit tests only: those run, not the package.
          const mod = libModule(f.slice(d.length + 1)), testPart = text.indexOf("#[cfg(test)]");
          const inTests = mod && testPart >= 0 && [...refs].every((r) => lits.some((l) => text.indexOf(`"${l}"`, testPart) >= 0 && (r === l || r.endsWith(l.replace(/^(?:\.\.\/)+/, "")))));
          const readers = bins.length ? bins.map((b) => `${name}:${b}`) : [inTests ? `lib:${name}:${mod}` : name];
          if (refs.size) for (const reader of readers) nativeRefs.push({ dir: d, reader, refs });
          // A unit test that walks its own crate's src (`.join("src")`, "src/chat") runs only with its own module's tests, so a change
          // elsewhere in the crate never ran it: its module reads what it walks, inside its own crate too. A "src/..." names a real path.
          if (climbs && mod && f.startsWith(`${d}/src/`)) {
            const real = (p) => files.has(p) || [...files].some((x) => x.startsWith(`${p}/`));
            const own = new Set([...(/\.join\(\s*"src"\s*\)/.test(text) ? [`${d}/src`] : []), ...lits.filter((l) => /^src\/[\w./-]+$/.test(l)).map((l) => `${d}/${l}`.replace(/\/+$/, "")).filter(real)]);
            if (own.size) nativeRefs.push({ dir: null, reader: `lib:${name}:${mod}`, refs: own, self: f });
          }
        }
      }
    }
    return nativeRefs;
  };
  // Scenes sources by path, comments stripped, read once: the reach walk of a scenes change (scenesReach).
  let scenesSrc = null;
  const scenesReachOf = (f) => {
    scenesSrc ??= new Map([...files].filter((x) => x.startsWith("native/scenes/src/") && x.endsWith(".rs")).map((x) => [x, stripLineComments(read(x))]));
    return scenesReach(f, scenesSrc);
  };
  // A ref may hold one `*` segment (native/*/src): any one folder name there.
  const under = (f, x) => (x.includes("*") ? new RegExp(`^${x.split("*").map((p) => p.replace(/[.+?^${}()|[\]\\]/g, "\\$&")).join("[^/]+")}(?:/|$)`).test(f) : f === x || f.startsWith(`${x}/`));
  const nativeReaders = (f) => [...new Set(refsOfNative().filter((r) => (r.dir ? !f.startsWith(`${r.dir}/`) : r.self !== f) && [...r.refs].some((x) => under(f, x))).map((r) => r.reader))].sort();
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
    const linked = new Set();
    for (const [d, manifest] of Object.entries(nativeManifests)) {
      for (const m of manifest.matchAll(/path\s*=\s*"([^"]*crates\/[^"]+)"/g)) {
        const p = path.posix.normalize(path.posix.join(d, m[1]));
        if (crates[p]) linked.add(crates[p]);
      }
    }
    for (let grew = true; grew;) {
      grew = false;
      for (const n of [...linked]) for (const dep of uses?.[n] ?? []) if (!linked.has(dep)) { linked.add(dep); grew = true; }
    }
    const linkedDirs = Object.entries(crates).filter(([, n]) => linked.has(n)).map(([d]) => d);
    const nativeRefsAll = [
      ...linkedDirs.flatMap((d) => [...refsOfCrate(d).files, ...refsOfCrate(d).dirs]),
      ...refsOfNative().flatMap((r) => [...r.refs]),
    ];
    const nativeOwn = [...new Set(["native", "tests/fixtures", ...shared, ...linkedDirs])];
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
      native: [...nativeOwn, ...outside(nativeOwn, nativeRefsAll)],
    };
  };
  const siteRefs = () => [...new Set(siteTests.flatMap((t) => [...refsOfScript(t).files, ...refsOfScript(t).dirs]))].filter((p) => !inSite(p)).sort();
  return { crates, deps, files, scriptUsers, references, diffLines, baseText, native, nativeReaders, scenesReach: native ? scenesReachOf : null, inputs: () => { const i = inputs(); return { ...i, site: [...(i.site ?? []), ...siteRefs()] }; } };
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
