#!/usr/bin/env node
// CI only: says which of the long jobs a pull request reaches, so a change that reaches none of what a job builds or
// reads (docs, a script, a crate it never links) skips it; and gives the `checks` job its verdict.
//
//   node scripts/ci-changes.mjs reach [<base> <head>]   prints each answer=true|false, and writes
//                                                       them to $GITHUB_OUTPUT
//   node scripts/ci-changes.mjs verdict                 exit 0 when every job in $NEEDS passed (see `verdict`)
//
//   native    the native app's jobs on macOS and Windows: the whole native workspace
//   desktop   the root workspace's tests and clippy on macOS: the whole root workspace, its macOS-only part
//   desktop-tests, native-tests  the nextest filter the macOS test step runs (osTests, nativeTests on a pull request; all() otherwise)
//   windows-root  the root workspace's tests and clippy on Windows: the whole root workspace, its Windows-only part
//   site      the site's build and tests: site/ and site-nova/
//   fidelity  the fidelity scorer's tests: tools/fidelity/
//   formal    the TLA+ specs and the Lean proof: docs/formal/, the script that checks them, and the state machines
//             the specs model (FORMAL_PATHS)
//
// Nothing here is a hand-kept list beyond each answer's own folders. What a job reads is derived from the tree:
//   - for an answer that is not Rust (site, fidelity, formal): its folders, and every tracked path their sources name;
//   - its crates (cargo metadata, no network): the workspace's members or the named package, and every crate they
//     link, followed through path dependencies. Dev-dependencies count for the crates whose tests run, and not for the
//     crates below them. A whole workspace also counts everything in its folder;
//   - the manifest of the workspace each of those crates belongs to (it inherits from it), and the lock file and
//     nextest settings of the job's own workspace;
//   - every tracked file or folder outside those that their sources name in a string (a fixture a test opens, an icon a
//     build script packs, a brand file a test checks), read against the crate, the source file and the repository root;
//   - the workflows, and every script a workflow names.
// Any doubt runs the job: a failure to derive, a diff that cannot be read, or an event that is not a pull request.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { buildContext, nativeFilter, plan } from "./touched.mjs";

/** What each answer is about: a whole workspace, or the named packages of one. The workflow contract test holds the
 *  jobs to these (the native jobs build the manifest; the desktop job tests and lints the root workspace). */
export const TARGETS = {
  native: { manifest: "native/Cargo.toml" },
  desktop: { manifest: "Cargo.toml", mac: true },
  "windows-root": { manifest: "Cargo.toml", win: true },
  site: { dirs: ["site", "site-nova"] },
  fidelity: { dirs: ["tools/fidelity"] },
  formal: { dirs: ["docs/formal", "scripts/formal-check.mjs"], also: "FORMAL_PATHS" },
};
/** What the formal checks read or model: the specs and their script, and the state machines the specs model, whose
 *  change should be checked against them. The one list: scripts/touched.mjs selects the local formal checks by it too. */
export const FORMAL_PATHS = /^(docs\/formal\/|scripts\/formal-check\.mjs$|crates\/core\/src\/(approval|failover)\.rs$|crates\/seq-providers\/src\/failover\.rs$)/;
/** The sources of a folder target that can name a path: code, styles and data, not images. */
const TEXT = /\.(?:m?js|cjs|tsx?|jsx|py|css|html|json|toml|cfg|tla|lean)$/;
const WORKFLOWS = ".github/workflows";
/** A Rust source that names a macOS or Apple cfg (`#[cfg(...)]`, `cfg!(...)`, a target table). */
const MAC_CFG = /target_os\s*=\s*"(?:macos|ios)"|target_vendor\s*=\s*"apple"/;
/** The insides of each `cfg(...)`, `cfg!(...)` and `cfg_attr(...)` of a source, its parentheses matched across lines (the
 *  layout rustfmt gives a long one). */
function cfgBodies(text) {
  const out = [];
  for (const m of text.matchAll(/\bcfg(?:_attr)?!?\s*\(/g)) {
    let depth = 1, i = m.index + m[0].length;
    const start = i;
    for (; i < text.length && depth > 0; i++) depth += text[i] === "(" ? 1 : text[i] === ")" ? -1 : 0;
    out.push(text.slice(start, i));
  }
  return out;
}
/** One that names a Windows cfg: `windows` anywhere inside a cfg's parentheses (`cfg(windows)`, `cfg!(any(windows, ...))`,
 *  over several lines too), or a Windows key: `target_os = "windows"`, `target_family = "windows"`,
 *  `target_env = "msvc"`, any `target_abi`. */
const WIN_KEY = /target_os\s*=\s*"windows"|target_family\s*=\s*"windows"|target_env\s*=\s*"msvc"|\btarget_abi\b/;
const WIN_CFG = { test: (text) => WIN_KEY.test(text) || cfgBodies(text).some((b) => /\bwindows\b/.test(b)) };
/** Per desktop OS: the cfg its own code is under, and the file names that are its build's own (a bundle, an icon). */
const OS = {
  macos: { name: "macOS", cfg: MAC_CFG, build: /mac|apple|darwin|\.plist$|\.icns$/i },
  windows: { name: "Windows", cfg: WIN_CFG, build: /windows|win32|msvc|\.ico$|\.rc$|\.manifest$/i },
};
/** The desktop OS a target takes only the code of, or null. */
const osOf = (target) => (target.mac ? OS.macos : target.win ? OS.windows : null);

const run = (cmd, args, cwd) => {
  const r = spawnSync(cmd, args, { cwd, encoding: "utf8", maxBuffer: 1 << 28, windowsHide: true });
  if (r.status !== 0) throw new Error(`${cmd} ${args.join(" ")} failed: ${r.stderr || r.error}`);
  return r.stdout;
};
const slash = (p) => p.split(path.sep).join("/");
const under = (dir, f) => f === dir || f.startsWith(dir + "/");

/** The crates a target builds, as repo-relative folders. `folder`: the workspace's own folder when the target is a
 *  whole workspace (all of it counts). `members`: the crates whose tests run. `crates`: every crate linked, outside
 *  `folder`. `files`: the workspace manifests those crates inherit from, and the target workspace's lock file and
 *  nextest settings. */
export function crateClosure(repo, { manifest, packages = null }) {
  const real = fs.realpathSync(repo);
  const rel = (abs) => {
    const r = slash(path.relative(real, fs.realpathSync(abs)));
    if (r.startsWith("..") || path.isAbsolute(r)) throw new Error(`${abs} is outside the repository`);
    return r;
  };
  const pkgs = new Map(); // crate folder -> { name, deps: [{ dir, kind }], workspace }
  const load = (manifestRel) => {
    const meta = JSON.parse(run("cargo", ["metadata", "--no-deps", "--format-version", "1", "--manifest-path", manifestRel], real));
    for (const p of meta.packages) {
      pkgs.set(rel(path.dirname(p.manifest_path)), {
        name: p.name,
        deps: p.dependencies.filter((d) => d.path).map((d) => ({ dir: rel(d.path), kind: d.kind ?? "normal" })),
        workspace: rel(meta.workspace_root),
      });
    }
    return meta;
  };
  const meta = load(manifest);
  const workspace = rel(meta.workspace_root);
  const all = meta.packages.map((p) => rel(path.dirname(p.manifest_path)));
  const members = new Set(packages ? all.filter((d) => packages.includes(pkgs.get(d).name)) : all);
  if (packages && members.size !== packages.length) throw new Error(`${manifest} has no package ${packages.filter((n) => ![...members].some((d) => pkgs.get(d).name === n)).join(", ")}`);
  // The repository's root workspace as a folder would be every file: there it is its crates, like named packages.
  const folder = packages || workspace === "" ? null : workspace;
  const seen = new Set(), files = new Set([path.posix.join(workspace, "Cargo.lock"), path.posix.join(workspace, ".config")]);
  const queue = [...members];
  while (queue.length) {
    const dir = queue.pop();
    if (seen.has(dir)) continue;
    seen.add(dir);
    if (!pkgs.has(dir)) load(`${dir}/Cargo.toml`);
    const p = pkgs.get(dir);
    if (!p) throw new Error(`cargo metadata did not describe ${dir}`);
    files.add(path.posix.join(p.workspace, "Cargo.toml"));
    for (const d of p.deps) if (d.kind !== "dev" || members.has(dir)) queue.push(d.dir);
  }
  const outside = (f) => folder === null || !under(folder, f);
  return { folder, members: [...members].sort(), crates: [...seen].filter(outside).sort(), files: [...files].filter(outside).sort() };
}

/** The string literals of a Rust source, whole-line comments left out. `quotes` is the quote characters a string
 *  opens with: a Rust source's one, or a script's three. */
export function literals(text, quotes = '"') {
  const out = [];
  const re = new RegExp(`([${quotes}])((?:(?!\\1)[^\\\\]|\\\\.)*)\\1`, "g");
  for (const line of text.split(/\r?\n/)) {
    if (/^\s*\/\//.test(line) || (quotes !== '"' && /^\s*#/.test(line))) continue;
    for (const m of line.matchAll(re)) out.push(m[2]);
  }
  return out;
}

/** Tracked paths outside `dirs` that the sources under `dirs` name: a literal that, read against the crate, the source
 *  file or the repository root, is a tracked file or a folder of tracked files. `sources` maps a crate folder to the
 *  files to read (repo-relative). */
export function namedPaths(repo, tracked, dirs, sources) {
  const folders = new Set();
  for (const f of tracked) for (let d = path.posix.dirname(f); d !== "."; d = path.posix.dirname(d)) folders.add(d);
  const inside = (f) => dirs.some((d) => under(d, f));
  const out = new Set();
  for (const [crate, files] of sources) {
    for (const f of files) {
      const here = path.posix.dirname(f);
      for (const lit of literals(fs.readFileSync(path.join(repo, f), "utf8"), f.endsWith(".rs") ? '"' : "\"'`")) {
        // A path, or the tail of one glued to CARGO_MANIFEST_DIR ("/../../assets"). Not prose, not a URL.
        if (!/^[\w.\/-]+$/.test(lit) || !/[\w]/.test(lit) || lit.length > 200) continue;
        const tail = lit.replace(/^\/+/, "").replace(/\/+$/, "");
        // A word that steps into a folder and back out ("owner/..") names no path.
        if (/[^./]\/\.\.(\/|$)/.test(tail)) continue;
        const climbs = tail.startsWith("../");
        // Against the repository root only a path with a folder in it counts: a bare word ("docs", "app") is a label far
        // more often than a folder.
        const bases = climbs ? [crate, here] : tail.includes("/") ? [crate, here, ""] : [];
        for (const base of bases) {
          const p = path.posix.normalize(path.posix.join(base, tail));
          if (p.startsWith("..") || p === "." || inside(p)) continue;
          if (tracked.has(p) || folders.has(p)) out.add(p);
        }
      }
    }
  }
  return [...out].sort();
}

/** Everything a target's jobs build or read, as repo-relative paths: a folder stands for all it holds. */
export function inputs(repo, target) {
  const tracked = new Set(run("git", ["ls-files", "-z"], repo).split("\0").filter(Boolean));
  const workflows = [...tracked].filter((f) => under(WORKFLOWS, f));
  const scripts = new Set();
  for (const w of workflows) for (const m of fs.readFileSync(path.join(repo, w), "utf8").matchAll(/\bscripts\/[\w.\/-]+/g)) if (tracked.has(m[0])) scripts.add(m[0]);
  if (target.dirs) {
    const sources = new Map(target.dirs.map((d) => [d, [...tracked].filter((f) => under(d, f) && TEXT.test(f))]));
    const named = namedPaths(repo, tracked, target.dirs, sources);
    return { members: [], crates: [], files: [], named, paths: [...new Set([...target.dirs, ...named, WORKFLOWS, ...scripts])].sort(), ...(target.also ? { match: FORMAL_PATHS } : {}) };
  }
  const c = crateClosure(repo, target);
  const tested = new Set(c.members);
  // A crate whose tests run counts whole. A crate below them counts for what compiles into them: its manifest, src and
  // build.rs (and what those name, below), never its own tests, benches or examples.
  const dirs = [...(c.folder ? [c.folder] : []), ...c.crates.flatMap((d) => (tested.has(d) ? [d] : [`${d}/Cargo.toml`, `${d}/src`, `${d}/build.rs`]))];
  // Manifests are cargo metadata's to read. A workspace's vendored crates sit inside its folder already.
  const rust = (f) => f.endsWith(".rs");
  const sources = new Map();
  for (const m of c.members) sources.set(m, [...tracked].filter((f) => under(m, f) && rust(f)));
  for (const d of c.crates) if (!sources.has(d)) sources.set(d, [...tracked].filter((f) => (under(`${d}/src`, f) || f === `${d}/build.rs`) && rust(f)));
  const named = namedPaths(repo, tracked, dirs, sources);
  return { ...c, named, paths: [...new Set([...dirs, ...c.files, ...named, WORKFLOWS, ...scripts])].sort() };
}

/** The changed files that reach a target's jobs. */
export function touching(inputs, changed) {
  return changed.filter((f) => inputs.paths.some((p) => under(p, f)) || inputs.match?.test(f));
}

/** Whether `text` declares the module `name` under a cfg that names the OS (on the line itself or the attributes above). */
function declaredFor(cfg, text, name) {
  const lines = text.split(/\r?\n/);
  const decl = new RegExp(`(?:^|[\\s\\]])(?:pub(?:\\([^)]*\\))?\\s+)?mod\\s+${name}\\s*[;{]`);
  for (let i = 0; i < lines.length; i++) {
    if (!decl.test(lines[i])) continue;
    if (cfg.test(lines[i])) return true;
    // The attributes and comments right above it, an attribute split over lines taken whole (from the `#[` that opens it).
    const above = [];
    for (let j = i - 1; j >= 0; ) {
      if (/^\s*(#\[|\/\/)/.test(lines[j])) {
        above.unshift(lines[j--]);
        continue;
      }
      if (!/\]\s*$/.test(lines[j])) break;
      let k = j;
      while (k >= 0 && !/^\s*#\[/.test(lines[k])) k--;
      if (k < 0) break;
      above.unshift(...lines.slice(k, j + 1));
      j = k - 1;
    }
    if (cfg.test(above.join("\n"))) return true;
  }
  return false;
}

/** Whether a Rust source holds code of one OS only: it names that OS's cfg, or it is a module (or inside one) that its
 *  parent declares under such a cfg. `read(f)` is the file's text or null. */
function rustFor(cfg, read, f) {
  let file = f;
  for (let depth = 0; depth < 32; depth++) {
    const text = read(file);
    if (text === null) return depth > 0 ? false : true;
    if (depth === 0 && cfg.test(text)) return true;
    const dir = path.posix.dirname(file), stem = path.posix.basename(file, ".rs");
    if (["lib", "main"].includes(stem)) return false;
    const name = stem === "mod" ? path.posix.basename(dir) : stem;
    const up = stem === "mod" ? path.posix.dirname(dir) : dir;
    // Rust 2018 and later: `a/b.rs` is declared in `a.rs` or `a/mod.rs`, or at the crate root.
    const parent = [`${up}/mod.rs`, `${up}/lib.rs`, `${up}/main.rs`, `${up}.rs`].find((p) => {
      const t = read(p);
      return t !== null && new RegExp(`\\bmod\\s+${name}\\s*[;{]`).test(t);
    });
    if (!parent) return false;
    if (declaredFor(cfg, read(parent), name)) return true;
    file = parent;
  }
  return true;
}

/** A changed file that is not plain Rust source reaches an OS's build when it is the build's own: a manifest, the
 *  lock file, a build script, build settings, a workflow or a script, a vendored crate, or anything named for that OS
 *  (the Mac's bundle, plist and icon; a Windows resource or manifest). Data a test reads (icons, fixtures, docs) is read
 *  the same on every desktop. */
function buildFor(os, f) {
  const b = path.posix.basename(f);
  return b === "Cargo.toml" || b === "Cargo.lock" || b === "build.rs" || /(^|\/)\.(config|cargo)\//.test(f) || under(WORKFLOWS, f) ||
    under("scripts", f) || /(^|\/)vendor\//.test(f) || os.build.test(f);
}

/** The package and the modules a workflow's MACOS_TESTS filter runs on macOS alone (`package(seq-shell) &
 *  (test(/^browser::/) | ...)`): their files are macOS's. null when there is no such filter. */
export function macTestModules(workflow) {
  const m = /MACOS_TESTS:\s*>-?\s*\n((?:[ \t]+.*\n?)+)/.exec(workflow);
  const pkg = m && /^\s*package\(([\w-]+)\) & /.exec(m[1]);
  return pkg ? { package: pkg[1], modules: [...m[1].matchAll(/test\(\/\^(\w+)::\//g)].map((x) => x[1]) } : null;
}

/** A manifest's package name. */
const pkgName = (toml) => /^\s*name\s*=\s*"([^"]+)"/m.exec(toml ?? "")?.[1] ?? "";

/** Of `changed` (files that reach `target`), those only a build or test on the target's OS can check (see `rustFor`
 *  and `buildFor`),
 *  judged at both `base` and `head` so a change that adds or removes macOS-only code counts. The modules the
 *  workflow's MACOS_TESTS filter runs (on macOS alone) count too, and the modules of their package those tests name.
 *  A file outside the target's crates that its sources name (a guard reads the app's sources) is data, read the same on
 *  every desktop; of the files outside, only the workflows, the scripts and the target's own build files count. */
export function osOnly(repo, target, changed, { base, head }) {
  const os = osOf(target);
  const cache = new Map();
  const at = (rev) => (f) => {
    const k = `${rev}:${f}`;
    if (!cache.has(k)) {
      const r = spawnSync("git", ["show", k], { cwd: repo, encoding: "utf8", maxBuffer: 1 << 28, windowsHide: true });
      cache.set(k, r.status === 0 ? r.stdout : null);
    }
    return cache.get(k);
  };
  let modules = [];
  if (os === OS.macos && target.manifest === "Cargo.toml") {
    const filter = macTestModules(at(head)(`${WORKFLOWS}/ci.yml`) ?? "");
    if (filter === null) return changed;
    const names = filter.modules;
    const files = run("git", ["ls-tree", "-r", "--name-only", head], repo).split("\n").filter((f) => f.endsWith(".rs"));
    for (const m of crateClosure(repo, { manifest: target.manifest, packages: [filter.package] }).members) {
      const ident = pkgName(at(head)(`${m}/Cargo.toml`)).replace(/-/g, "_");
      // The tests the filter names: a module of the crate, or an integration test of that name under tests/.
      const own = names.flatMap((n) => [`${m}/src/${n}.rs`, `${m}/src/${n}`, `${m}/tests/${n}.rs`, `${m}/tests/${n}`]);
      // And every module of the crate those tests name: they check it, so a change to it runs them.
      const used = new Set();
      for (const f of files.filter((f) => own.some((o) => under(o, f)))) {
        for (const u of (at(head)(f) ?? "").matchAll(new RegExp(`\\b(?:crate|${ident})::(\\w+)`, "g"))) used.add(u[1]);
      }
      modules.push(...own, ...[...used].flatMap((n) => [`${m}/src/${n}.rs`, `${m}/src/${n}`]));
    }
  }
  const c = crateClosure(repo, target);
  const own = [...(c.folder ? [c.folder] : []), ...c.crates];
  return changed.filter((f) => {
    if (modules.some((m) => under(m, f))) return true;
    if (!own.some((d) => under(d, f))) return under(WORKFLOWS, f) || under("scripts", f) || c.files.some((p) => under(p, f));
    if (buildFor(os, f)) return true;
    if (!f.endsWith(".rs")) return false;
    const there = [at(base)(f), at(head)(f)];
    if (there.every((t) => t === null)) return true;
    return [base, head].some((rev, i) => there[i] !== null && rustFor(os.cfg, at(rev), f));
  });
}

/** The nextest filter for a pull request's run of the target's tests on its OS: the crates `hits` (osOnly's answer) are in
 *  and every crate that depends on them. Linux runs the whole suite on every pull request and main runs it here; a hit
 *  in no crate (a workflow, the lock file, a script) or no hit at all runs every test. */
export function osTests(repo, target, hits) {
  // The workspace's own members: nextest fails on a package name it does not run.
  const c = crateClosure(repo, target), members = new Set(c.members);
  const names = new Set();
  for (const f of hits) {
    const dir = c.crates.filter((d) => under(d, f)).sort((x, y) => y.length - x.length)[0];
    if (!dir || !members.has(dir)) return "all()";
    names.add(pkgName(fs.readFileSync(path.join(repo, dir, "Cargo.toml"), "utf8")));
  }
  return names.size ? [...names].sort().map((n) => `package(=${n}) | rdeps(=${n})`).join(" | ") : "all()";
}

/** The nextest filter for a pull request's native tests on macOS: when every file that reaches the app (`hits`) is under
 *  native/, the selection `node scripts/verify.mjs touched` runs (scripts/touched.mjs nativeFilter); a root crate, a
 *  workflow, a native manifest or lock file, or nothing to go on runs every test. Main runs every test. */
export function nativeTests(repo, hits) {
  if (!hits.length || hits.some((f) => !under("native", f))) return "all()";
  const meta = JSON.parse(run("cargo", ["metadata", "--no-deps", "--format-version", "1"], repo));
  return nativeFilter(plan(hits, buildContext(repo, { meta })).run) ?? "all()";
}

/** The `checks` verdict over the workflow's `needs` context: every job passed. A job in `skippable` (job -> the
 *  changes job's answer that decides it) may be skipped instead, and only when the changes job itself passed and that
 *  answer is "false". */
export function verdict(needs, skippable) {
  const said = needs.changes?.result === "success" ? needs.changes.outputs ?? {} : {};
  const maySkip = (job) => Object.hasOwn(skippable, job) && said[skippable[job]] === "false";
  const bad = Object.entries(needs).filter(([job, n]) => n.result !== "success" && !(n.result === "skipped" && maySkip(job)));
  return { ok: Object.keys(needs).length > 0 && bad.length === 0, bad: bad.map(([job, n]) => `${job} ${n.result}`) };
}

if (process.argv[1] && fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [cmd, base, head] = process.argv.slice(2);
  if (cmd === "verdict") {
    const needs = JSON.parse(process.env.NEEDS || "{}");
    // SKIPPABLE: "<job>:<answer> ..."
    const skippable = Object.fromEntries((process.env.SKIPPABLE || "").split(/\s+/).filter(Boolean).map((s) => s.split(":")));
    const v = verdict(needs, skippable);
    for (const [job, n] of Object.entries(needs)) console.log(`${job}: ${n.result}`);
    console.log(v.ok ? "every job passed" : `not green: ${v.bad.join(", ") || "no jobs"}`);
    process.exit(v.ok ? 0 : 1);
  }
  if (cmd !== "reach") {
    console.error("usage: node scripts/ci-changes.mjs reach [<base> <head>] | verdict");
    process.exit(2);
  }
  const repo = process.cwd();
  let changed = null, noDiff = "not a pull request";
  if (base && head) {
    try { changed = run("git", ["diff", "--name-only", "-z", "--no-renames", base, head], repo).split("\0").filter(Boolean); } catch (e) { noDiff = `could not tell (${String(e.message).trim().split("\n")[0]})`; }
  }
  for (const [name, target] of Object.entries(TARGETS)) {
    // The two macOS test jobs also get the filter their test step runs.
    const select = target.mac && target.manifest === "Cargo.toml" ? (h) => osTests(repo, target, h) : name === "native" ? (h) => nativeTests(repo, h) : null;
    let reached = true, why = `${noDiff}: the job runs`, tests = "all()";
    if (changed) {
      try {
        let hit = touching(inputs(repo, target), changed);
        const os = osOf(target);
        const what = os ? `reach its ${os.name}-only code` : "reach it";
        if (os) hit = osOnly(repo, target, hit, { base, head });
        reached = hit.length > 0;
        if (select) { try { tests = select(hit); } catch { tests = "all()"; } }
        why = reached ? `${hit.length} of ${changed.length} changed files ${what}: ${hit.slice(0, 5).join(", ")}${hit.length > 5 ? ", ..." : ""}` : `none of the ${changed.length} changed files ${os ? `reaches its ${os.name}-only code` : "reaches it"}`;
      } catch (e) {
        why = `could not tell (${String(e.message).trim().split("\n")[0]}): the job runs`;
      }
    }
    console.log(`${name}=${reached} (${why})`);
    if (process.env.GITHUB_OUTPUT) fs.appendFileSync(process.env.GITHUB_OUTPUT, `${name}=${reached}\n`);
    if (select) {
      console.log(`${name}-tests=${tests} (${tests === "all()" ? "every test" : "the tests the change reaches"})`);
      if (process.env.GITHUB_OUTPUT) fs.appendFileSync(process.env.GITHUB_OUTPUT, `${name}-tests=${tests}\n`);
    }
  }
}
