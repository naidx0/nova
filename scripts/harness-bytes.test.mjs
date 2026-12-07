// Run: node --test scripts/harness-bytes.test.mjs
// harness-bytes.mjs measures what an agent CLI receives from the `seq` server. These tests prove the instrument on a
// fake MCP server and a fake host client (no cargo, no seqd): the bytes it reports are the bytes sent, a server that
// fails is an error and never a zero, and the host answers only `caps` for a run it knows.
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync, readFileSync } from "node:fs";
import net from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { KINDS, bytes, tokens, serveHost, hostAnswer, listServer, row } from "./harness-bytes.mjs";

const dir = mkdtempSync(join(tmpdir(), "harness-bytes-test-"));
test.after(() => rmSync(dir, { recursive: true, force: true }));

// A stdio MCP server in a few lines: initialize answers `instructions`, tools/list answers `tools` (or an error).
function fakeServer(name, { instructions, tools, failList = false }) {
  const f = join(dir, `${name}.mjs`);
  writeFileSync(
    f,
    `import readline from "node:readline";
const rl = readline.createInterface({ input: process.stdin });
const say = (o) => process.stdout.write(JSON.stringify(o) + "\\n");
rl.on("line", (l) => {
  const m = JSON.parse(l);
  if (m.method === "initialize") say({ jsonrpc: "2.0", id: m.id, result: { protocolVersion: "2025-06-18", capabilities: {}, serverInfo: { name: "fake", version: "0" }, instructions: ${JSON.stringify(instructions)} } });
  else if (m.method === "tools/list") say(${failList} ? { jsonrpc: "2.0", id: m.id, error: { code: -32603, message: "boom" } } : { jsonrpc: "2.0", id: m.id, result: { tools: ${JSON.stringify(tools)} } });
});
`,
  );
  return [process.execPath, f];
}

async function ask(path, token, req) {
  const win = process.platform === "win32";
  const [port] = win ? readFileSync(path, "utf8").split(" ") : [];
  return await new Promise((ok, no) => {
    const s = win ? net.connect(Number(port), "127.0.0.1") : net.connect(path);
    let got = "";
    s.setEncoding("utf8");
    s.on("data", (d) => (got += d));
    s.on("close", () => ok(got.trim() ? JSON.parse(got) : null));
    s.on("error", no);
    s.write((win ? `${token}\n` : "") + JSON.stringify(req) + "\n");
  });
}

test("bytes are UTF-8 bytes and tokens round up", () => {
  assert.equal(bytes("abc"), 3);
  assert.equal(bytes("é"), 2);
  assert.equal(tokens(0), 0);
  assert.equal(tokens(1), 1);
  assert.equal(tokens(8), 2);
  assert.equal(tokens(9), 3);
});

test("the kinds are the four Nova runs and the two with the tools switched on, each with its own run id", () => {
  assert.deepEqual(
    KINDS.map((k) => k.kind),
    ["lead", "child_max_depth", "teammate", "seqd_brief", "lead_tools_on", "child_tools_on"],
  );
  assert.equal(new Set(KINDS.map((k) => k.run)).size, KINDS.length);
  // Real app defaults: browser is ON by default (crates/seq-shell/src/browser/mod.rs), computer is OFF by default;
  // seqd_brief has neither; only *_tools_on has computer enabled; only a teammate's run is a teammate's.
  assert.deepEqual(KINDS.filter((k) => k.caps.browser).map((k) => k.kind), ["lead", "child_max_depth", "teammate", "lead_tools_on", "child_tools_on"]);
  assert.deepEqual(KINDS.filter((k) => k.caps.computer).map((k) => k.kind), ["lead_tools_on", "child_tools_on"]);
  assert.deepEqual(KINDS.filter((k) => k.caps.teammate).map((k) => k.kind), ["teammate"]);
  // A switched-on kind reads the preamble of the run it is (the switch changes no preamble); the others their own.
  assert.deepEqual(KINDS.map((k) => k.preamble ?? k.kind), ["lead", "child_max_depth", "teammate", "seqd_brief", "lead", "child_max_depth"]);
});

// `SocketHarness::caps` (crates/seq-mcp/src/socket.rs) fails closed: a reply that never says `read_only: false` is a
// read-only run, and a read-only run lists neither the thread's writes nor the browser. A host that forgot it measured
// a list no app run has (b84f675b vs 1bd4791a read as +16% when it was -18%).
test("every kind states read_only false in its caps, and the host sends it", async () => {
  for (const k of KINDS) assert.equal(k.caps.read_only, false, `${k.kind} must state read_only: false`);
  const answer = hostAnswer(KINDS);
  for (const k of KINDS) assert.deepEqual(answer({ op: "caps", caller: { run_id: k.run, depth: k.depth } }), { ok: k.caps });
});

test("negative control: a tool name listed twice is an error, never double-counted bytes", () => {
  const t = { name: "a", description: "x", inputSchema: { type: "object" } };
  assert.throws(() => row({ tools: [t, t], instructions: "" }, {}), /listed twice: a/);
  assert.equal(row({ tools: [t, { ...t, name: "b" }], instructions: "" }, {}).tools, 2);
});

test("harness-bytes builds seqd via cargo without referencing deleted sidecar.mjs", () => {
  const src = readFileSync(new URL("./harness-bytes.mjs", import.meta.url), "utf8");
  assert.doesNotMatch(src, /sidecar\.mjs/);
  assert.match(src, /cargo.*build.*sequence-daemon|["']build["'],\s*["']-p["'],\s*["']sequence-daemon["']/);
});

test("listServer reports exactly what the server sent", async () => {
  const tools = [
    { name: "a", description: "first", inputSchema: { type: "object" } },
    { name: "b", description: "second é", inputSchema: { type: "object", properties: { x: { type: "string" } } } },
  ];
  const listed = await listServer(fakeServer("ok", { instructions: "Use a.", tools }));
  assert.deepEqual(listed.tools, tools);
  assert.equal(listed.instructions, "Use a.");
  const r = row(listed, { claude_first: 10, claude_next: 10, codex_first: 30, codex_next: 5 });
  assert.equal(r.tools, 2);
  assert.deepEqual(r.tool_names, ["a", "b"]);
  assert.equal(r.tools_bytes, Buffer.byteLength(JSON.stringify(tools)));
  assert.equal(r.instructions_bytes, 6);
  assert.equal(r.total_bytes.claude, r.tools_bytes + 6 + 10);
  assert.equal(r.total_bytes.codex_first, r.tools_bytes + 6 + 30);
  assert.equal(r.total_bytes.codex_next, r.tools_bytes + 6 + 5);
  assert.equal(r.est_tokens.claude, Math.ceil(r.total_bytes.claude / 4));
  assert.equal(r.per_tool.b, Buffer.byteLength(JSON.stringify(tools[1])));
});

test("negative control: a server that fails tools/list is an error, never an empty list", async () => {
  await assert.rejects(listServer(fakeServer("fail", { instructions: "", tools: [], failList: true })), /tools\/list/);
});

test("negative control: a server that exits is an error", async () => {
  await assert.rejects(listServer([process.execPath, "-e", "process.exit(3)"], { timeoutMs: 5_000 }), /exited|no reply|stdin/);
});

test("negative control: a server that exits mid-write (EPIPE on stdin) rejects instead of crashing", async () => {
  // Answer initialize and a first tools/list with a 2 MiB cursor, flush stdout, and exit at once. The second
  // tools/list writes that 2 MiB cursor to p.stdin (far larger than the OS pipe buffer), forcing EPIPE.
  const f = join(dir, "epipe.mjs");
  writeFileSync(
    f,
    `import readline from "node:readline";
const rl = readline.createInterface({ input: process.stdin });
const say = (o, cb) => process.stdout.write(JSON.stringify(o) + "\\n", cb);
rl.on("line", (l) => {
  const m = JSON.parse(l);
  if (m.method === "initialize") {
    say({ jsonrpc: "2.0", id: m.id, result: { protocolVersion: "2025-06-18", capabilities: {}, serverInfo: { name: "epipe", version: "0" }, instructions: "" } });
  } else if (m.method === "tools/list") {
    rl.close();
    process.stdin.destroy();
    say({ jsonrpc: "2.0", id: m.id, result: { tools: [], nextCursor: "x".repeat(2 * 1024 * 1024) } }, () => process.exit(0));
  }
});
`,
  );
  await assert.rejects(listServer([process.execPath, f], { timeoutMs: 5_000 }), /tools\/list: (stdin|server exited)/);
});

test("the host answers caps for a known run and refuses anything else", async () => {
  const sock = join(dir, "h.sock");
  const host = await serveHost(sock, hostAnswer(KINDS));
  try {
    const caps = await ask(sock, host.token, { op: "caps", caller: { run_id: "brief-run", depth: 0 } });
    assert.deepEqual(caps, { ok: { browser: false, computer: false, teammate: false, read_only: false } });
    const mate = await ask(sock, host.token, { op: "caps", caller: { run_id: "mate-run", depth: 0 } });
    assert.equal(mate.ok.teammate, true);
    const other = await ask(sock, host.token, { op: "delegate", caller: { run_id: "lead-run", depth: 0 } });
    assert.match(other.error.Failed, /does not serve delegate/);
    const stranger = await ask(sock, host.token, { op: "caps", caller: { run_id: "nobody", depth: 0 } });
    assert.ok(stranger.error, "an unknown run gets no caps");
    if (process.platform === "win32") {
      // The IPC token is checked like seqd's own listener: a wrong one gets no answer at all.
      assert.equal(await ask(sock, "wrong", { op: "caps", caller: { run_id: "lead-run", depth: 0 } }), null);
    }
    assert.equal(host.seen.filter((r) => r.op === "caps").length, 3);
  } finally {
    await host.close();
  }
});
