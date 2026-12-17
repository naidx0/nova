#!/usr/bin/env node
// perf-report: one command for Nova's numbers as the desktop app ships (Electron host, release seq-bridge and seqd), so
// a change can show a true before and after. Writes one JSON and one markdown table. Every timed metric runs N times
// and reports its median, min, max and spread; a metric whose spread passes NOISY is flagged, never hidden.
//   size     release seqd and seq-bridge bytes, the desktop launch chunk (bytes, gzip, the characters its budget counts),
//            desktop/dist, lazy chunks, the staged app (desktop/package.mjs) and Nova's own share of it
//   lines    non-blank lines of code per area (each crate, desktop/src, desktop host, desktop/test, scripts, native)
//   seqd     `seqd demo delegation` on the fake CLIs, wall and in-process
//   bridge   crates/seq-bridge/bench/rpc-bench.mjs: boot, a turn, and the hot calls (usage summary, thread, detail)
//   app      the staged app on a throwaway profile with the fake CLIs: window shown, interactive, the whole process
//            tree's memory idle, while a turn streams and after it, and opening a long and a short thread
// Every run uses a throwaway profile and the repo's fake agent CLIs (AGENTS.md "Fake binaries only" and "Real-app runs"). Builds nothing unless
// --build: then `cargo build --release --locked -p seq-bridge -p sequence-daemon` (CARGO_BUILD_JOBS 4 unless set) and
// `npm run build --prefix desktop` (after `npm ci` when desktop/node_modules is missing).
// Usage: node scripts/perf-report.mjs [--root CHECKOUT] [--build] [--runs 5] [--only size,lines,seqd,bridge,app]
//          [--settle 10] [--json FILE] [--md FILE] [--compare BASE.json]
// Exit 0 when the report was written (skipped sections are listed in it), 2 on a usage or build error.
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import fs from "node:fs";
import { createRequire } from "node:module";
import os from "node:os";
import path from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath, pathToFileURL } from "node:url";
import zlib from "node:zlib";
import { defaultAppPath, defaultSeqdPath } from "./check-footprint.mjs";

// The harness's own tree (rpc-bench, the verify-nova world, the fake CLIs, the DevTools driver) and, unless --root names
// another checkout, the tree it measures: a branch made before this script can be measured by the same harness.
const HARNESS = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const SELF = fileURLToPath(import.meta.url);
const WIN = process.platform === "win32";
const MiB = 2 ** 20;

/** A timed metric is noisy when (max - min) / median passes this: one run differed from another by over a quarter. */
export const NOISY = 0.25;

/** Median (the lower middle for an even count), min, max and relative spread of the finite numbers in `xs`. Runs that
 * differ around a median of 0 have no relative spread: null, which counts as noisy. */
export function summarize(xs) {
  const v = xs.filter(Number.isFinite).sort((a, b) => a - b);
  if (!v.length) return null;
  const median = v[Math.floor((v.length - 1) / 2)];
  const range = v.at(-1) - v[0];
  const spread = !range ? 0 : median ? Math.round((range / Math.abs(median)) * 1000) / 1000 : null;
  return { median, min: v[0], max: v.at(-1), spread, n: v.length };
}

/** Whether a summary is too spread to trust alone. */
export const noisy = (s) => s.n > 1 && (s.spread === null || s.spread > NOISY);

/** The assets index.html loads at launch: module scripts, module preloads and stylesheets, as paths relative to it. */
export function launchAssets(html) {
  const attr = (tag, name) => new RegExp(`\\b${name}\\s*=\\s*["']([^"']+)["']`, "i").exec(tag)?.[1];
  const scripts = [...html.matchAll(/<script\b[^>]*>/gi)].map((m) => m[0]).filter((t) => /type\s*=\s*["']module["']/i.test(t)).map((t) => attr(t, "src")).filter(Boolean);
  const links = [...html.matchAll(/<link\b[^>]*>/gi)].map((m) => m[0]);
  const rel = (t) => attr(t, "rel")?.toLowerCase();
  const preloads = links.filter((t) => rel(t) === "modulepreload").map((t) => attr(t, "href")).filter(Boolean);
  const styles = links.filter((t) => rel(t) === "stylesheet").map((t) => attr(t, "href")).filter(Boolean);
  return { scripts, preloads, styles };
}

function walk(dir, out = []) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walk(p, out);
    else if (e.isFile()) out.push(p);
  }
  return out;
}
/** Bytes of every regular file under `dir`; links are not followed. */
export const dirBytes = (dir) => walk(dir).reduce((n, f) => n + fs.lstatSync(f).size, 0);

/** The renderer bundle's numbers from a built desktop/dist. Throws when there is no index.html or no entry script, so a
 * missing build is reported as skipped, never as 0 bytes. */
export function distReport(dist) {
  const index = path.join(dist, "index.html");
  if (!fs.existsSync(index)) throw new Error(`no ${index}: build the desktop renderer (npm run build --prefix desktop)`);
  const a = launchAssets(fs.readFileSync(index, "utf8"));
  if (!a.scripts.length) throw new Error(`${index} loads no module script`);
  const file = (rel) => path.resolve(dist, rel);
  const js = [...a.scripts, ...a.preloads].map(file);
  const buf = Buffer.concat(js.map((f) => fs.readFileSync(f)));
  const all = walk(dist);
  const chunks = all.filter((f) => f.endsWith(".js"));
  const launch = new Set(js.map((f) => path.normalize(f)));
  return {
    launch_js: buf.length,
    launch_js_gzip: zlib.gzipSync(buf, { level: 9 }).length,
    // What desktop/vite.config.ts's launchBudget compares with its 380,000 limit: the entry chunk's JavaScript string
    // length, which counts UTF-16 units, not bytes.
    launch_js_chars: a.scripts.map(file).reduce((n, f) => n + fs.readFileSync(f, "utf8").length, 0),
    launch_css: a.styles.map(file).reduce((n, f) => n + fs.statSync(f).size, 0),
    dist_total: all.reduce((n, f) => n + fs.statSync(f).size, 0),
    js_chunks: chunks.length,
    lazy_chunks: chunks.filter((f) => !launch.has(path.normalize(f))).length,
  };
}

/** Files counted as code, by extension. */
export const CODE = /\.(rs|ts|tsx|js|mjs|cjs|css|py|sh|ps1)$/i;
/** The area a repo path belongs to for the line count, or null when it is not counted. */
export function areaOf(file) {
  const p = file.replace(/\\/g, "/");
  if (!CODE.test(p)) return null;
  const crate = /^crates\/([^/]+)\//.exec(p);
  if (crate) return `crates/${crate[1]}`;
  if (p.startsWith("desktop/src/")) return "desktop/src";
  if (p.startsWith("desktop/test/")) return "desktop/test";
  if (/^desktop\/[^/]+$/.test(p)) return "desktop/host";
  if (p.startsWith("native/")) return "native";
  if (p.startsWith("scripts/")) return "scripts";
  return null;
}
/** Non-blank lines per area in name order, then `total`, for tracked files read with `read(file)`. */
export function countLines(files, read) {
  const out = {};
  let total = 0;
  for (const f of files) {
    const area = areaOf(f);
    if (!area) continue;
    const n = read(f).split(/\r?\n/).filter((l) => l.trim()).length;
    out[area] = (out[area] ?? 0) + n;
    total += n;
  }
  return { ...Object.fromEntries(Object.entries(out).sort(([a], [b]) => (a < b ? -1 : 1))), total };
}

/** The process group a row of the app's tree counts in, or null for what is not Nova (a fake CLI, a shell, conhost). */
export function groupOf(row) {
  // The executable's own name: a path such as a throwaway profile's temp folder may say "nova" too.
  const name = (row.Name ?? "").split(/[\\/]/).pop().toLowerCase();
  if (/^seq-bridge(\.exe)?$/.test(name)) return "bridge";
  if (/^seqd(\.exe)?$/.test(name)) return "seqd";
  if (!/sequence|electron|nova/.test(name)) return null;
  const type = /--type=(\S+)/.exec(row.CommandLine ?? "")?.[1];
  if (!type) return "browser";
  return type === "gpu-process" ? "gpu" : type;
}
/** The rows of `root` and everything under it that are Nova's own (they have a group). A process outside the tree is
 * never one, whatever its name. */
export function treeRows(rows, root) {
  const tree = new Set([root]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const r of rows)
      if (tree.has(r.ParentProcessId) && !tree.has(r.ProcessId)) (tree.add(r.ProcessId), (grew = true));
  }
  return rows.filter((r) => tree.has(r.ProcessId) && groupOf(r));
}
/** The working set and private bytes (MiB) of the app's tree under `root` (treeRows), by group. */
export function treeMemory(rows, root) {
  const sum = { ws: 0, priv: 0, n: 0, groups: {} };
  for (const r of treeRows(rows, root)) {
    const g = groupOf(r);
    const ws = r.WorkingSetSize / MiB;
    const priv = r.PrivatePageCount / MiB;
    sum.ws += ws;
    sum.priv += priv;
    sum.n++;
    const s = (sum.groups[g] ??= { ws: 0, priv: 0, n: 0 });
    s.ws += ws;
    s.priv += priv;
    s.n++;
  }
  return sum;
}

/** Every process: id, parent, name, command line, working set and private bytes (resident size off Windows). */
function processes() {
  if (WIN) {
    const r = spawnSync("powershell.exe", ["-NoProfile", "-Command", "Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name,CommandLine,WorkingSetSize,PrivatePageCount | ConvertTo-Json -Compress"], { encoding: "utf8", maxBuffer: 64 << 20, windowsHide: true });
    return JSON.parse(r.stdout);
  }
  // BSD-style `ps axo`, which macOS and Linux's procps both read the same way.
  const ps = (cols) => spawnSync("ps", ["axo", cols], { encoding: "utf8", maxBuffer: 64 << 20, windowsHide: true }).stdout ?? "";
  return parsePs(ps("pid=,ppid=,rss=,comm="), ps("pid=,args="));
}
/** The summed working set and private bytes (MiB) of a fixed set of processes, cheap enough to sample a streaming turn
 * every 100 ms without loading it: one PowerShell kept open on Windows (each new one costs 0.5 to 1.5 s of CPU, about
 * 10 ms a sample once it runs), one `ps` call elsewhere. */
function pidSampler(pids) {
  const list = pids.join(",");
  if (!WIN)
    return {
      async sample() {
        const kib = (run("ps", ["-o", "rss=", "-p", list]).stdout ?? "").split(/\s+/).filter(Boolean).reduce((n, x) => n + Number(x), 0);
        return { ws: kib / 1024, priv: kib / 1024 };
      },
      close() {},
    };
  const ps = spawn("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", "-"], { windowsHide: true, stdio: ["pipe", "pipe", "ignore"] });
  const waiting = [];
  createInterface({ input: ps.stdout }).on("line", (l) => l.startsWith("S ") && waiting.shift()?.(l));
  return {
    sample: () =>
      new Promise((ok) => {
        waiting.push((l) => {
          const [, ws, priv] = l.split(" ").map(Number);
          ok({ ws: ws / MiB, priv: priv / MiB });
        });
        ps.stdin.write(`$p = @(Get-Process -Id ${list} -ErrorAction SilentlyContinue); 'S {0} {1}' -f [int64]($p | Measure-Object WorkingSet64 -Sum).Sum, [int64]($p | Measure-Object PrivateMemorySize64 -Sum).Sum\n`);
      }),
    close: () => (ps.stdin.end(), ps.kill()),
  };
}

/** Rows from `ps axo pid=,ppid=,rss=,comm=` and `ps axo pid=,args=` (rss in KiB). The executable and the command line
 * come from separate calls because either may hold spaces, so each is its row's last column. */
export function parsePs(stat, argv) {
  const args = new Map(argv.trim().split("\n").map((l) => /^\s*(\d+)\s(.*)$/.exec(l)).filter(Boolean).map(([, pid, a]) => [+pid, a]));
  return stat.trim().split("\n").flatMap((l) => {
    const hit = /^\s*(\d+)\s+(\d+)\s+(\d+)\s(.*)$/.exec(l);
    if (!hit) return [];
    const [, pid, ppid, rss, comm] = hit;
    return [{ ProcessId: +pid, ParentProcessId: +ppid, Name: comm, CommandLine: args.get(+pid) ?? "", WorkingSetSize: rss * 1024, PrivatePageCount: rss * 1024 }];
  });
}

/** Per metric: median before and after, the change in percent, and whether either side was noisy (a change inside the
 * noise proves nothing). A metric on one side only shows n/a on the other. */
export function compare(base, now) {
  const keys = [...new Set([...Object.keys(base.metrics ?? {}), ...Object.keys(now.metrics ?? {})])];
  return keys.map((k) => {
    const b = base.metrics?.[k]?.value ?? null;
    const n = now.metrics?.[k]?.value ?? null;
    const change = b != null && n != null && b !== 0 ? Math.round(((n - b) / Math.abs(b)) * 1000) / 10 : null;
    const noisy = !!(base.metrics?.[k]?.noisy || now.metrics?.[k]?.noisy);
    return { metric: k, before: b, after: n, change, noisy, unit: now.metrics?.[k]?.unit ?? base.metrics?.[k]?.unit };
  });
}

const fmt = (v) => (v == null ? "n/a" : Number.isInteger(v) ? v.toLocaleString("en-US") : v.toLocaleString("en-US", { maximumFractionDigits: 1 }));

export function renderMarkdown(report, base) {
  const m = report.machine;
  const lines = [
    `# Nova perf report`,
    ``,
    `Commit \`${report.commit}\`${report.dirty ? " (working tree dirty)" : ""}${report.harness ? `, measured by the harness at \`${report.harness}\`` : ""}, ${report.at}. ${m.host}, ${m.cpus} cores, ${m.total_ram_gb} GB RAM.`,
    `Spread is (max - min) / median over the runs; over ${NOISY * 100}% is flagged noisy and should not be trusted alone.`,
    ``,
  ];
  if (base) {
    lines.push(`Compared with \`${base.commit}\` (${base.at}).`, ``, `| Metric | Before | After | Change | Unit | |`, `|---|---:|---:|---:|---|---|`);
    for (const r of compare(base, report)) lines.push(`| ${r.metric} | ${fmt(r.before)} | ${fmt(r.after)} | ${r.change == null ? "n/a" : `${r.change > 0 ? "+" : ""}${r.change}%`} | ${r.unit} | ${r.noisy ? "noisy" : ""} |`);
  } else {
    lines.push(`| Metric | Median | Low | High | Spread | N | Unit | |`, `|---|---:|---:|---:|---:|---:|---|---|`);
    for (const [k, v] of Object.entries(report.metrics))
      lines.push(v.n > 1 ? `| ${k} | ${fmt(v.value)} | ${fmt(v.min)} | ${fmt(v.max)} | ${v.spread === null ? "n/a" : `${Math.round(v.spread * 100)}%`} | ${v.n} | ${v.unit} | ${v.noisy ? "noisy" : ""} |` : `| ${k} | ${fmt(v.value)} | - | - | - | 1 | ${v.unit} | |`);
  }
  lines.push(``, `## The machine during the run`, ``, `Taken before each section and each run: other builds are rustc, cargo and link processes, from other work on the same computer.`, ``, `| Before | Free RAM | CPU busy | Other builds |`, `|---|---:|---:|---:|`);
  for (const x of m.samples) lines.push(`| ${x.section} | ${x.free_ram_gb} GB | ${x.cpu_busy_pct}% | ${x.builds} |`);
  lines.push(``, `## How each was measured`, ``);
  for (const [section, how] of Object.entries(report.how)) lines.push(`- ${section}: ${how}`);
  if (Object.keys(report.skipped).length) lines.push(``, `## Skipped`, ``, ...Object.entries(report.skipped).map(([k, v]) => `- ${k}: ${v}`));
  if (report.warnings.length) lines.push(``, `## Warnings`, ``, ...report.warnings.map((w) => `- ${w}`));
  return lines.join("\n") + "\n";
}

// ---------- running ----------

function run(cmd, args, opts = {}) {
  const t = process.hrtime.bigint();
  const r = spawnSync(cmd, args, { encoding: "utf8", maxBuffer: 64 << 20, windowsHide: true, ...opts });
  return { ...r, ms: Number(process.hrtime.bigint() - t) / 1e6 };
}
function must(r, what) {
  if (r.error) throw new Error(`${what}: ${r.error.message}`);
  if (r.status !== 0) throw new Error(`${what} exited ${r.status}: ${(r.stderr || r.stdout || "").slice(-400)}`);
  return r.stdout;
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const tempDir = (prefix) => fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), prefix)));
const remove = (dir) => {
  try {
    fs.rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
  } catch (e) {
    process.stderr.write(`perf-report: left ${dir}: ${e.code}\n`);
  }
};

/** Durations between existing demo events. Keep transcript payloads out of the report. */
export function demoTimings(transcript) {
  const steps = transcript.split(/\r?\n/).flatMap((line) => {
    try {
      return [JSON.parse(line)];
    } catch {
      return [];
    }
  });
  const lead = (step) => steps.find((s) => s?.from === "lead" && s.msg?.lead === step)?.t_ms;
  const harness = (kind, predicate = () => true) =>
    steps.find((s) => s?.from === "harness" && s.msg?.kind === kind && predicate(s.msg))?.t_ms;
  const connect = lead("connected");
  const delegated = harness("delegated");
  const finished = harness("task_finished", (msg) => msg.status === "done");
  const done = lead("done");
  if (![connect, delegated, finished, done].every(Number.isFinite)
      || !(0 <= connect && connect <= delegated && delegated <= finished && finished <= done)) {
    throw new Error("seqd demo delegation did not complete all stages");
  }
  return {
    inproc: done,
    connect,
    prepare: delegated - connect,
    child: finished - delegated,
    finish: done - finished,
  };
}

/** CPU busy share over `ms`, from the kernel's per-core counters (works where os.loadavg() is all zeros: Windows). */
async function cpuBusy(ms = 1000) {
  const snap = () => os.cpus().reduce((a, c) => ((a.idle += c.times.idle), (a.all += Object.values(c.times).reduce((x, y) => x + y, 0)), a), { idle: 0, all: 0 });
  const a = snap();
  await sleep(ms);
  const b = snap();
  return Math.round((100 * (1 - (b.idle - a.idle) / (b.all - a.all))) * 10) / 10;
}
function buildsRunning() {
  const names = WIN ? run("tasklist", ["/fo", "csv", "/nh"]).stdout ?? "" : run("ps", ["axo", "comm="]).stdout ?? "";
  return (names.match(/\b(rustc|cargo|link)(\.exe)?\b/gi) ?? []).length;
}
async function machineSample(section) {
  return { section, free_ram_gb: Math.round((os.freemem() / 2 ** 30) * 10) / 10, cpu_busy_pct: await cpuBusy(), builds: buildsRunning() };
}

const EXE = WIN ? ".exe" : "";
const driverRequire = createRequire(path.join(HARNESS, "desktop", "package.json"));

/** The staged app (desktop/package.mjs) from the release pair, in a temp folder; null with the reason when it cannot. */
export function stage(o, report) {
  const desktop = path.join(o.root, "desktop");
  const base = tempDir("nova-perf-stage-");
  // Registered before the copy: a copy that fails half way still leaves nothing behind.
  report.cleanup.push(base);
  const dir = path.join(base, "Nova");
  must(run(process.execPath, [path.join(desktop, "package.mjs"), dir, o.bridge, o.seqd], { cwd: desktop }), "desktop/package.mjs");
  const exe = process.platform === "darwin" ? path.join(dir, "Nova.app", "Contents", "MacOS", "sequence") : path.join(dir, `sequence${EXE}`);
  const app = process.platform === "darwin" ? path.join(dir, "Nova.app", "Contents", "Resources", "app") : path.join(dir, "resources", "app");
  return { dir, exe, app };
}

const SECTIONS = {
  size(o, m, report) {
    report.how.size = "file bytes of the release binaries (cargo build --release); desktop/dist as built (gzip level 9 of the launch JS, which is index.html's module script and module preloads; lazy chunks are the other .js files); the app staged by desktop/package.mjs from the release pair, whole and Nova's own resources/app";
    for (const [k, p] of [["size.seqd", o.seqd], ["size.seq_bridge", o.bridge]]) {
      if (fs.existsSync(p)) m(k, [fs.statSync(p).size], "bytes");
      else report.warnings.push(`${k}: no ${p}`);
    }
    const d = distReport(path.join(o.root, "desktop", "dist"));
    for (const [k, v] of Object.entries(d)) m(`size.${k}`, [v], /chunks$/.test(k) ? "count" : k.endsWith("chars") ? "chars" : "bytes");
    if (!o.staged) return "the staged app was not made (see warnings)";
    m("size.package_total", [dirBytes(o.staged.dir)], "bytes");
    m("size.package_app", [dirBytes(o.staged.app)], "bytes");
  },
  lines(o, m, report) {
    report.how.lines = "non-blank lines of tracked files (git ls-files) ending .rs .ts .tsx .js .mjs .cjs .css .py .sh .ps1, per area; desktop/host is the files directly in desktop/";
    const files = must(run("git", ["ls-files", "-z"], { cwd: o.root }), "git ls-files").split("\0").filter(Boolean);
    const counts = countLines(files, (f) => {
      try {
        return fs.readFileSync(path.join(o.root, f), "utf8");
      } catch {
        return "";
      }
    });
    if (!counts.native) report.warnings.push("lines.native: no native/ in this tree (the GPUI app is retired), so it is not listed");
    for (const [k, v] of Object.entries(counts)) m(`lines.${k}`, [v], "lines");
  },
  seqd(o, m, report) {
    report.how.seqd = `\`seqd demo delegation --bins tests/fixtures/fake-bins\` (a fake lead delegates to a fake sub-agent through seq-mcp), ${o.runs} runs in a throwaway home: wall time and the demo's own clock from start through lead connected, delegation, child finished, and lead done`;
    if (!fs.existsSync(o.seqd)) return `no ${o.seqd}`;
    const timings = [];
    for (let i = 0; i < o.runs; i++) {
      // Keep the socket path short enough for sockaddr_un, even under macOS's temp folder.
      const home = tempDir("nd-");
      try {
        // The demo runs in a project of its own: a folder that holds the data folder is refused as a project.
        for (const d of ["tmp", "project"]) fs.mkdirSync(path.join(home, d));
        const env = { PATH: process.env.PATH, HOME: home, USERPROFILE: home, TEMP: path.join(home, "tmp"), TMP: path.join(home, "tmp"), TMPDIR: path.join(home, "tmp"), SEQUENCE_DATA: path.join(home, "data"), SystemRoot: process.env.SystemRoot, NOVA_DISABLE_UPDATE_CHECK: "1" };
        const r = run(o.seqd, ["demo", "delegation", "--bins", path.join(HARNESS, "tests", "fixtures", "fake-bins")], { env, cwd: path.join(home, "project"), timeout: 60000 });
        if (r.status !== 0) {
          throw new Error(`seqd demo delegation failed (${r.error?.code ?? r.signal ?? r.status})`);
        }
        timings.push({ wall: r.ms, ...demoTimings(r.stdout) });
      } finally {
        remove(home);
      }
    }
    for (const stage of Object.keys(timings[0])) {
      m(`seqd.demo_delegation_${stage}`, timings.map((t) => t[stage]), "ms");
    }
  },
  async bridge(o, m, report) {
    report.how.bridge = `crates/seq-bridge/bench/rpc-bench.mjs on the release seq-bridge (one authenticated WebSocket as the app opens it, fake Claude, a 400-file git repo, 2,000 usage rows), ${o.runs} runs: boot is spawn to the first home answer; turn is send to the first text and to the end of a new thread's turn (p50 of 6); each rpc is the p50 of 20 warm calls, usage being the Usage view's summary`;
    if (!fs.existsSync(o.bridge)) return `no ${o.bridge}`;
    const keys = {
      "bridge.boot": (r) => r.boot_total_ms,
      "bridge.turn_first_text": (r) => r.turn.send_to_first_text_ms?.p50,
      "bridge.turn_end": (r) => r.turn.send_to_end_ms.p50,
      "bridge.rpc_home": (r) => r.rpc.home.p50,
      "bridge.rpc_thread": (r) => r.rpc.thread.p50,
      "bridge.rpc_detail": (r) => r.rpc.detail.p50,
      "bridge.usage_summary": (r) => r.rpc.usage.p50,
    };
    const got = Object.fromEntries(Object.keys(keys).map((k) => [k, []]));
    for (let i = 0; i < o.runs; i++) {
      report.machine.samples.push(await machineSample(`bridge run ${i + 1}`));
      const out = path.join(tempDir("nova-perf-rpc-"), "rpc.json");
      try {
        must(run(process.execPath, [path.join(HARNESS, "crates", "seq-bridge", "bench", "rpc-bench.mjs"), "--bin", o.bridge, "--threads", "6", "--warm", "3", "--iters", "20", "--usage", "2000", "--out", out], { cwd: HARNESS, timeout: 600000 }), "rpc-bench");
        const r = JSON.parse(fs.readFileSync(out, "utf8"));
        for (const [k, pick] of Object.entries(keys)) got[k].push(pick(r));
      } finally {
        remove(path.dirname(out));
      }
    }
    for (const [k, xs] of Object.entries(got)) m(k, xs, "ms");
  },
  async app(o, m, report) {
    report.how.app = `the app staged from the release pair, ${o.runs} launches, each on a fresh throwaway profile (verify-nova makeWorld: fake CLIs, isolated home and data) with DevTools on loopback. window_shown is ms from spawn to the page's load event, when desktop/main.cjs shows the window (made hidden, it paints while hidden, so its visibility timeline says "visible" from its first moment); first_contentful_paint is ms from spawn to the page's first contentful paint, the first frame with content presented after the window shows; interactive is ms from spawn to the first frame with a visible composer, by the page's clock (none when the composer was up before DevTools attached). Memory is the whole process tree (browser, renderers, GPU, utility, seq-bridge, seqd; never the fake CLIs), working set${WIN ? "" : " (resident size)"} and private bytes summed, median of 3 samples a second apart, idle after ${o.settle} s and ${o.settle} s after a turn (fake Claude, a 300-word Markdown answer in two-word pieces 25 ms apart) ends; the turn's peak samples the app's processes as it starts every 100 ms while it streams (${WIN ? "one PowerShell kept open, about 10 ms a sample" : "ps"}), none when the stream ended first. Opening a thread is ms from a click on its sidebar row to its text being in the page, at frame granularity, median of 4 alternations between a long thread (12 turns of long Markdown) and a short one`;
    // The fake agent CLIs are Python: without it the verify-nova world exits the process (no cleanup, no report).
    if (!(WIN ? ["python", "py"] : ["python3", "python"]).some((c) => run(c, ["-c", "import sys"]).status === 0)) return "no python on PATH: the fake agent CLIs are Python scripts";
    if (!o.staged) return "the staged app was not made (see warnings)";
    let chromium;
    try {
      ({ chromium } = driverRequire("playwright-core"));
    } catch (e) {
      return `playwright-core is not installed in desktop/ (npm ci --prefix desktop): ${e.message}`;
    }
    const { makeWorld } = await import(pathToFileURL(path.join(HARNESS, ".claude", "skills", "verify-nova", "verify-nova.mjs")).href);
    const keys = ["app.window_shown", "app.first_contentful_paint", "app.interactive", "app.idle_tree_ws", "app.idle_tree_private", "app.idle_chromium_ws", "app.idle_bridge_ws", "app.stream_peak_tree_ws", "app.after_turn_tree_ws", "app.after_turn_growth", "app.open_long_thread", "app.open_short_thread"];
    const got = Object.fromEntries(keys.map((k) => [k, []]));
    for (let i = 0; i < o.runs; i++) {
      process.stderr.write(`perf-report: app run ${i + 1}/${o.runs}\n`);
      report.machine.samples.push(await machineSample(`app run ${i + 1}`));
      // One launch that fails is a warning and a missing value, not the end of the others.
      const r = await appRun(o, chromium, makeWorld, (w) => report.warnings.push(`app run ${i + 1}: ${w}`)).catch((e) => (report.warnings.push(`app run ${i + 1}: ${String(e.message).slice(0, 300)}`), {}));
      for (const k of keys) got[k].push(r[k] ?? null);
    }
    for (const k of keys) m(k, got[k], /thread|shown|paint|interactive/.test(k) ? "ms" : "MiB");
  },
};

const REPLY =
  "Updated **page titles** across the app.\n\n" +
  Array.from({ length: 12 }, (_, i) => `- Step ${i + 1}: The navigation titles now carry the workspace name, and an empty section falls back to the workspace alone.`).join("\n") +
  "\n\n```ts\nconst name = section.trim()\nreturn name ? name + ' / Studio' : 'Studio'\n```\n\nThe navigation titles now carry the workspace name, and an empty section falls back to the workspace alone.\n";
const LONG_PARTS = 12;
const SWITCHES = 4;

async function sampleTree(pid, n = 3) {
  const xs = [];
  for (let i = 0; i < n; i++) {
    if (i) await sleep(1000);
    xs.push(treeMemory(processes(), pid));
  }
  const med = (f) => summarize(xs.map(f)).median;
  return { ws: med((s) => s.ws), priv: med((s) => s.priv), chromium: med((s) => s.ws - (s.groups.bridge?.ws ?? 0) - (s.groups.seqd?.ws ?? 0)), bridge: med((s) => s.groups.bridge?.ws ?? 0) };
}

async function appRun(o, chromium, makeWorld, warn) {
  const world = tempDir("nova-perf-app-");
  const reply = path.join(world, "reply.md");
  fs.writeFileSync(reply, REPLY);
  const env = makeWorld({ world, evidence: path.join(world, "proof") }, { env: ["FAKE_REPLY_MS=25"], reply }, SELF);
  const started = Date.now();
  const child = spawn(o.staged.exe, ["--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0"], { env, cwd: world, windowsHide: true, stdio: ["ignore", "ignore", "pipe"] });
  const exited = once(child, "exit");
  let browser;
  try {
    const url = await new Promise((ok, fail) => {
      const timer = setTimeout(() => fail(new Error("no DevTools endpoint in 30 s")), 30000);
      child.on("exit", (c) => fail(new Error(`the app exited ${c} before DevTools opened`)));
      createInterface({ input: child.stderr }).on("line", (line) => {
        const hit = /DevTools listening on (ws:\/\/\S+)/.exec(line);
        if (hit) (clearTimeout(timer), ok(hit[1]));
      });
    });
    browser = await chromium.connectOverCDP(url);
    const context = browser.contexts()[0];
    const page = context.pages()[0] || (await context.waitForEvent("page"));
    // The composer's first frame by the page's own clock: a time taken here, after DevTools attached, could never be
    // earlier than the attach. A composer already up when DevTools attached gives this run no value.
    const composer = await Promise.race([
      page.evaluate(
        () =>
          new Promise((ok) => {
            const up = () => [...document.querySelectorAll("textarea")].some((t) => {
              const r = t.getBoundingClientRect();
              return r.width > 0 && r.height > 0 && getComputedStyle(t).visibility !== "hidden";
            });
            if (up()) return ok(null);
            const tick = (t) => (up() ? ok(performance.timeOrigin + t) : requestAnimationFrame(tick));
            requestAnimationFrame(tick);
          }),
      ),
      sleep(30000).then(() => Promise.reject(new Error("no composer in 30 s"))),
    ]);
    if (composer === null) warn("the composer was up before DevTools attached, so this run has no interactive time");
    // desktop/main.cjs shows the window right after loadURL resolves, which is the page's load event. The window is made
    // with show: false but paints while hidden, so the page is "visible" from its first moment and its visibility
    // timeline cannot say when the window appeared. Its first contentful paint is the first frame with content presented
    // once the window shows; it lands after the composer, so it is waited for (10 s at most).
    const { loaded, fcp } = await page.evaluate(async () => {
      const nav = performance.getEntriesByType("navigation")[0];
      const paint = await new Promise((ok) => {
        const hit = () => performance.getEntriesByName("first-contentful-paint")[0];
        if (hit()) return ok(hit());
        new PerformanceObserver(() => hit() && ok(hit())).observe({ type: "paint", buffered: true });
        setTimeout(() => ok(hit() ?? null), 10000);
      });
      return {
        loaded: nav?.loadEventEnd ? performance.timeOrigin + nav.loadEventEnd : null,
        fcp: paint ? performance.timeOrigin + paint.startTime : null,
      };
    });
    await sleep(o.settle * 1000);
    const idle = await sampleTree(child.pid);

    // The streaming turn, as a person sends it: the composer, then the peak while the answer arrives.
    const call = (method, params) => page.evaluate(([mth, p]) => window.nova.call(mth, p), [method, params]);
    const project = path.join(world, "Studio");
    const { providers } = await call("models");
    const model = providers.find((p) => p.id === "claude").models[0];
    await call("project", { path: project, name: "Studio" });
    await call("account", { provider: "claude", label: "Studio", model: model.id });
    await page.getByTitle("Refresh", { exact: true }).first().click();
    await page.locator(".setup").getByText("Studio").waitFor();
    await page.locator("textarea").fill("Update page titles to include the workspace name.");
    // The app's own processes as the turn starts, sampled every 100 ms while the answer streams; null when the stream
    // ended before one sample.
    const sampler = pidSampler(treeRows(processes(), child.pid).map((r) => r.ProcessId));
    let peak = null;
    try {
      await sampler.sample(); // the sampler's own start, paid before the turn
      await page.getByTitle("Send", { exact: true }).click();
      await page.locator(".streaming").waitFor({ timeout: 30000 });
      while (await page.locator(".streaming").count()) {
        peak = Math.max(peak ?? 0, (await sampler.sample()).ws);
        await sleep(100);
      }
    } finally {
      sampler.close();
    }
    await page.locator(".working").waitFor({ state: "detached", timeout: 60000 });
    await sleep(o.settle * 1000);
    const after = await sampleTree(child.pid);

    // A long thread and a short one, through the app's own send, then opened from the sidebar in turn.
    await page.evaluate(
      async ({ project, model, parts }) => {
        const ENDS = ["done", "turn_end", "result", "finished"];
        async function turn(text, thread_id) {
          const ended = new Set();
          let tid;
          let done;
          const finished = new Promise((r) => (done = r));
          const off = window.nova.listen((e) => {
            if (e.topic !== "thread://event" || !ENDS.includes(e.payload?.event?.type)) return;
            ended.add(String(e.payload.thread_id));
            if (tid && ended.has(tid)) done();
          });
          try {
            tid = String(await window.nova.call("send", { project, provider: "claude", model: model.id, effort: model.recommended || model.efforts?.[0] || "", text, ...(thread_id ? { thread_id } : {}) }));
            if (ended.has(tid)) done();
            await Promise.race([finished, new Promise((_, fail) => setTimeout(() => fail(new Error("turn timed out")), 60000))]);
            return tid;
          } finally {
            off();
          }
        }
        const long = await turn("Long thread part 1\nSTREAM 300 0");
        for (let k = 2; k <= parts; k++) await turn(`Long thread part ${k}\nSTREAM 300 0`, long);
        await turn("Short thread\nSTREAM 14 0");
      },
      { project, model, parts: LONG_PARTS },
    );
    const row = (title) => page.locator(".threadLink", { has: page.locator(".rowTitle", { hasText: title }) }).first();
    await row("Long thread part 1").waitFor({ timeout: 15000 });
    await row("Short thread").waitFor({ timeout: 15000 });
    // From the click to the frame where the thread's own text is in the page: STREAM 300 ends every long answer with
    // "STREAM-END 6" and STREAM 14 the short one with "STREAM-END 1"; neither is in the other thread or the sidebar.
    const open = (title, marker) =>
      page.evaluate(
        ({ title, marker }) =>
          new Promise((ok, fail) => {
            const rowEl = [...document.querySelectorAll(".threadLink")].find((b) => b.querySelector(".rowTitle")?.textContent.includes(title));
            if (!rowEl) return fail(new Error(`no sidebar row ${title}`));
            if (document.body.textContent.includes(marker)) return fail(new Error(`${marker} is in the page before the click`));
            const t0 = performance.now();
            rowEl.click();
            const tick = () => {
              if (document.body.textContent.includes(marker)) ok(performance.now() - t0);
              else if (performance.now() - t0 > 20000) fail(new Error(`${title} did not open in 20 s`));
              else requestAnimationFrame(tick);
            };
            requestAnimationFrame(tick);
          }),
        { title, marker },
      );
    const longs = [];
    const shorts = [];
    for (let k = 0; k < SWITCHES; k++) {
      longs.push(await open("Long thread part 1", "STREAM-END 6"));
      shorts.push(await open("Short thread", "STREAM-END 1"));
    }
    return {
      "app.window_shown": loaded == null ? null : Math.round(loaded - started),
      "app.first_contentful_paint": fcp == null ? null : Math.round(fcp - started),
      "app.interactive": composer == null ? null : Math.round(composer - started),
      "app.idle_tree_ws": idle.ws,
      "app.idle_tree_private": idle.priv,
      "app.idle_chromium_ws": idle.chromium,
      "app.idle_bridge_ws": idle.bridge,
      "app.stream_peak_tree_ws": peak,
      "app.after_turn_tree_ws": after.ws,
      "app.after_turn_growth": after.ws - idle.ws,
      "app.open_long_thread": summarize(longs).median,
      "app.open_short_thread": summarize(shorts).median,
    };
  } finally {
    await browser?.close().catch(() => {});
    await Promise.race([exited, sleep(10000)]);
    if (child.exitCode === null) {
      if (WIN) run("taskkill", ["/pid", String(child.pid), "/t", "/f"]);
      else child.kill();
      await Promise.race([exited, sleep(5000)]);
    }
    remove(world);
  }
}

function build(root) {
  const env = { ...process.env, CARGO_BUILD_JOBS: process.env.CARGO_BUILD_JOBS ?? "4" };
  const step = (what, cmd, args) => {
    process.stderr.write(`perf-report: ${what}\n`);
    // npm is a .cmd on Windows, which only a shell starts.
    const [c, a] = WIN && cmd === "npm" ? ["cmd", ["/d", "/s", "/c", "npm", ...args]] : [cmd, args];
    const r = spawnSync(c, a, { stdio: "inherit", env, cwd: root, windowsHide: true });
    if (r.status !== 0) throw new Error(`${what} exited ${r.status}`);
  };
  step("cargo build --release", "cargo", ["build", "--release", "--locked", "-p", "seq-bridge", "-p", "sequence-daemon"]);
  if (!fs.existsSync(path.join(root, "desktop", "node_modules"))) step("npm ci --prefix desktop", "npm", ["ci", "--prefix", "desktop"]);
  step("npm run build --prefix desktop", "npm", ["run", "build", "--prefix", "desktop"]);
}

/** Built artifacts older than HEAD's commit time may not be this commit's: say so in the report. */
function staleness(root, paths, report) {
  const at = Number(run("git", ["log", "-1", "--format=%ct"], { cwd: root }).stdout.trim()) * 1000;
  for (const p of paths) if (fs.existsSync(p) && fs.statSync(p).mtimeMs < at) report.warnings.push(`${path.relative(root, p)} was built before HEAD was committed: rebuild (--build) if it may differ`);
}

export async function main(argv) {
  const o = { runs: 5, settle: 10, only: Object.keys(SECTIONS), root: HARNESS };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--build") o.build = true;
    else if (a === "--runs") o.runs = Number(argv[++i]);
    else if (a === "--settle") o.settle = Number(argv[++i]);
    else if (a === "--only") o.only = argv[++i].split(",");
    else if (a === "--json") o.json = path.resolve(argv[++i]);
    else if (a === "--md") o.md = path.resolve(argv[++i]);
    else if (a === "--compare") o.compare = path.resolve(argv[++i]);
    else if (a === "--seqd") o.seqd = path.resolve(argv[++i]);
    else if (a === "--bridge") o.bridge = path.resolve(argv[++i]);
    else if (a === "--root") o.root = path.resolve(argv[++i]);
    else return (console.error(`unknown argument ${a}`), 2);
  }
  const unknown = o.only.filter((s) => !SECTIONS[s]);
  if (unknown.length || !(o.runs >= 1) || !(o.settle >= 0)) return (console.error(`bad --only ${unknown}, --runs or --settle`), 2);
  if (!fs.existsSync(path.join(o.root, ".git"))) return (console.error(`--root ${o.root} is not a checkout`), 2);
  o.seqd ??= defaultSeqdPath(o.root);
  o.bridge ??= defaultAppPath(o.root);
  if (o.build) {
    try {
      build(o.root);
    } catch (e) {
      console.error(`perf-report: ${e.message}`);
      return 2;
    }
  }
  const head = (dir) => run("git", ["rev-parse", "HEAD"], { cwd: dir }).stdout.trim();
  const sha = head(o.root);
  const stamp = new Date().toISOString();
  o.json ??= path.join(o.root, "target", "perf-report", `perf-${sha.slice(0, 9)}-${stamp.replace(/[:.]/g, "-")}.json`);
  o.md ??= o.json.replace(/\.json$/, ".md");
  const report = {
    at: stamp,
    commit: sha,
    dirty: !!run("git", ["status", "--porcelain", "--untracked-files=no"], { cwd: o.root }).stdout.trim(),
    // The harness that measured it, when it is another checkout (--root).
    harness: o.root === HARNESS ? undefined : head(HARNESS),
    runs: o.runs,
    machine: { host: `${os.platform()} ${os.release()} ${os.arch()} ${os.cpus()[0]?.model?.trim() ?? ""}`, cpus: os.cpus().length, total_ram_gb: Math.round((os.totalmem() / 2 ** 30) * 10) / 10, samples: [] },
    metrics: {},
    how: {},
    skipped: {},
    warnings: [],
    cleanup: [],
  };
  staleness(o.root, [o.seqd, o.bridge, path.join(o.root, "desktop", "dist", "index.html")], report);
  if (o.only.some((s) => s === "size" || s === "app")) {
    try {
      if (!fs.existsSync(o.bridge) || !fs.existsSync(o.seqd)) throw new Error(`needs ${o.bridge} and ${o.seqd}`);
      o.staged = stage(o, report);
    } catch (e) {
      report.warnings.push(`staging the app: ${String(e.message).slice(0, 300)}`);
    }
  }
  try {
    for (const name of o.only) {
      process.stderr.write(`perf-report: ${name}\n`);
      report.machine.samples.push(await machineSample(name));
      const m = (k, xs, unit) => {
        const s = summarize(xs);
        if (!s) return report.warnings.push(`${k}: no value in ${xs.length} runs`);
        report.metrics[k] = { value: s.median, min: s.min, max: s.max, spread: s.spread, n: s.n, unit, noisy: noisy(s), runs: xs };
      };
      try {
        const why = await SECTIONS[name](o, m, report);
        if (why) report.skipped[name] = why;
      } catch (e) {
        report.skipped[name] = `error: ${String(e.message ?? e).slice(0, 400)}`;
      }
    }
    report.machine.samples.push(await machineSample("end"));
  } finally {
    for (const d of report.cleanup) remove(d);
  }
  delete report.cleanup;
  const base = o.compare ? JSON.parse(fs.readFileSync(o.compare, "utf8")) : null;
  const md = renderMarkdown(report, base);
  fs.mkdirSync(path.dirname(o.json), { recursive: true });
  fs.mkdirSync(path.dirname(o.md), { recursive: true });
  fs.writeFileSync(o.json, JSON.stringify(report, null, 2) + "\n");
  fs.writeFileSync(o.md, md);
  process.stdout.write(md + `\nWrote ${o.json}\nWrote ${o.md}\n`);
  return 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  main(process.argv.slice(2)).then((c) => process.exit(c), (e) => (console.error(e.stack ?? e), process.exit(2)));
}
