#!/usr/bin/env node
// CI only: says whether a pull request touches anything the native app's jobs build or read, so a change that does not
// (docs, a script, a crate the app never links) skips them; and gives the `checks` job its verdict.
//
//   node scripts/ci-changes.mjs native [<base> <head>]   prints native=true|false, and writes it to $GITHUB_OUTPUT
//   node scripts/ci-changes.mjs verdict                  exit 0 when every job in $NEEDS passed (see `verdict`)
//
// Nothing here is a hand-kept list. What the native jobs read is derived from the tree:
//   - the native workspace's folder (cargo metadata: its workspace root);
//   - every crate outside it that the workspace links, followed through path dependencies (cargo metadata, no network);
//     dev-dependencies count for the workspace's own members, whose tests run, and not for the crates below them;
//   - the manifest of the workspace such a crate belongs to (it inherits from it);
//   - every tracked file or folder outside those that their sources name in a string (a fixture a test opens, an icon a
//     build script packs, a brand file a test checks), read against the crate, the source file and the repository root;
//   - the workflows, and every script a workflow names.
// Any doubt runs the jobs: a failure to derive, a diff that cannot be read, or an event that is not a pull request.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const NATIVE_MANIFEST = "native/Cargo.toml";
const WORKFLOWS = ".github/workflows";

const run = (cmd, args, cwd) => {
  const r = spawnSync(cmd, args, { cwd, encoding: "utf8", maxBuffer: 1 << 28, windowsHide: true });
  if (r.status !== 0) throw new Error(`${cmd} ${args.join(" ")} failed: ${r.stderr || r.error}`);
  return r.stdout;
};
const slash = (p) => p.split(path.sep).join("/");
const under = (dir, f) => f === dir || f.startsWith(dir + "/");

/** Repo-relative folders of the native workspace and of every crate it links, and the manifests they inherit from. */
export function crateClosure(repo, manifest = NATIVE_MANIFEST) {
  const real = fs.realpathSync(repo);
  const rel = (abs) => {
    const r = slash(path.relative(real, fs.realpathSync(abs)));
    if (r.startsWith("..") || path.isAbsolute(r)) throw new Error(`${abs} is outside the repository`);
    return r;
  };
  const pkgs = new Map(); // crate folder -> { deps: [{ dir, kind }], workspace }
  const load = (manifestRel) => {
    const meta = JSON.parse(run("cargo", ["metadata", "--no-deps", "--format-version", "1", "--manifest-path", manifestRel], real));
    for (const p of meta.packages) {
      pkgs.set(rel(path.dirname(p.manifest_path)), {
        deps: p.dependencies.filter((d) => d.path).map((d) => ({ dir: rel(d.path), kind: d.kind ?? "normal" })),
        workspace: rel(meta.workspace_root),
      });
    }
    return meta;
  };
  const native = load(manifest);
  const root = rel(native.workspace_root);
  const members = new Set(native.packages.map((p) => rel(path.dirname(p.manifest_path))));
  const seen = new Set(), manifests = new Set();
  const queue = [...members];
  while (queue.length) {
    const dir = queue.pop();
    if (seen.has(dir)) continue;
    seen.add(dir);
    if (!pkgs.has(dir)) load(`${dir}/Cargo.toml`);
    const p = pkgs.get(dir);
    if (!p) throw new Error(`cargo metadata did not describe ${dir}`);
    if (!under(root, dir)) manifests.add(p.workspace ? `${p.workspace}/Cargo.toml` : "Cargo.toml");
    for (const d of p.deps) if (d.kind !== "dev" || members.has(dir)) queue.push(d.dir);
  }
  return { root, members: [...members].sort(), crates: [...seen].filter((d) => !under(root, d)).sort(), manifests: [...manifests].map((m) => m.replace(/^\//, "")).sort() };
}

/** The string literals of a Rust source, whole-line comments left out. */
export function literals(text) {
  const out = [];
  for (const line of text.split(/\r?\n/)) {
    if (/^\s*\/\//.test(line)) continue;
    for (const m of line.matchAll(/"((?:[^"\\]|\\.)*)"/g)) out.push(m[1]);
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
      for (const lit of literals(fs.readFileSync(path.join(repo, f), "utf8"))) {
        // A path, or the tail of one glued to CARGO_MANIFEST_DIR ("/../../assets"). Not prose, not a URL.
        if (!/^[\w.\/-]+$/.test(lit) || !/[\w]/.test(lit) || lit.length > 200) continue;
        const tail = lit.replace(/^\/+/, "").replace(/\/+$/, "");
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

/** Everything the native jobs build or read, as repo-relative paths: a folder stands for all it holds. */
export function nativeInputs(repo) {
  const tracked = new Set(run("git", ["ls-files", "-z"], repo).split("\0").filter(Boolean));
  const c = crateClosure(repo);
  const dirs = [c.root, ...c.crates];
  // The app's own crates: every Rust source (their tests run). A crate below them: what compiles into the app (src and
  // build.rs). Manifests are cargo metadata's to read. The vendored crates sit inside the native folder already.
  const rust = (f) => f.endsWith(".rs");
  const sources = new Map();
  for (const m of c.members) sources.set(m, [...tracked].filter((f) => under(m, f) && rust(f)));
  for (const d of c.crates) sources.set(d, [...tracked].filter((f) => (under(`${d}/src`, f) || f === `${d}/build.rs`) && rust(f)));
  const named = namedPaths(repo, tracked, dirs, sources);
  const workflows = [...tracked].filter((f) => under(WORKFLOWS, f));
  const scripts = new Set();
  for (const w of workflows) for (const m of fs.readFileSync(path.join(repo, w), "utf8").matchAll(/\bscripts\/[\w.\/-]+/g)) if (tracked.has(m[0])) scripts.add(m[0]);
  return { ...c, named, paths: [...new Set([...dirs, ...c.manifests, ...named, WORKFLOWS, ...scripts])].sort() };
}

/** The changed files that reach the native jobs. */
export function touching(inputs, changed) {
  return changed.filter((f) => inputs.paths.some((p) => under(p, f)));
}

/** The `checks` verdict over the workflow's `needs` context: every job passed. A job named in `skippable` may be
 *  skipped instead, and only when the changes job itself passed and said the change does not reach the native app. */
export function verdict(needs, skippable) {
  const maySkip = needs.changes?.result === "success" && needs.changes?.outputs?.native === "false";
  const bad = Object.entries(needs).filter(([job, n]) => n.result !== "success" && !(n.result === "skipped" && maySkip && skippable.includes(job)));
  return { ok: Object.keys(needs).length > 0 && bad.length === 0, bad: bad.map(([job, n]) => `${job} ${n.result}`) };
}

if (process.argv[1] && fs.realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [cmd, base, head] = process.argv.slice(2);
  if (cmd === "verdict") {
    const needs = JSON.parse(process.env.NEEDS || "{}");
    const v = verdict(needs, (process.env.SKIPPABLE || "").split(/\s+/).filter(Boolean));
    for (const [job, n] of Object.entries(needs)) console.log(`${job}: ${n.result}`);
    console.log(v.ok ? "every job passed" : `not green: ${v.bad.join(", ") || "no jobs"}`);
    process.exit(v.ok ? 0 : 1);
  }
  if (cmd !== "native") {
    console.error("usage: node scripts/ci-changes.mjs native [<base> <head>] | verdict");
    process.exit(2);
  }
  let native = true, why = "not a pull request: every job runs";
  if (base && head) {
    try {
      const repo = process.cwd();
      const changed = run("git", ["diff", "--name-only", "-z", "--no-renames", base, head], repo).split("\0").filter(Boolean);
      const hit = touching(nativeInputs(repo), changed);
      native = hit.length > 0;
      why = native ? `${hit.length} of ${changed.length} changed files reach the native app: ${hit.slice(0, 5).join(", ")}${hit.length > 5 ? ", ..." : ""}` : `none of the ${changed.length} changed files reaches the native app`;
    } catch (e) {
      why = `could not tell (${String(e.message).trim().split("\n")[0]}): every job runs`;
    }
  }
  console.log(`native=${native} (${why})`);
  if (process.env.GITHUB_OUTPUT) fs.appendFileSync(process.env.GITHUB_OUTPUT, `native=${native}\n`);
}
