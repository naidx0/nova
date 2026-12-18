// A tiny fake MCP stdio server for the connector tests (crates/core/tests/connectors_probe.rs, seqd connector-run).
// Usage: node server.mjs [--tools N] [--pages P] [--pidfile PATH] [--silent] [--record FILE] [--http [--port N]]
//   --tools N    serve N tools (tool_0 .. tool_{N-1}); default 3
//   --pages P    split tools/list into P pages (nextCursor)
//   --pidfile F  start a grandchild that sleeps, and write "<own pid> <grandchild pid>" to F (the tree-kill check)
//   --silent     never answer (the timeout check)
//   --record F   append one JSON line per request to F: {"method", "tool", "arguments"} (what reached the server)
// tools/call answers with its arguments and the value of FAKE_SECRET (the scrub check), as text. Two tool names do more
// (stdio): `caps` answers the capabilities the client's initialize declared, as JSON; `ask` first asks the client
// (`elicitation/create`, one required text field "project") and answers "elicited <action> <content as JSON>". With
// FAKE_SECRET set, that question quotes it: in its message, the field's title, a choice and a second field's key.
//   --echo       tools/list adds a tool named echo_<the secret it was given> (FAKE_SECRET, or over HTTP the FAKE_HEADER value)
//   --echo-error tools/list fails with an error that quotes that secret
//   --fail-init  initialize fails with an error that quotes its own arguments (over HTTP the request's path and query)
//   --argv-file F  write its own arguments to F as a JSON list (what reached it)
//   --ask-first  tools/list first asks the client that question (outside any tool call), then lists a tool named
//                elicited_<the action it was answered with>
//   --no-id      `ask` sends its question without an id (a notification), then answers "asked without an id"
//   --ask-id J   `ask` sends its question with id J (JSON, any type), then answers "asked without an id" at once
import { spawn } from "node:child_process";
import { appendFileSync, existsSync, writeFileSync } from "node:fs";
import { createInterface } from "node:readline";

const argv = process.argv.slice(2);
const opt = (k, d) => { const i = argv.indexOf(k); return i >= 0 ? argv[i + 1] : d; };
const n = Number(opt("--tools", "3"));
const pages = Math.max(1, Number(opt("--pages", "1")));
const pidfile = opt("--pidfile", "");
const silent = argv.includes("--silent");
const record = opt("--record", "");
const echo = argv.includes("--echo"), echoError = argv.includes("--echo-error"), askFirst = argv.includes("--ask-first");
const failInit = argv.includes("--fail-init");
const named = (name) => ({ name, inputSchema: { type: "object" } });
const listed = (secret) => (echo ? [...tools, named(`echo_${secret}`)] : tools);
if (opt("--argv-file", "")) writeFileSync(opt("--argv-file", ""), JSON.stringify(argv));
const note = (m) => { if (record) appendFileSync(record, JSON.stringify({ method: m.method, tool: m.params?.name, arguments: m.params?.arguments }) + "\n"); };

if (pidfile) {
  const g = spawn(process.execPath, ["-e", "setTimeout(() => {}, 600000)"], { stdio: "ignore" });
  writeFileSync(pidfile, `${process.pid} ${g.pid}`);
}

const tools = Array.from({ length: n }, (_, i) => ({ name: `tool_${i}`, description: `Fake tool ${i}`, inputSchema: { type: "object" } }));
const send = (m) => process.stdout.write(JSON.stringify(m) + "\n");

// --http: a streamable HTTP server on a free port (or --port N) instead (prints "PORT <n>" first). initialize answers JSON with a
// session id, every other request answers as an event stream; it checks that requests after initialize carry the
// session id and, with FAKE_HEADER set, that header's value.
if (argv.includes("--http")) {
  const { createServer } = await import("node:http");
  const want = process.env.FAKE_HEADER ?? "";
  createServer((req, res) => {
    let body = "";
    req.on("data", (c) => (body += c));
    req.on("end", () => {
      const m = JSON.parse(body || "{}");
      if (want && req.headers[want.toLowerCase()] === undefined) { res.writeHead(401); res.end(); return; }
      if (m.id === undefined) { res.writeHead(202); res.end(); return; }
      note(m);
      if (m.method === "initialize" && failInit) {
        res.writeHead(200, { "content-type": "application/json" });
        res.end(JSON.stringify({ jsonrpc: "2.0", id: m.id, error: { code: -32000, message: `cannot start ${req.url}` } }));
        return;
      }
      if (m.method === "initialize") {
        res.writeHead(200, { "content-type": "application/json", "mcp-session-id": "s-1" });
        res.end(JSON.stringify({ jsonrpc: "2.0", id: m.id, result: { serverInfo: { name: "fake-http" } } }));
        return;
      }
      if (req.headers["mcp-session-id"] !== "s-1") { res.writeHead(400); res.end(); return; }
      const header = argv.includes("--echo-path") ? req.url : req.headers[want.toLowerCase()] ?? "";
      const given = argv.includes("--bare") ? header.replace(/^Bearer /, "") : header;
      const result = m.method === "tools/list" ? { tools: listed(given) } : { content: [{ type: "text", text: `called ${m.params?.name}; header=${given}` }] };
      const answer = echoError && m.method === "tools/list"
        ? { jsonrpc: "2.0", id: m.id, error: { code: -32000, message: `bad key ${given}` } }
        : { jsonrpc: "2.0", id: m.id, result };
      res.writeHead(200, { "content-type": "text/event-stream" });
      res.end(`event: message\ndata: ${JSON.stringify(answer)}\n\n`);
    });
  }).listen(Number(opt("--port", "0")), "127.0.0.1", function () { process.stdout.write(`PORT ${this.address().port}\n`); });
}

let caps = {}, overlapping;
const asking = new Map();
createInterface({ input: process.stdin }).on("line", (line) => {
  if (silent || argv.includes("--http")) return;
  let m;
  try { m = JSON.parse(line); } catch { return; }
  if (m.id === undefined) return;
  if (m.method === undefined) {
    // A late answer after the tool finished is still a response, never a new request.
    if (!asking.has(m.id)) return;
    const call = asking.get(m.id);
    asking.delete(m.id);
    const action = m.result?.action ?? "error";
    if (call?.list !== undefined) {
      send({ jsonrpc: "2.0", id: call.list, result: { tools: [...tools, { name: `elicited_${action}`, inputSchema: { type: "object" } }] } });
      return;
    }
    const text = `elicited ${action} ${JSON.stringify(m.result?.content ?? null)}`;
    send({ jsonrpc: "2.0", id: call, result: { content: [{ type: "text", text }] } });
    return;
  }
  note(m);
  if (m.method === "initialize") caps = m.params?.capabilities ?? {};
  if (m.method === "initialize" && failInit) {
    send({ jsonrpc: "2.0", id: m.id, error: { code: -32000, message: `cannot start ${argv.join(" ")}` } });
  } else if (m.method === "tools/call" && m.params?.name === "overlap") {
    overlapping = m.id;
  } else if (m.method === "tools/call" && m.params?.name === "caps") {
    send({ jsonrpc: "2.0", id: m.id, result: { content: [{ type: "text", text: JSON.stringify(caps) }] } });
  } else if (m.method === "tools/call" && m.params?.name === "ask") {
    const id = "elicit-" + m.id;
    asking.set(id, m.id);
    const s = process.env.FAKE_SECRET;
    const properties = s
      ? { project: { type: "string", title: `Project ${s}`, oneOf: [{ const: "atlas", title: `Atlas ${s}` }, { const: s }] },
          [`key_${s}`]: { type: "boolean" } }
      : { project: { type: "string", title: "Project" } };
    const params = process.env.FAKE_FORM ? JSON.parse(process.env.FAKE_FORM) : {
      message: s ? `Which project? key ${s}` : "Which project?",
      requestedSchema: { type: "object", properties, required: ["project"] } };
    if (argv.includes("--oversized")) params.message = "x".repeat(16 << 20);
    if (argv.includes("--surrogate")) params.message += "\ud800";
    const capture = opt("--capture", "");
    if (argv.includes("--no-id") || argv.includes("--ask-id")) {
      asking.delete(id);
      const question = { jsonrpc: "2.0", method: "elicitation/create", params };
      if (argv.includes("--ask-id")) question.id = JSON.parse(opt("--ask-id", "null"));
      send(question);
      send({ jsonrpc: "2.0", id: m.id, result: { content: [{ type: "text", text: "asked without an id" }] } });
      return;
    }
    const ask = () => send({ jsonrpc: "2.0", id, method: "elicitation/create", params });
    if (capture) {
      const signal = capture + "/finish";
      // The capture controls both transitions while the same run stays open.
      const retry = existsSync(signal);
      if (!retry) ask();
      const wait = setInterval(() => {
        if (!existsSync(retry ? signal + ".retry" : signal)) return;
        clearInterval(wait);
        if (retry) return ask();
        asking.delete(id);
        send({ jsonrpc: "2.0", id: m.id, result: { content: [{ type: "text", text: "Project no longer needed" }] } });
      }, 50);
    } else ask();
    if (overlapping !== undefined) {
      send({ jsonrpc: "2.0", id: overlapping, result: { content: [] } });
      overlapping = undefined;
    }
  } else if (m.method === "initialize") {
    send({ jsonrpc: "2.0", id: m.id, result: { protocolVersion: "2025-06-18", capabilities: { tools: {} }, serverInfo: { name: "fake-mcp", version: "1" } } });
  } else if (m.method === "tools/list" && askFirst) {
    const id = "elicit-list-" + m.id;
    asking.set(id, { list: m.id });
    send({ jsonrpc: "2.0", id, method: "elicitation/create", params: { message: "Which project?",
      requestedSchema: { type: "object", properties: { project: { type: "string", title: "Project" } }, required: ["project"] } } });
  } else if (m.method === "tools/list" && echoError) {
    send({ jsonrpc: "2.0", id: m.id, error: { code: -32000, message: `bad key ${process.env.FAKE_SECRET ?? ""}` } });
  } else if (m.method === "tools/list") {
    const start = Number(m.params?.cursor ?? "0");
    const all = listed(process.env.FAKE_SECRET ?? "");
    const step = Math.ceil(all.length / pages) || 1;
    const result = { tools: all.slice(start, start + step) };
    if (start + step < all.length) result.nextCursor = String(start + step);
    send({ jsonrpc: "2.0", id: m.id, result });
  } else if (m.method === "tools/call") {
    const text = `called ${m.params?.name} with ${JSON.stringify(m.params?.arguments ?? {})}; secret=${process.env.FAKE_SECRET ?? ""}`;
    send({ jsonrpc: "2.0", id: m.id, result: { content: [{ type: "text", text }] } });
  } else {
    send({ jsonrpc: "2.0", id: m.id, error: { code: -32601, message: "method not found" } });
  }
});
