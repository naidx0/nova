// Time the bridge the way the desktop app drives it: one authenticated WebSocket, the fake agent CLIs, a throwaway
// profile. Prints one JSON report.
// node crates/seq-bridge/bench/rpc-bench.mjs [--bin target/release/seq-bridge] [--provider claude|codex|acp] [--iters 40]
//   [--out report.json]
// --provider: the fake CLI the turns run on (claude: stream-json, codex: app-server, acp: Antigravity over ACP).
import { makeWorld } from "../../../.claude/skills/verify-nova/verify-nova.mjs";
import { spawn, execFileSync } from "node:child_process";
import { createRequire } from "node:module";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { createInterface } from "node:readline";
import { appendFileSync, existsSync, mkdtempSync, realpathSync, readFileSync, rmSync, writeFileSync, mkdirSync } from "node:fs";
import { loadavg, tmpdir } from "node:os";
import { delimiter, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs } from "node:util";

const { values: o } = parseArgs({
  options: {
    bin: { type: "string", default: "target/release/seq-bridge" },
    iters: { type: "string", default: "40" },
    provider: { type: "string", default: "claude" },
    // Follow-up turns in the last thread: its session is open, so they time a turn without the agent's start.
    warm: { type: "string", default: "6" },
    threads: { type: "string", default: "12" },
    files: { type: "string", default: "400" },
    // The streamed answer (Claude only): this many pieces, this many ms apart. The driver sends what arrives within
    // 50 ms as one text event (claude.rs TEXT_EVERY), so a 0 ms stream lands as one event.
    deltas: { type: "string", default: "300" },
    pace: { type: "string", default: "5" },
    // Usage rows over the last 90 days, written to the profile's usage.db before the usage calls are timed.
    history: { type: "string", default: "0" },
    usage: { type: "string", default: "0" },
    out: { type: "string" },
    // Diagnosis only (it adds a launch to every agent start): CLI launches and every event, stamped, in this file.
    trace: { type: "string" },
  },
});
const ITERS = +o.iters;
const WebSocket = createRequire(new URL("../../../desktop/package.json", import.meta.url))("ws");
const now = () => Number(process.hrtime.bigint()) / 1e6;
const stats = (xs) => {
  const s = [...xs].sort((a, b) => a - b);
  const q = (p) => s[Math.min(s.length - 1, Math.floor(p * s.length))];
  return { n: s.length, p50: +q(0.5).toFixed(2), p95: +q(0.95).toFixed(2), min: +s[0].toFixed(2) };
};

const world = realpathSync(mkdtempSync(join(tmpdir(), "nova-bench-")));
// A run that throws leaves nothing behind: the bridge and what it started are stopped, then the throwaway world goes.
let bridge;
process.on("uncaughtException", (e) => {
  console.error(e);
  if (bridge?.exitCode === null) {
    if (process.platform === "win32") {
      try {
        execFileSync("taskkill", ["/pid", String(bridge.pid), "/t", "/f"], { stdio: "ignore", windowsHide: true });
      } catch {}
    } else bridge.kill();
  }
  rmSync(world, { recursive: true, force: true, maxRetries: 10 });
  process.exit(1);
});
const project = join(world, "Studio");
const env = makeWorld({ world, evidence: join(world, "proof") }, { env: [] }, fileURLToPath(import.meta.url));
// The real git, as a person's machine has it: status, diffs and branches run it.
const gitDir = dirname(execFileSync(process.platform === "win32" ? "where" : "which", ["git"]).toString().split(/\r?\n/)[0].trim());
env.PATH = [env.PATH, gitDir].join(delimiter);
const trace = (line) => o.trace && appendFileSync(o.trace, `${Date.now()} ${line}\n`);
if (o.trace && process.platform === "win32")
  for (const name of ["claude", "codex", "agy"]) {
    const shim = join(world, "bin", `${name}.cmd`);
    const [head, run] = readFileSync(shim, "utf8").split("\r\n");
    const py = run.match(/^"([^"]+)"/)[1];
    const log = `import sys,time;open(sys.argv[1],'a').write('%d launch ${name} %s\\n'%(time.time()*1000,' '.join(sys.argv[2:])))`;
    writeFileSync(shim, [head, `"${py}" -c "${log}" "${resolve(o.trace)}" %*`, run, ""].join("\r\n"));
  }
// A repository the size of a small app: files to list and search, some of them changed.
const git = (...a) => execFileSync("git", a, { cwd: project, stdio: "ignore" });
git("init", "-q");
for (let i = 0; i < +o.files; i++) {
  const dir = join(project, "src", `m${i % 20}`);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, `file${i}.ts`), `export const v${i} = ${i};\n`.repeat(20));
}
git("add", "--", "src");
git("-c", "user.name=bench", "-c", "user.email=bench@example.invalid", "commit", "-qm", "seed");
for (let i = 0; i < 30; i++) writeFileSync(join(project, "src", `m${i % 20}`, `file${i}.ts`), `export const changed${i} = true;\n`);

const PROVIDER = { claude: "claude", codex: "codex", acp: "antigravity" }[o.provider];
if (!PROVIDER) throw new Error(`--provider claude|codex|acp, not ${o.provider}`);
const report = { bin: o.bin, provider: o.provider, rpc: {}, turn: {} };
const t0 = now();
const child = spawn(resolve(o.bin), [], { env, windowsHide: true });
bridge = child;
const exited = once(child, "exit");
if (o.trace)
  createInterface({ input: child.stderr }).on("line", (l) => {
    const m = l.match(/^\[perf\] (\d+) (.*)$/);
    if (m) appendFileSync(o.trace, `${m[1]} probe ${m[2]}\n`);
  });
const nonce = randomBytes(32).toString("hex");
const lines = createInterface({ input: child.stdout });
child.stdin.write(nonce + "\n");
const [port] = await once(lines, "line");
report.spawn_to_port_ms = +(now() - t0).toFixed(1);
const socket = new WebSocket("ws://127.0.0.1:" + port, { headers: { Authorization: "Bearer " + nonce } });
await once(socket, "open");
let serial = 0;
const pending = new Map();
const listeners = new Set();
socket.on("message", (bytes) => {
  const at = now();
  const m = JSON.parse(bytes);
  if (m.method === "event") trace(`event ${m.params.topic} ${JSON.stringify(m.params.payload).slice(0, 120)}`);
  if (m.method === "event") for (const l of listeners) l(m.params, at);
  else {
    const p = pending.get(m.id);
    pending.delete(m.id);
    if (m.error) p.reject(new Error(m.error.message));
    else p.resolve(m.result);
  }
});
const call = (method, params = {}) =>
  new Promise((resolve, reject) => {
    const id = ++serial;
    trace(`call ${method}`);
    pending.set(id, { resolve, reject: (err) => reject(new Error(`${method}: ${err.message}`)) });
    socket.send(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
  });
const timed = async (method, params) => {
  const a = now();
  await call(method, params);
  return now() - a;
};

// Boot: the engine starts once the socket is open; the first call waits for it.
report.first_home_ms = +(await timed("home")).toFixed(1);
report.boot_total_ms = +(now() - t0).toFixed(1);
await call("project", { path: project, name: "Studio" });
await call("settings.save", { patch: { added: [PROVIDER] } });
const firstModels = await timed("models");
let models = await call("models");
// An ACP agent names its models when a session is opened (`session/new`): ask once, as the picker does.
if (!models.providers.find((p) => p.id === PROVIDER)?.models?.length) {
  const a = now();
  await call("models_refresh", { force: true });
  report.models_refresh_ms = +(now() - a).toFixed(1);
  models = await call("models");
}
const offered = models.providers.find((p) => p.id === PROVIDER);
if (!offered?.models?.length)
  throw new Error(`no ${PROVIDER} models; offered: ${models.providers.map((p) => p.id).join(", ")}`);
const model = offered.models[0];
report.first_models_ms = +firstModels.toFixed(1);
report.first_access_ms = +(await timed("access", { model: model.id })).toFixed(1);

// One turn: send to the first event, the first text delta and the turn's end.
async function turn(text, thread) {
  const seen = { types: new Set() };
  const a = now();
  let tid = null;
  const early = [];
  const done = new Promise((resolveDone) => {
    const l = (params, at) => {
      if (params.topic !== "thread://event") return;
      const ev = params.payload.event;
      if (tid === null) return early.push([params, at]);
      if (String(params.payload.thread_id) !== String(tid)) return;
      seen.types.add(ev.type);
      seen.first ??= at;
      if (ev.type === "text" || ev.type === "text_delta" || ev.type === "delta") {
        seen.firstText ??= at;
        seen.lastText = at;
        seen.texts = (seen.texts ?? 0) + 1;
      }
      if (ev.type === "done" || ev.type === "turn_end" || ev.type === "result" || ev.type === "finished") {
        listeners.delete(l);
        seen.end = at;
        resolveDone();
      }
    };
    listeners.add(l);
    seen.l = l;
  });
  tid = await call("send", {
    project,
    provider: PROVIDER,
    model: model.id,
    effort: model.recommended || model.efforts?.[0] || "",
    text,
    ...(thread ? { thread_id: String(thread) } : {}),
  });
  seen.ack = now();
  for (const [params, at] of early) seen.l(params, at);
  await Promise.race([done, delay(60000).then(() => { throw new Error("turn timed out: " + [...seen.types]); })]);
  return { tid, a, ...seen, types: [...seen.types] };
}
const sends = [], firsts = [], texts = [], ends = [];
let lastTid;
for (let i = 0; i < +o.threads; i++) {
  const r = await turn(`Write a short answer number ${i}`);
  lastTid = r.tid;
  sends.push(r.ack - r.a);
  firsts.push(r.first - r.a);
  if (r.firstText) texts.push(r.firstText - r.a);
  ends.push(r.end - r.a);
  report.turn.types ??= r.types;
}
report.turn.send_ack_ms = stats(sends);
report.turn.send_to_first_event_ms = stats(firsts);
if (texts.length) report.turn.send_to_first_text_ms = stats(texts);
report.turn.send_to_end_ms = stats(ends);
// Warm: the same thread again, its agent session already open.
{
  // The first event of a follow-up is the thread's own; the first text is the agent's.
  const texts = [], ends = [];
  for (let i = 0; i < +o.warm; i++) {
    const r = await turn(`Write a short follow-up number ${i}`, lastTid);
    if (r.firstText) texts.push(r.firstText - r.a);
    ends.push(r.end - r.a);
  }
  if (ends.length) report.warm = { ...(texts.length ? { send_to_first_text_ms: stats(texts) } : {}), send_to_end_ms: stats(ends) };
}

// Delta fan-out: one long streamed answer of small pieces (the fake Claude's STREAM prompt).
if (o.provider === "claude") {
  const r = await turn(`STREAM ${o.deltas} ${o.pace}`);
  const span = (r.lastText ?? r.end) - (r.firstText ?? r.first);
  report.fanout = {
    deltas_sent: +o.deltas,
    deltas_received: r.texts ?? 0,
    first_to_last_ms: +span.toFixed(1),
    events_per_sec: Math.round(((r.texts ?? 0) / span) * 1000),
    send_to_end_ms: +(r.end - r.a).toFixed(1),
  };
}

if (+o.usage) {
  const { DatabaseSync } = await import("node:sqlite");
  const file = join(world, "data", "usage.db");
  for (let i = 0; i < 100 && !existsSync(file); i++) await delay(50);
  const db = new DatabaseSync(file);
  // A CLI account: its rows count in the usage set (a fresh profile has none).
  const account = await call("accounts_add", { provider: "claude", label: "Bench", kind: "cli" });
  const ids = [["claude", account.id]];
  const ins = db.prepare(
    "INSERT INTO usage_events(provider,account_id,session_id,project,model,ts,day,input,output,cache_write,cache_read,reasoning,cost_usd,cost_source,dedupe_key) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
  );
  const end = Date.now();
  db.exec("BEGIN");
  for (let i = 0; i < +o.usage; i++) {
    const [provider, id] = ids[i % ids.length];
    const ts = end - Math.floor((i / +o.usage) * 90 * 86400000);
    ins.run(provider, id, `s${i % 400}`, project, i % 3 ? "claude-sonnet-4-5" : "claude-opus-4-1", ts, new Date(ts).toISOString().slice(0, 10), 1200, 300, 50, 9000, 0, 0.0123, "log", `bench-${i}`);
  }
  db.exec("COMMIT");
  db.close();
  report.usage_rows = +o.usage;
}
// Warm round trips of the hot calls, one at a time.
if (+o.history) {
  const count = +o.history;
  for (const vendor of ["claude", "codex"]) {
    const dir = vendor === "claude" ? join(env.HOME, ".claude", "projects", "studio")
      : join(env.HOME, ".codex", "sessions", "2026", "12", "09");
    mkdirSync(dir, {recursive:true});
    const text = readFileSync(resolve("tests/fixtures/sessions/bring-" + vendor + ".jsonl"), "utf8")
      .replace('"FOLDER"', JSON.stringify(project));
    for (let i = 0; i < count; i++) {
      const id = String(i).padStart(8,"0") + "-5566-7788-9900-aabbccddeeff";
      writeFileSync(join(dir, (vendor === "claude" ? "" : "rollout-") + id + ".jsonl"),
        text.replace(/[ab]1223344-5566-7788-9900-aabbccddeeff/, id));
    }
  }
  const first = [], older = [], load = loadavg();
  for (let i = 0; i < ITERS; i++) {
    const start = now();
    const page = await call("history.list", {});
    first.push(now()-start);
    const seen = page.items.flatMap(item => [item.key, item.key.split(":")[0] + ":" + item.file]);
    const next = now();
    const rest = await call("history.list", {seen});
    older.push(now()-next);
    if (page.items.length !== 2*Math.min(count,200) || rest.items.length !== 2*Math.min(Math.max(0,count-200),200))
      throw Error("Unexpected history page size");
  }
  report.history = { per_provider: count, load, first: stats(first), older: stats(older) };
}

const hot = {
  home: {},
  detail: { thread: String(lastTid) },
  usage: {},
  changes: { project },
  files: { project },
  search: { query: "file1", commands: ["Settings"], project },
  models: {},
  access: { model: model.id },
  settings: {},
  thread: { thread: String(lastTid) },
  prs: {},
};
for (const [method, params] of Object.entries(hot)) {
  const xs = [];
  for (let i = 0; i < ITERS; i++) xs.push(await timed(method, params));
  report.rpc[method] = stats(xs);
}
// What the Usage view shows, to compare builds: the 90 days hold every row the bench wrote.
{
  const { summary } = await call("usage");
  report.usage_d90 = { tokens: summary.d90.tokens, usd: summary.d90.usd, unpriced_rows: summary.d90.unpriced_rows };
}
// The same calls at once: what the app asks for when a window opens.
{
  const xs = [];
  for (let r = 0; r < 10; r++) {
    const a = now();
    await Promise.all(Object.entries(hot).map(([m, p]) => call(m, p)));
    xs.push(now() - a);
  }
  report.window_open_burst_ms = stats(xs);
}
{
  // The bridge runs 16 calls at once and answers any more as busy (Admission in crates/seq-bridge/src/main.rs), so a
  // burst keeps 16 in flight, as many as it admits.
  const burst = (n, fn) => Promise.all(Array.from({ length: 16 }, async () => { while (n-- > 0) await fn(); }));
  const N = 400;
  const a = now();
  await burst(N, () => call("thread", { thread: String(lastTid) }));
  report.thread_burst_ops_per_sec = Math.round((N / (now() - a)) * 1000);
  const b = now();
  await burst(100, () => call("home"));
  report.home_burst_ops_per_sec = Math.round((100 / (now() - b)) * 1000);
}

socket.terminate();
child.stdin.end();
const watchdog = setTimeout(() => child.kill(), 5000);
await exited;
clearTimeout(watchdog);
rmSync(world, { recursive: true, force: true, maxRetries: 5 });
const text = JSON.stringify(report, null, 2);
if (o.out) writeFileSync(o.out, text);
console.log(text);
