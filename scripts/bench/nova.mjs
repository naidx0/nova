#!/usr/bin/env node
// nova-bench: one command for how fast and lean Nova is end to end, into one report and one baseline (docs/BENCH.md,
// "One command: nova-bench"). Sections, each skipped with a reason when it cannot run, never reported as 0:
//   size      bytes of seqd, seq-relay and (with --app) the app
//   seqd      CLI round trip of read commands on a throwaway store (what every app call to the daemon pays)
//   context   what a Pilot is handed on every model request, per client kind (scripts/harness-bytes.mjs)
//   routines  one automation scheduler pass at 10/100/1000 automations (crates/core/examples/scheduler_bench.rs)
//   relay     friend and teammate link: seq-relay join time and ping-pong round trip on loopback
//   app       (--app <exe>, macOS) first frame (cold/warm), 2,000-row chat open, idle RSS/CPU, optional --ui-frames
//   agents    the agent loop on the fake CLI: wall and model calls per task (scripts/bench-agents.mjs, arm B)
//   turn      (--real) one real CLI turn: context tokens, cache hit, first event (scripts/bench-turn.mjs)
//   peer      (--heavy) device to device over iroh loopback (crates/seq-peer/tests/iroh_bench.rs)
// Usage: node scripts/bench/nova.mjs [--seqd P] [--relay P] [--app P] [--only a,b] [--real] [--heavy] [--ui-frames]
//          [--out DIR] [--check docs/bench/nova-baseline.json] [--write-baseline FILE] [--append-ledger FILE]
// --check exits 1 when a metric is worse than the baseline by more than its tolerance.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "..");
const TARGET = process.env.CARGO_TARGET_DIR ?? path.join(ROOT, "target");

/** Nearest-rank percentile of numbers (docs/BENCH.md's rule); null for none. */
export function pct(values, p) {
  const v = values.filter(Number.isFinite).sort((a, b) => a - b);
  return v.length ? v[Math.max(0, Math.ceil((p / 100) * v.length) - 1)] : null;
}
const r1 = (x) => (x == null ? null : Math.round(x * 10) / 10);

/** Tolerance per metric unit, [relative, absolute]: timings are noisy, bytes and tokens are not. The absolute part keeps a
 * 0.01% idle CPU or a 1.2 ms round trip from failing on one tick of noise. */
export const TOLERANCE = { ms: [0.3, 2], bytes: [0.05, 0], tokens: [0.05, 0], mb: [0.15, 2], pct: [0.1, 1], kbps: [0.3, 0], per_s: [0.3, 2], calls: [0, 0] };

/** Absolute ceilings (owner, Nov 28: "background idle and ram effects are super minimal"), judged whatever the baseline
 * says when `--budgets` is passed. Idle is the app tree at rest on an onboarded profile with fake CLIs, 60 s per state
 * (lean-mac.sh states). Wakeups are the tree's context switches a second: top's idle-wakeup counter read 0 for the app at
 * rest (Nov 28, macOS arm64, 5.0 to 5.8 switches a second shown and hidden, 0.03% CPU), so it cannot fail. The threads
 * growth (`--bench-ui`, NOVA_BENCH_MEM) is reported and gets a ceiling once it has been measured. */
export const BUDGETS = {
  "app.idle_rss.median": { max: 70, unit: "mb" },
  "app.idle_cpu": { max: 0.5, unit: "pct" },
  "app.shown_wakeups": { max: 15, unit: "per_s" },
  "app.hidden_cpu": { max: 0.2, unit: "pct" },
  "app.hidden_wakeups": { max: 15, unit: "per_s" },
};

/** Metrics over their absolute budget; a metric that did not run is not judged. */
export function overBudget(report, budgets = BUDGETS) {
  const out = [];
  for (const [k, b] of Object.entries(budgets)) {
    const v = report.metrics?.[k]?.value;
    if (v != null && Number.isFinite(v) && v > b.max) out.push({ metric: k, now: v, budget: b.max, unit: b.unit });
  }
  return out;
}

/** Units that are time or load bound, so a busy machine moves them; bytes, tokens and calls do not. */
export const TIMED = new Set(["ms", "mb", "pct", "kbps", "per_s"]);
/** A machine whose 1-minute load is above half its cores cannot judge a timing (other lanes' builds double it). */
export const busy = (load1, cores) => load1 > cores / 2;

/** Metrics worse than the baseline beyond tolerance. Lower is better unless `higher`. A metric missing on either side
 * is not compared (it shows as skipped in the report); with `judgeTimed` false, timed metrics are not compared. */
export function regressions(base, now, judgeTimed = true) {
  const out = [];
  for (const [k, b] of Object.entries(base.metrics ?? {})) {
    const n = now.metrics?.[k];
    if (b?.value == null || n?.value == null || b.info || (!judgeTimed && TIMED.has(b.unit))) continue;
    const [tol, abs] = TOLERANCE[b.unit] ?? [0.2, 0];
    const worse = b.higher ? n.value < b.value * (1 - tol) - abs : n.value > b.value * (1 + tol) + abs;
    if (worse) out.push({ metric: k, base: b.value, now: n.value, unit: b.unit, tolerance: tol });
  }
  return out;
}

function run(cmd, args, opts = {}) {
  const t = process.hrtime.bigint();
  const r = spawnSync(cmd, args, { encoding: "utf8", maxBuffer: 64 << 20, windowsHide: true, ...opts });
  return { ...r, ms: Number(process.hrtime.bigint() - t) / 1e6 };
}
function must(r, what) {
  if (r.status !== 0) throw new Error(`${what} exited ${r.status}: ${(r.stderr || r.stdout || "").slice(-400)}`);
  return r.stdout;
}

const SECTIONS = {
  size(o, m) {
    for (const [name, p] of [["seqd", o.seqd], ["seq_relay", o.relay], ["app", o.app]]) {
      if (p && fs.existsSync(p)) m(`size.${name}`, fs.statSync(p).size, "bytes");
    }
  },
  seqd(o, m) {
    const home = fs.mkdtempSync(path.join(os.tmpdir(), "nova-bench-"));
    const env = { HOME: home, PATH: process.env.PATH, SEQUENCE_DATA: path.join(home, "data"), SEQUENCE_DB: path.join(home, "s.db") };
    try {
      must(run(o.seqd, ["accounts", "list"], { env }), "seqd accounts list"); // creates the store once
      for (const args of [["accounts", "list"], ["members", "list"], ["workspaces", "list"], ["--version"]]) {
        const ms = [];
        for (let i = 0; i < 30; i++) ms.push(run(o.seqd, args, { env }).ms);
        m(`seqd.${args.join("_").replace(/-/g, "")}.p50`, r1(pct(ms, 50)), "ms");
        m(`seqd.${args.join("_").replace(/-/g, "")}.p95`, r1(pct(ms, 95)), "ms");
      }
    } finally {
      fs.rmSync(home, { recursive: true, force: true });
    }
  },
  context(o, m) {
    const out = path.join(os.tmpdir(), `nova-bench-ctx-${process.pid}.json`);
    must(run(process.execPath, [path.join(ROOT, "scripts", "harness-bytes.mjs"), "--seqd", o.seqd, "--out", out], { cwd: ROOT }), "harness-bytes");
    const t = JSON.parse(fs.readFileSync(out, "utf8"));
    fs.rmSync(out, { force: true });
    for (const [kind, k] of Object.entries(t.kinds)) {
      m(`context.${kind}.tools`, k.tools, "calls");
      m(`context.${kind}.claude_tokens`, k.est_tokens.claude, "tokens");
      m(`context.${kind}.codex_first_tokens`, k.est_tokens.codex_first, "tokens");
    }
  },
  routines(o, m) {
    const r = must(run("cargo", ["run", "-q", "--release", "-p", "sequence-core", "--example", "scheduler_bench"], { cwd: ROOT }), "scheduler_bench");
    for (const line of r.trim().split("\n")) {
      const j = JSON.parse(line);
      m(`routines.n${j.automations}.claim_pass`, r1(j.claim_pass_ms), "ms");
      m(`routines.n${j.automations}.steady_pass`, r1(j.steady_pass_ms), "ms");
    }
  },
  async relay(o, m) {
    const relay = spawn(o.relay, ["--listen", "127.0.0.1:0"], { stdio: ["ignore", "ignore", "pipe"], windowsHide: true });
    try {
      const url = await new Promise((res, rej) => {
        let err = "";
        relay.stderr.on("data", (d) => {
          err += d;
          const hit = /listening on (ws:\/\/\S+)\r?\n/.exec(err);
          if (hit) res(hit[1]);
        });
        relay.on("exit", (c) => rej(new Error(`seq-relay exited ${c}: ${err}`)));
      });
      const { relayRoundTrips } = await import("./nova-relay.mjs");
      const r = await relayRoundTrips(url, 200);
      m("relay.join", r1(r.join_ms), "ms");
      m("relay.rtt.p50", r1(pct(r.rtt, 50)), "ms");
      m("relay.rtt.p95", r1(pct(r.rtt, 95)), "ms");
    } finally {
      relay.kill();
    }
  },
  app(o, m) {
    if (!o.app) return "pass --app <release exe>";
    if (process.platform !== "darwin") return "lean-mac.sh is macOS only (Windows: scripts/bench/lean.ps1)";
    const sh = path.join(ROOT, "scripts", "bench", "lean-mac.sh");
    const s = must(run("bash", [sh, o.app, "startup", "5"]), "lean-mac startup");
    const cold = /cold ([\d.]+)/.exec(s);
    const st = /median ([\d.]+)\s+min ([\d.]+)\s+max ([\d.]+)/.exec(s);
    if (cold) m("app.first_frame.cold", Number(cold[1]), "ms");
    if (st) m("app.first_frame.median", Number(st[1]), "ms");
    const c = must(run("bash", [sh, o.app, "chat", "2000", "5"]), "lean-mac chat");
    const cm = /median ([\d.]+)/.exec(c);
    if (cm) m("app.chat_open_2000.median", Number(cm[1]), "ms");
    const i = must(run("bash", [sh, o.app, "idle", "30", "5"]), "lean-mac idle");
    const rss = /median RSS ([\d.]+) MB/.exec(i);
    const cpu = /idle CPU: ([\d.]+)%/.exec(i);
    if (rss) m("app.idle_rss.median", Number(rss[1]), "mb");
    if (cpu) m("app.idle_cpu", Number(cpu[1]), "pct");
    const st2 = must(run("bash", [sh, o.app, "states", "60"], { timeout: 600000 }), "lean-mac states");
    for (const [state, key] of [["shown", "shown"], ["hidden", "hidden"]]) {
      const hit = new RegExp(`state ${state}: cpu ([\\d.]+)% of one core, idle wakeups [\\d.]+/s, context switches ([\\d.]+)/s`).exec(st2);
      if (hit) {
        m(`app.${key}_cpu`, Number(hit[1]), "pct");
        m(`app.${key}_wakeups`, Number(hit[2]), "per_s");
      }
    }
    if (o.uiFrames) {
      const w = fs.mkdtempSync(path.join(os.tmpdir(), "nova-ui-frames-"));
      try {
        fs.mkdirSync(path.join(w, "profile", "data"), { recursive: true });
        fs.mkdirSync(path.join(w, "profile", "crash"), { recursive: true });
        fs.mkdirSync(path.join(w, "home"), { recursive: true });
        fs.writeFileSync(path.join(w, "profile", "data", "ui-settings.json"), '{"onboarded":true}');
        const env = {
          HOME: path.join(w, "home"),
          PATH: "/usr/bin:/bin",
          SEQUENCE_DEBUG_PROFILE: path.join(w, "profile"),
          SEQUENCE_DATA: path.join(w, "profile", "data"),
          NOVA_CRASH_DIR: path.join(w, "profile", "crash"),
        };
        const r = run(o.app, ["--bench-ui"], { env, timeout: 120000 });
        const out = `${r.stdout || ""}\n${r.stderr || ""}`;
        const pick = (step) => {
          const hit = new RegExp(`PERF ${step} .*p50_ms=([\\d.]+)`).exec(out);
          return hit ? Number(hit[1]) : null;
        };
        const nav = [pick("go_home"), pick("go_dm"), pick("compact_on"), pick("compact_off")].filter((v) => v != null);
        if (nav.length) m("app.sidebar_frame.p50", r1(pct(nav, 50)), "ms");
        const theme = pick("theme_dark_again");
        if (theme != null) m("app.theme_frame.p50", theme, "ms");
        const settings = [pick("go_settings"), pick("go_settings_appearance"), pick("go_settings_providers"), pick("go_settings_agents"), pick("go_settings_tools")].filter((v) => v != null);
        if (settings.length) m("app.settings_frame.p50", r1(pct(settings, 50)), "ms");
        const switches = [pick("go_long_session"), pick("switch_thread_short"), pick("switch_thread_long_2nd")].filter((v) => v != null);
        if (switches.length) m("app.thread_switch_frame.p50", r1(pct(switches, 50)), "ms");
        // Twenty long threads opened then left: what stays in memory once they close.
        const mr = run(o.app, ["--bench-ui"], { env: { ...env, NOVA_BENCH_MEM: "1", NOVA_BENCH_ONLY: "mem_" }, timeout: 240000 });
        const mem = (step) => {
          const hit = new RegExp(`MEM ${step} rss_mb=([\\d.]+)`).exec(mr.stdout || "");
          return hit ? Number(hit[1]) : null;
        };
        const [base, opened, closed] = [mem("mem_base"), mem("mem_opened"), mem("mem_closed")];
        if (base != null && opened != null) m("app.threads_open_growth", r1(opened - base), "mb");
        if (base != null && closed != null) m("app.threads_closed_growth", r1(closed - base), "mb");
      } finally {
        fs.rmSync(w, { recursive: true, force: true });
      }
    }
  },
  agents(o, m) {
    const out = path.join(os.tmpdir(), `nova-bench-agents-${process.pid}.csv`);
    must(run(process.execPath, [path.join(ROOT, "scripts", "bench-agents.mjs"), "--arms", "B", "--repeats", "3", "--seqd", o.seqd, "--out", out, "--timeout", "120"], { cwd: ROOT }), "bench-agents");
    const [head, ...rows] = fs.readFileSync(out, "utf8").trim().split("\n").map((l) => l.split(","));
    for (const f of [out, out.replace(/\.csv$/, ".summary.md")]) fs.rmSync(f, { force: true });
    fs.rmSync(out.replace(/\.csv$/, "-runs"), { recursive: true, force: true });
    const col = (n) => rows.map((r) => Number(r[head.indexOf(n)]));
    // The fake CLI answers at once and solves nothing, so this is Nova's own loop cost per task (seqd brief: spawn,
    // harness, store, usage read), not a model's; pass rate needs --real (scripts/bench-agents.mjs).
    m("agents.loop_wall.p50", r1(pct(col("wall_ms"), 50)), "ms");
    m("agents.loop_wall.p95", r1(pct(col("wall_ms"), 95)), "ms");
    m("agents.loop_calls.p50", pct(col("calls"), 50), "calls");
  },
  turn(o, m) {
    if (!o.real) return "pass --real (spends a few real tokens per CLI)";
    const out = path.join(os.tmpdir(), `nova-bench-turn-${process.pid}.csv`);
    run(process.execPath, [path.join(ROOT, "scripts", "bench-turn.mjs"), "--agents", "claude,codex", "--repeats", "3", "--out", out], { cwd: ROOT });
    if (!fs.existsSync(out)) return "bench-turn wrote no CSV";
    const [head, ...rows] = fs.readFileSync(out, "utf8").trim().split("\n").map((l) => l.split(","));
    const get = (r, n) => r[head.indexOf(n)];
    for (const key of new Set(rows.map((r) => `${get(r, "agent")}.${get(r, "config")}`))) {
      const ok = rows.filter((r) => `${get(r, "agent")}.${get(r, "config")}` === key && !get(r, "error"));
      if (!ok.length) continue;
      const k = key.replace(/[^a-z0-9.]+/gi, "_");
      m(`turn.${k}.context_tokens`, pct(ok.map((r) => Number(get(r, "context_tokens"))), 50), "tokens");
      m(`turn.${k}.first_event.p50`, r1(pct(ok.map((r) => Number(get(r, "first_event_ms"))), 50)), "ms");
      m(`turn.${k}.wall.p50`, r1(pct(ok.map((r) => Number(get(r, "wall_ms"))), 50)), "ms");
    }
  },
  peer(o, m) {
    if (!o.heavy) return "pass --heavy (a cargo test build of seq-peer with iroh)";
    const r = must(run("cargo", ["test", "-q", "-p", "seq-peer", "--features", "iroh", "--test", "iroh_bench", "--", "--nocapture", "--test-threads=1"], { cwd: ROOT }), "iroh_bench");
    const lat = /p50 ([\d.]+) ms, p95 ([\d.]+) ms/.exec(r);
    const thr = /= (\d+) KB\/s/.exec(r);
    if (lat) (m("peer.iroh.event.p50", Number(lat[1]), "ms"), m("peer.iroh.event.p95", Number(lat[2]), "ms"));
    if (thr) m("peer.iroh.stream_kbps", Number(thr[1]), "kbps", true);
  },
};

/** Builds one v3 JSONL ledger row from a nova-bench report (used by --append-ledger docs/perf/ledger.jsonl). */
export function ledgerRow(report, meta = {}) {
  const val = (k) => report.metrics?.[k]?.value ?? null;
  return {
    v: 3,
    date: report.at,
    commit: report.commit,
    branch: meta.branch ?? null,
    os: `${os.platform()} ${os.release()}`,
    host: report.host,
    cpus: report.cores,
    ram_gb: Math.round(os.totalmem() / 1024 ** 3),
    exe_kind: "native-gpui-release",
    exe_bytes: val("size.app"),
    seqd_bytes: val("size.seqd"),
    start_cold_ms: val("app.first_frame.cold"),
    start_warm_median_ms: val("app.first_frame.median"),
    chat_rows: val("app.chat_open_2000.median") != null ? 2000 : null,
    chat_open_ms: val("app.chat_open_2000.median"),
    idle_rss_mb: val("app.idle_rss.median"),
    idle_cpu_pct: val("app.idle_cpu"),
    sidebar_frame_p50_ms: val("app.sidebar_frame.p50"),
    theme_frame_p50_ms: val("app.theme_frame.p50"),
    settings_frame_p50_ms: val("app.settings_frame.p50"),
    thread_switch_frame_p50_ms: val("app.thread_switch_frame.p50"),
    notes: meta.notes ?? [],
  };
}

export async function main(argv) {
  const o = { seqd: path.join(TARGET, "release", "seqd"), relay: path.join(TARGET, "release", "seq-relay"), out: path.join(os.homedir(), "dev", "bench-reports") };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (["--real", "--heavy", "--ui-frames", "--budgets"].includes(a)) o[a.slice(2).replace(/-(\w)/g, (_, c) => c.toUpperCase())] = true;
    else if (a.startsWith("--")) o[a.slice(2).replace(/-(\w)/g, (_, c) => c.toUpperCase())] = argv[++i];
  }
  const only = o.only ? o.only.split(",") : Object.keys(SECTIONS);
  const load = () => Math.round(os.loadavg()[0] * 100) / 100;
  const report = { at: new Date().toISOString(), cores: os.cpus().length, load1_start: load(), commit: o.commit || run("git", ["rev-parse", "--short", "HEAD"], { cwd: ROOT }).stdout.trim(), host: `${os.platform()} ${os.arch()} ${os.cpus()[0]?.model ?? ""}`.trim(), metrics: {}, skipped: {} };
  for (const name of only) {
    // `turn.*` reads the vendor CLI under the person's own config (their skills and connectors load), so it is reported
    // as information and never compared.
    const m = (k, value, unit, higher = false) =>
      (report.metrics[k] = { value, unit, ...(higher ? { higher } : {}), ...(name === "turn" ? { info: true } : {}) });
    process.stderr.write(`nova-bench: ${name}\n`);
    try {
      const why = await SECTIONS[name](o, m);
      if (why) report.skipped[name] = why;
    } catch (e) {
      report.skipped[name] = `error: ${String(e.message ?? e).slice(0, 300)}`;
    }
  }
  report.load1_end = load();
  const busyRun = busy(Math.max(report.load1_start, report.load1_end), report.cores);
  fs.mkdirSync(o.out, { recursive: true });
  const stem = path.join(o.out, `nova-${report.at.replace(/[:.]/g, "-")}`);
  fs.writeFileSync(`${stem}.json`, JSON.stringify(report, null, 2) + "\n");
  const rows = Object.entries(report.metrics).map(([k, v]) => `| ${k} | ${v.value ?? "n/a"} | ${v.unit} |`);
  const skips = Object.entries(report.skipped).map(([k, v]) => `- ${k}: ${v}`);
  let bad = [];
  if (o.check) {
    bad = regressions(JSON.parse(fs.readFileSync(o.check, "utf8")), report, !busyRun);
    report.regressions = bad;
  }
  const over = o.budgets ? overBudget(report) : [];
  if (o.budgets) report.over_budget = over;
  const md = `# nova-bench ${report.at}\n\nCommit ${report.commit}, ${report.host}, ${report.cores} cores, load ${report.load1_start} to ${report.load1_end}${busyRun ? " (BUSY: timings are not judged against the baseline)" : ""}.\n\n| Metric | Value | Unit |\n|---|---|---|\n${rows.join("\n")}\n\n${skips.length ? `Skipped:\n${skips.join("\n")}\n\n` : ""}${o.check ? `Regressions against ${o.check}: ${bad.length ? bad.map((b) => `${b.metric} ${b.base} -> ${b.now} ${b.unit}`).join("; ") : "none"}\n` : ""}${o.budgets ? `Over budget: ${over.length ? over.map((b) => `${b.metric} ${b.now} > ${b.budget} ${b.unit}`).join("; ") : "none"}\n` : ""}`;
  fs.writeFileSync(`${stem}.md`, md);
  if (o.writeBaseline) {
    // Merge: the sections that ran replace their metrics, the rest of the baseline stays.
    const old = fs.existsSync(o.writeBaseline) ? JSON.parse(fs.readFileSync(o.writeBaseline, "utf8")) : { metrics: {} };
    const kept = Object.fromEntries(Object.entries(old.metrics).filter(([k]) => !only.includes(k.split(".")[0])));
    const merged = { ...report, regressions: undefined, skipped: undefined, metrics: { ...kept, ...report.metrics } };
    fs.writeFileSync(o.writeBaseline, JSON.stringify(merged, null, 2) + "\n");
  }
  if (o.appendLedger) {
    const branch = o.branch ?? (run("git", ["rev-parse", "--abbrev-ref", "HEAD"], { cwd: ROOT }).stdout.trim() || null);
    const notes = o.note ? [o.note] : [];
    fs.mkdirSync(path.dirname(path.resolve(o.appendLedger)), { recursive: true });
    fs.appendFileSync(o.appendLedger, JSON.stringify(ledgerRow(report, { branch, notes })) + "\n");
  }
  process.stdout.write(md + `\nReport: ${stem}.md\n`);
  return bad.length || over.length ? 1 : 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href) {
  main(process.argv.slice(2)).then((c) => process.exit(c), (e) => (console.error(e.stack ?? e), process.exit(2)));
}
