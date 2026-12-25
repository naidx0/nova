// Nightly or manual, not the ticket gate: TLC on docs/formal/*.tla with a .cfg, then lake build; exit 1 failed, 2 tool missing.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

const FORMAL = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "docs", "formal");
const LEAN = path.join(FORMAL, "lean");

// TLC prints progress lines with running counts first; only the line that leaves 0 on the queue is the result.
export const summary = (out) => {
  const states = /([\d,]+) distinct states found, 0 states left on queue/.exec(out)?.[1];
  const depth = /depth of the complete state graph search is (\d+)/.exec(out)?.[1] ?? "?";
  return `${states ? Number(states.replace(/,/g, "")).toLocaleString("en-US") : "?"} distinct states, depth ${depth}`;
};

const missing = (what) => {
  console.error(`formal-check: ${what}. Install it (docs/formal/README.md) and run again.`);
  process.exit(2);
};
// On macOS, Homebrew's keg-only OpenJDK and ~/factory-run/formal-tools/tla2tools.jar are standard local installs.
const env = { ...process.env };
if (process.platform === "darwin" && fs.existsSync("/opt/homebrew/opt/openjdk/bin/java")) {
  env.PATH = `/opt/homebrew/opt/openjdk/bin:${env.PATH ?? ""}`;
}
const runs = (cmd, args, opts = {}) => spawnSync(cmd, args, { stdio: "ignore", windowsHide: true, env, ...opts }).status === 0;

function main() {
  const defaultJar = env.HOME ? path.join(env.HOME, "factory-run", "formal-tools", "tla2tools.jar") : "";
  const jar = env.TLA2TOOLS ?? (defaultJar && fs.existsSync(defaultJar) ? defaultJar : "");
  if (!jar) missing("TLA2TOOLS is not set to the path of tla2tools.jar");
  if (!fs.existsSync(jar)) missing(`TLA2TOOLS points at ${jar}, which does not exist`);
  if (!runs("java", ["-version"])) missing("java is not on PATH");
  if (!runs("lake", ["--version"], { cwd: LEAN })) missing("lake (Lean, via elan) is not on PATH");

  let failed = 0;
  const specs = fs.readdirSync(FORMAL).filter((f) => f.endsWith(".tla") && fs.existsSync(path.join(FORMAL, f.replace(/\.tla$/, ".cfg"))));
  if (specs.length === 0) { console.error("formal-check: no spec with a .cfg in docs/formal"); process.exit(1); }
  for (const spec of specs.sort()) {
    const name = spec.replace(/\.tla$/, "");
    const meta = fs.mkdtempSync(path.join(os.tmpdir(), "tlc-"));
    const r = spawnSync("java", ["-XX:+UseParallelGC", "-cp", jar, "tlc2.TLC", "-workers", "auto", "-metadir", meta, "-config", `${name}.cfg`, spec], { cwd: FORMAL, env, encoding: "utf8", windowsHide: true, maxBuffer: 64 << 20 });
    fs.rmSync(meta, { recursive: true, force: true });
    const out = `${r.stdout ?? ""}${r.stderr ?? ""}`;
    if (r.status === 0 && out.includes("Model checking completed. No error has been found.")) {
      console.log(`pass  ${name}: ${summary(out)}`);
    } else {
      failed++;
      const at = out.indexOf("Error:");
      console.log(`FAIL  ${name} (exit ${r.status}):\n${at >= 0 ? out.slice(at) : out}`);
    }
  }

  const proofs = fs.readdirSync(LEAN).filter((f) => f.endsWith(".lean"));
  const sorry = proofs.filter((f) => /\bsorry\b/.test(fs.readFileSync(path.join(LEAN, f), "utf8")));
  const work = fs.mkdtempSync(path.join(os.tmpdir(), "formal-lean-"));
  fs.cpSync(LEAN, work, { recursive: true });
  const lake = spawnSync("lake", ["build"], { cwd: work, env, encoding: "utf8", windowsHide: true });
  fs.rmSync(work, { recursive: true, force: true });
  const lakeOut = `${lake.stdout ?? ""}${lake.stderr ?? ""}`;
  if (lake.status === 0 && sorry.length === 0 && !/declaration uses 'sorry'/.test(lakeOut)) {
    console.log(`pass  lean: ${proofs.join(", ")}`);
  } else {
    failed++;
    console.log(`FAIL  lean (exit ${lake.status}${sorry.length ? `, sorry in ${sorry.join(", ")}` : ""}):\n${lakeOut}`);
  }
  process.exit(failed ? 1 : 0);
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) main();
