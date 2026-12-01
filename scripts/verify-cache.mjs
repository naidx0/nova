// Result cache for `verify touched`: a selected check whose inputs are unchanged since its last green run is not run again. The
// key is a hash of the check (its name, command and arguments), the tool versions and the content of its input paths (git blob
// hashes of the working tree: committed, staged, modified and untracked files alike). A green run stores the key under
// target/verify-cache (gitignored; VERIFY_CACHE overrides); `--no-cache` turns the lookup off. Tested in scripts/verify-cache.test.mjs.
//
// What a hit cannot know: anything outside the input paths (an installed Chrome or CLI, the OS, the network). The inputs are
// prefixes chosen per check in verify.mjs, widened by the paths the checks' own code names (scripts/touched.mjs references).
import { spawnSync } from "node:child_process";
import { gateCacheInputs } from "./touched.mjs";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";

const sha = (s) => createHash("sha256").update(s).digest("hex");
const git = (root, args, input) => {
  const r = spawnSync("git", ["-C", root, ...args], { encoding: "utf8", windowsHide: true, maxBuffer: 1 << 28, input });
  if (r.status !== 0) throw new Error(`git ${args[0]} failed: ${(r.stderr ?? "").split("\n")[0]}`);
  return r.stdout;
};
const z = (s) => s.split("\0").filter(Boolean);

/** A hash of the working-tree content under `prefixes` (repo-relative files or folders). Same content, same hash, staged or not. */
export function fingerprint(root, prefixes) {
  const specs = [...new Set(prefixes)].filter((p) => p && fs.existsSync(path.join(root, p)));
  if (!specs.length) return sha("no inputs");
  const blobs = new Map();
  for (const line of z(git(root, ["ls-files", "-s", "-z", "--", ...specs]))) { const m = line.match(/^\d+ ([0-9a-f]+) \d\t(.*)$/); if (m) blobs.set(m[2], m[1]); }
  const dirty = [...new Set([...z(git(root, ["diff", "--name-only", "-z", "--", ...specs])), ...z(git(root, ["ls-files", "--others", "--exclude-standard", "-z", "--", ...specs]))])];
  const live = dirty.filter((f) => fs.existsSync(path.join(root, f)));
  for (const f of dirty) blobs.delete(f);
  if (live.length) { const hashes = git(root, ["hash-object", "--stdin-paths"], live.join("\n") + "\n").trim().split(/\r?\n/); live.forEach((f, i) => blobs.set(f, hashes[i])); }
  return sha([...blobs].sort((a, b) => (a[0] < b[0] ? -1 : 1)).map(([f, h]) => `${h} ${f}`).join("\n"));
}

/** Versions of the tools a check runs with (node always; cargo and rustc when present). */
export function toolVersions(env = process.env) {
  const v = (cmd, args) => { const r = spawnSync(cmd, args, { encoding: "utf8", windowsHide: true, env }); return r.status === 0 ? r.stdout.trim() : `${cmd}: none`; };
  return { node: process.version, cargo: v("cargo", ["-V"]), rustc: v("rustc", ["-V"]) };
}


export function gateInputKey(root, plan, { tools = toolVersions() } = {}) {
  const run = plan.run ?? {};
  const shape = {
    selected: Object.keys(plan.selected ?? {}).sort(),
    fmt: [...(run.fmt ?? [])].sort(),
    fmtAll: !!run.fmtAll,
    clippy: [...(run.clippy ?? [])].sort(),
    test: [...(run.test ?? [])].sort(),
    workspace: !!run.workspace,
    depCheck: !!run.depCheck,
    guards: !!run.guards,
    scriptTests: !!run.scriptTests,
    scripts: [...(run.scripts ?? [])].sort(),
    formal: !!run.formal,
    siteTests: !!run.siteTests,
    tools: !!run.tools,
    fidelity: !!run.fidelity,
    native: !!run.native,
    nativeAll: !!run.nativeAll,
    nativePkgs: [...(run.nativePkgs ?? [])].sort(),
    nativeBins: [...(run.nativeBins ?? [])].sort(),
    nativeLibs: [...(run.nativeLibs ?? [])].sort(),
    nativeAreas: [...(run.nativeAreas ?? [])].sort(),
  };
  return sha(JSON.stringify({ tools, shape, inputs: fingerprint(root, gateCacheInputs(plan)) }));
}

/** The cache at `dir`. key({ check, cmd, args, cwd, inputs }) hashes the check with its inputs' fingerprint; get/put by key. */
export function openCache(root, dir, { tools = toolVersions() } = {}) {
  // The fingerprint is taken fresh for every key: an earlier step may have rewritten an input (a build script regenerates its output).
  return {
    dir,
    key: ({ check, cmd, args, cwd = ".", inputs }) => sha(JSON.stringify({ check, cmd: path.basename(cmd).replace(/\.exe$/i, ""), args, cwd, tools, inputs: fingerprint(root, inputs) })),
    get: (key) => { try { return JSON.parse(fs.readFileSync(path.join(dir, `${key}.json`), "utf8")); } catch { return null; } },
    put: (key, info) => { fs.mkdirSync(dir, { recursive: true }); fs.writeFileSync(path.join(dir, `${key}.json`), JSON.stringify({ ...info, at: new Date().toISOString() })); },
  };
}

/** Run `fn` unless `key` holds a green result; record a green result. Returns { cached, hit?, result? }. */
export async function withCache(cache, key, fn, isGreen = (x) => x?.ok) {
  if (cache) { const hit = cache.get(key); if (hit) return { cached: true, hit }; }
  const result = await fn();
  if (cache && isGreen(result)) cache.put(key, { report: result.report ?? null, name: result.name ?? null });
  return { cached: false, result };
}
