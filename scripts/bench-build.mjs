// Build-speed benchmark: one cold build of a fixed crate set into a fresh target dir, then a warm one-file relink.
// Usage: node scripts/bench-build.mjs --label NAME --target DIR [--jobs 2] [--env KEY=VAL ...] [--keep]
//   cold   `cargo test --no-run -p sequence-core -p seq-mcp -p seq-peer` into an empty --target (deleted first)
//   relink append a comment to crates/seq-peer/tests/blobs.rs (restored after), rebuild: compile + link of one test binary
//   no-op  the same command again with nothing changed
//   size   bytes in the target dir after the cold build; test = running the built tests of that set
// Prints one JSON line. The caller owns the heavy-process slot (C:/dev/.heavy) and the cleanup.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

const a = process.argv.slice(2), opt = { env: {} };
for (let i = 0; i < a.length; i++) {
  if (a[i] === "--env") { const [k, ...v] = a[++i].split("="); opt.env[k] = v.join("="); }
  else if (a[i] === "--keep") opt.keep = true;
  else if (a[i] === "--skip-test") opt.skipTest = true;
  else opt[a[i].replace(/^--/, "")] = a[++i];
}
if (!opt.label || !opt.target) { console.error("--label and --target are required"); process.exit(64); }
const jobs = opt.jobs ?? "2", crates = ["-p", "sequence-core", "-p", "seq-mcp", "-p", "seq-peer"];
const env = { ...process.env, ...opt.env, CARGO_TARGET_DIR: opt.target, CARGO_BUILD_JOBS: jobs, SEQUENCE_FAKE_AGENT: "1" };
const run = (args) => { const t = Date.now(); const r = spawnSync("cargo", args, { env, stdio: ["ignore", "pipe", "pipe"], encoding: "utf8", maxBuffer: 1 << 28, windowsHide: true }); return { s: (Date.now() - t) / 1000, code: r.status, out: (r.stdout ?? "") + (r.stderr ?? "") }; };
const size = (d) => { let n = 0; const w = (p) => { for (const e of fs.readdirSync(p, { withFileTypes: true })) { const f = path.join(p, e.name); if (e.isDirectory()) w(f); else try { n += fs.statSync(f).size; } catch {} } }; if (fs.existsSync(d)) w(d); return n; };

fs.rmSync(opt.target, { recursive: true, force: true });
const res = { label: opt.label, jobs, env: opt.env };
const cold = run(["test", "--no-run", ...crates]);
res.cold_s = cold.s; res.cold_code = cold.code;
if (cold.code !== 0) { res.tail = cold.out.split("\n").slice(-15).join("\n"); console.log(JSON.stringify(res)); process.exit(1); }
res.target_mb = Math.round(size(opt.target) / 1048576);
res.noop_s = run(["test", "--no-run", ...crates]).s;
const f = "crates/seq-peer/tests/blobs.rs", orig = fs.readFileSync(f);
try { fs.appendFileSync(f, "\n// bench\n"); res.relink_s = run(["test", "--no-run", ...crates]).s; } finally { fs.writeFileSync(f, orig); }
if (!opt.skipTest) { const t = run(["test", "-p", "sequence-core", "-p", "seq-mcp", "-p", "seq-peer", "--no-fail-fast"]); res.test_s = t.s; res.test_code = t.code; res.passed = [...t.out.matchAll(/(\d+) passed/g)].reduce((x, m) => x + +m[1], 0); res.failed = [...t.out.matchAll(/(\d+) failed/g)].reduce((x, m) => x + +m[1], 0); }
if (!opt.keep) fs.rmSync(opt.target, { recursive: true, force: true });
console.log(JSON.stringify(res));
