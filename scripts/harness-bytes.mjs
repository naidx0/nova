#!/usr/bin/env node
// What Nova adds to every model request, per client kind: the `seq` server's tool list and MCP instructions (from a
// real `seqd mcp`, as the agent CLI receives them) and the `<sequence>` preamble a turn starts with (from the core
// builders, through `cargo run -p seq-mcp --example preamble_bytes`). Prints one JSON table; tokens are bytes / 4.
//
// Usage: node scripts/harness-bytes.mjs [--seqd PATH] [--out FILE]
//   Without --seqd it builds the debug seqd first (`cargo build -p sequence-daemon`, honouring CARGO_TARGET_DIR).
//
// `seqd mcp` reaches its host over the harness socket. This script is that host: it answers `caps` the way the app
// (a browser, computer use) or the daemon (`seqd brief`: neither) would, and refuses every other op, so a measurement
// can never start an agent.
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import net from "node:net";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { randomBytes } from "node:crypto";
import { targetDir } from "./sidecar-lib.mjs";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");

/** Every kind states `read_only: false`: the daemon fails closed (`SocketHarness::caps`), so a host that leaves it out
 * measures a read-only run, which lists no thread writes and no browser. A tool listed by both servers is an error.
 * The client kinds Nova runs: the app's lead in a 1:1 chat, a side thread at the depth cap, an AI teammate's own
 * turn, and `seqd brief` (the daemon's harness: no browser, no screen). App runs model real defaults: browser is ON by
 * default (`crates/seq-shell/src/browser/mod.rs`) and computer use is OFF by default (`ToolSwitches`); `lead_tools_on`
 * / `child_tools_on` are the same runs with computer use switched on too. `preamble` names the kind whose turn preamble
 * applies (the switch changes no preamble). */
export const KINDS = [
  { kind: "lead", run: "lead-run", depth: 0, caps: { browser: true, computer: false, teammate: false, read_only: false } },
  { kind: "child_max_depth", run: "child-run", depth: 2, caps: { browser: true, computer: false, teammate: false, read_only: false } },
  { kind: "teammate", run: "mate-run", depth: 0, caps: { browser: true, computer: false, teammate: true, read_only: false } },
  { kind: "seqd_brief", run: "brief-run", depth: 0, caps: { browser: false, computer: false, teammate: false, read_only: false } },
  { kind: "lead_tools_on", preamble: "lead", run: "lead-on-run", depth: 0, caps: { browser: true, computer: true, teammate: false, read_only: false } },
  { kind: "child_tools_on", preamble: "child_max_depth", run: "child-on-run", depth: 2, caps: { browser: true, computer: true, teammate: false, read_only: false } },
];

export const bytes = (s) => Buffer.byteLength(s ?? "", "utf8");
export const tokens = (b) => Math.ceil(b / 4);

/** A harness host on Nova's IPC (`crates/core/src/ipc.rs`): a Unix socket at `path`, or on Windows a 127.0.0.1 port
 * with `path` holding "port token" and the token as each connection's first line. `answer(request)` is the reply. */
export async function serveHost(path, answer) {
  const win = process.platform === "win32";
  const token = randomBytes(16).toString("hex");
  const seen = [];
  const server = net.createServer((sock) => {
    let buf = "";
    let authed = !win;
    sock.setEncoding("utf8");
    sock.on("data", (d) => {
      buf += d;
      let i;
      while ((i = buf.indexOf("\n")) >= 0) {
        const line = buf.slice(0, i);
        buf = buf.slice(i + 1);
        if (!authed) {
          if (line.trim() !== token) return sock.destroy();
          authed = true;
          continue;
        }
        let req;
        try {
          req = JSON.parse(line);
        } catch {
          return sock.end(JSON.stringify({ error: { Failed: "bad json" } }) + "\n");
        }
        seen.push(req);
        sock.end(JSON.stringify(answer(req)) + "\n");
      }
    });
    sock.on("error", () => {});
  });
  await new Promise((ok, no) => {
    server.once("error", no);
    if (win) server.listen(0, "127.0.0.1", ok);
    else server.listen(path, ok);
  });
  if (win) writeFileSync(path, `${server.address().port} ${token}`);
  return { seen, token, close: () => new Promise((ok) => server.close(() => ok())) };
}

/** The host's answer: `caps` for a known run, a refusal for anything else (never an agent). */
export function hostAnswer(kinds) {
  return (req) => {
    const k = kinds.find((x) => x.run === req?.caller?.run_id);
    if (req.op === "caps" && k) return { ok: k.caps };
    return { error: { Failed: `harness-bytes host does not serve ${req.op}` } };
  };
}

/** Speak MCP over stdio to `argv` (a harness server): initialize, then tools/list. Returns { instructions, tools }. */
export async function listServer(argv, { timeoutMs = 20_000, env = process.env } = {}) {
  const p = spawn(argv[0], argv.slice(1), { stdio: ["pipe", "pipe", "pipe"], windowsHide: true, env });
  let out = "";
  let err = "";
  const waiting = new Map();
  p.stdout.setEncoding("utf8");
  p.stderr.setEncoding("utf8");
  p.stderr.on("data", (d) => (err += d));
  p.stdout.on("data", (d) => {
    out += d;
    let i;
    while ((i = out.indexOf("\n")) >= 0) {
      const line = out.slice(0, i).trim();
      out = out.slice(i + 1);
      if (!line) continue;
      let m;
      try {
        m = JSON.parse(line);
      } catch {
        continue;
      }
      const w = waiting.get(m.id);
      if (w) {
        waiting.delete(m.id);
        w(m);
      }
    }
  });
  const exited = new Promise((ok) => p.on("close", (code) => ok(code)));
  // Keep a permanent error listener on p.stdin: if the child exits before or mid-write, EPIPE/EOF becomes the
  // pending rpc's rejection instead of crashing the process with an unhandled stream error.
  const stdinErr = new Promise((ok) => p.stdin.on("error", (e) => ok(e)));
  let n = 0;
  const rpc = (method, params) => {
    const id = ++n;
    let timer;
    const reply = new Promise((ok, no) => {
      waiting.set(id, (m) => {
        clearTimeout(timer);
        ok(m);
      });
      timer = setTimeout(() => no(new Error(`${method}: no reply in ${timeoutMs} ms (stderr: ${err.trim()})`)), timeoutMs);
      stdinErr.then((e) => {
        clearTimeout(timer);
        no(new Error(`${method}: stdin ${e.code ?? e.message} (stderr: ${err.trim()})`));
      });
      exited.then((code) => {
        clearTimeout(timer);
        no(new Error(`${method}: server exited ${code} (stderr: ${err.trim()})`));
      });
    });
    p.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, ...(params ? { params } : {}) }) + "\n");
    return reply;
  };
  try {
    const init = await rpc("initialize", {
      protocolVersion: "2025-06-18",
      capabilities: {},
      clientInfo: { name: "harness-bytes", version: "0.1" },
    });
    if (init.error) throw new Error(`initialize: ${JSON.stringify(init.error)}`);
    p.stdin.write(JSON.stringify({ jsonrpc: "2.0", method: "notifications/initialized" }) + "\n");
    const tools = [];
    let cursor;
    do {
      const r = await rpc("tools/list", cursor ? { cursor } : {});
      if (r.error) throw new Error(`tools/list: ${JSON.stringify(r.error)}`);
      tools.push(...r.result.tools);
      cursor = r.result.nextCursor;
    } while (cursor);
    return { instructions: init.result.instructions ?? "", tools };
  } finally {
    p.stdin.end();
    p.kill();
  }
}

/** One kind's row: what its tool list and instructions weigh, and the preamble per vendor turn. */
export function row(listed, preamble) {
  const names = listed.tools.map((t) => t.name);
  const twice = names.filter((n, i) => names.indexOf(n) !== i);
  if (twice.length) throw new Error(`tools listed twice: ${[...new Set(twice)].join(", ")}`);
  const per_tool = Object.fromEntries(listed.tools.map((t) => [t.name, bytes(JSON.stringify(t))]));
  const tools_bytes = bytes(JSON.stringify(listed.tools));
  const instructions_bytes = bytes(listed.instructions);
  const pre = preamble ?? {};
  const total = (turn) => tools_bytes + instructions_bytes + (pre[turn] ?? 0);
  return {
    tools: listed.tools.length,
    tool_names: listed.tools.map((t) => t.name).sort(),
    tools_bytes,
    instructions_bytes,
    preamble_bytes: pre,
    total_bytes: { claude: total("claude_first"), codex_first: total("codex_first"), codex_next: total("codex_next") },
    est_tokens: { claude: tokens(total("claude_first")), codex_first: tokens(total("codex_first")), codex_next: tokens(total("codex_next")) },
    per_tool,
  };
}

function sh(cmd, args) {
  return execFileSync(cmd, args, { cwd: root, encoding: "utf8", windowsHide: true, stdio: ["ignore", "pipe", "inherit"] });
}

async function main(argv) {
  let seqd = null;
  let outFile = null;
  let commit = null;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--seqd") seqd = argv[++i];
    else if (argv[i] === "--out") outFile = argv[++i];
    // The commit the sources are, when they are not a git checkout (an export of a base commit).
    else if (argv[i] === "--commit") commit = argv[++i];
  }
  if (!seqd) {
    sh("cargo", ["build", "-p", "sequence-daemon"]);
    seqd = join(targetDir(root), "debug", process.platform === "win32" ? "seqd.exe" : "seqd");
  }
  const preamble = JSON.parse(sh("cargo", ["run", "-q", "-p", "seq-mcp", "--example", "preamble_bytes"]).trim().split("\n").pop());
  const dir = mkdtempSync(join(tmpdir(), "harness-bytes-"));
  const sock = join(dir, "h.sock");
  const host = await serveHost(sock, hostAnswer(KINDS));
  const kinds = {};
  try {
    for (const k of KINDS) {
      // An app run acts in a thread, so it is given that thread's tools: in `seq` itself since ticket 1053, else by a
      // second server, `sequence` (`seqd mcp thread`), whose tools and instructions are counted here too.
      const inThread = k.kind !== "seqd_brief";
      const threadEnv = inThread ? { SEQUENCE_THREAD_ID: "1", SEQUENCE_PILOT_ID: "claude", SEQUENCE_DB: join(dir, "thread.db") } : {};
      const env = { ...process.env, SEQUENCE_DATA: join(dir, "data"), ...threadEnv };
      const listed = await listServer([seqd, "mcp", "--socket", sock, "--run", k.run, "--depth", String(k.depth)], { env });
      let servers = 1;
      if (inThread && !listed.tools.some((t) => t.name === "thread_post")) {
        const sequence = await listServer([seqd, "mcp", "thread"], { env });
        listed.tools.push(...sequence.tools);
        listed.instructions += sequence.instructions;
        servers = 2;
      }
      kinds[k.kind] = { depth: k.depth, host_caps: k.caps, mcp_servers: servers, ...row(listed, preamble[k.preamble ?? k.kind]) };
    }
  } finally {
    await host.close();
    rmSync(dir, { recursive: true, force: true });
  }
  let head = commit ?? "";
  if (!head) {
    try {
      head = sh("git", ["rev-parse", "--short", "HEAD"]).trim();
    } catch {}
  }
  const table = { commit: head, measured: "bytes as UTF-8; est_tokens = ceil(bytes / 4); total = tools/list + instructions + preamble", kinds };
  const text = JSON.stringify(table, null, 2) + "\n";
  if (outFile) writeFileSync(outFile, text);
  process.stdout.write(text);
  return 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  main(process.argv.slice(2)).then(
    (c) => process.exit(c),
    (e) => {
      console.error(e.stack ?? e);
      process.exit(1);
    },
  );
}
