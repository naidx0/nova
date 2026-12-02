// A fake Gmail MCP stdio server for the Gmail import tests and verify-nova (never a real mailbox). It answers the tools
// the import calls, in the shapes read from the Gmail server's tool descriptions: list_labels, search_threads and
// get_thread, each marked read only, plus send_message (not read only), which the import must never call.
// Usage: node gmail.mjs [--mails FILE] [--many N] [--record FILE]
//   --mails F   the mailbox: a JSON array of { id, labels, from, subject, days_ago, body } (default: the sample below)
//   --many N    add N more threads labelled "Bulk" (the cap check)
//   --record F  append one JSON line per request to F: {"method", "tool", "arguments"} (what reached the server)
// Search understands `label:<name>`, `newer_than:<n>d` and free words (in the sender, subject or body), all of them
// together. A thread is one message.
import { appendFileSync, readFileSync } from "node:fs";
import { createInterface } from "node:readline";

const argv = process.argv.slice(2);
const opt = (k, d) => { const i = argv.indexOf(k); return i >= 0 ? argv[i + 1] : d; };
const record = opt("--record", "");
const note = (m) => { if (record) appendFileSync(record, JSON.stringify({ method: m.method, tool: m.params?.name, arguments: m.params?.arguments }) + "\n"); };

const SAMPLE = [
  { id: "t-101", labels: ["INBOX", "Clients"], from: "Rosa Vint <rosa@harbor-labs.example>", subject: "Launch date for the spring site", days_ago: 1, body: "We moved the launch to April 14. The pricing page ships first, the blog a week later." },
  { id: "t-102", labels: ["INBOX", "Clients"], from: "Rosa Vint <rosa@harbor-labs.example>", subject: "Invoices go to finance now", days_ago: 3, body: "From May, send invoices to finance@harbor-labs.example, not to me." },
  { id: "t-103", labels: ["INBOX", "Clients"], from: "Teo Marsh <teo@northwind.example>", subject: "Staging access", days_ago: 6, body: "Staging is at staging.northwind.example. Deploys go out on Tuesdays after the checklist is green." },
  { id: "t-104", labels: ["INBOX", "Receipts"], from: "Billing <billing@cloudhost.example>", subject: "Your receipt for November", days_ago: 2, body: "Total 48.00 for the Team plan." },
  { id: "t-105", labels: ["INBOX"], from: "Ida Quell <ida@friends.example>", subject: "Dinner on Friday?", days_ago: 12, body: "Are you free on Friday at eight?" },
  { id: "t-106", labels: ["INBOX", "Clients"], from: "Teo Marsh <teo@northwind.example>", subject: "Staging access", days_ago: 20, body: "The staging password rotates monthly; ask in the ops channel." },
];

const mails = opt("--mails", "") ? JSON.parse(readFileSync(opt("--mails", ""), "utf8")) : SAMPLE.slice();
for (let i = 0; i < Number(opt("--many", "0")); i++) {
  mails.push({ id: `bulk-${i}`, labels: ["Bulk"], from: "News <news@bulk.example>", subject: `Bulk letter ${i}`, days_ago: 1, body: `Letter number ${i}.` });
}
const DAY = 86_400_000;
const NOW = Date.now();

const ro = { readOnlyHint: true };
const tools = [
  { name: "list_labels", description: "Lists the mailbox's labels.", inputSchema: { type: "object", properties: {} }, annotations: ro },
  { name: "search_threads", description: "Searches threads with Gmail search syntax.", inputSchema: { type: "object", properties: { query: { type: "string" }, pageSize: { type: "integer" }, pageToken: { type: "string" }, view: { type: "string" } } }, annotations: ro },
  { name: "get_thread", description: "Reads one thread's messages.", inputSchema: { type: "object", properties: { threadId: { type: "string" }, messageFormat: { type: "string" } }, required: ["threadId"] }, annotations: ro },
  { name: "send_message", description: "Sends a message.", inputSchema: { type: "object", properties: { to: { type: "string" }, body: { type: "string" } } } },
];

function matches(m, query) {
  for (const word of (query || "").split(/\s+/).filter(Boolean)) {
    const label = word.match(/^label:(.+)$/i);
    const newer = word.match(/^newer_than:(\d+)d$/i);
    if (label) { if (!m.labels.some((l) => l.toLowerCase() === label[1].toLowerCase())) return false; continue; }
    if (newer) { if (m.days_ago > Number(newer[1])) return false; continue; }
    const hay = `${m.from} ${m.subject} ${m.body}`.toLowerCase();
    if (!hay.includes(word.toLowerCase())) return false;
  }
  return true;
}

function call(name, args = {}) {
  if (name === "list_labels") {
    const names = [...new Set(mails.flatMap((m) => m.labels))].sort();
    return { labels: names.map((n) => ({ id: n.toUpperCase(), name: n })) };
  }
  if (name === "search_threads") {
    const found = mails.filter((m) => matches(m, args.query)).sort((a, b) => a.days_ago - b.days_ago);
    const size = Math.min(Math.max(Number(args.pageSize) || 20, 1), 50);
    const from = Number(args.pageToken || 0);
    const page = found.slice(from, from + size);
    const ids = args.view === "THREAD_VIEW_IDS_ONLY";
    const out = { threads: page.map((m) => (ids ? { id: m.id } : { id: m.id, snippet: m.body.slice(0, 80) })) };
    if (from + size < found.length) out.nextPageToken = String(from + size);
    return out;
  }
  if (name === "get_thread") {
    const m = mails.find((x) => x.id === args.threadId);
    if (!m) throw new Error(`No thread ${args.threadId}`);
    const date = new Date(NOW - m.days_ago * DAY).toISOString();
    return { id: m.id, messages: [{ id: `${m.id}-m1`, sender: m.from, subject: m.subject, date, plainTextBody: m.body, viewUrl: `https://mail.example/#all/${m.id}` }] };
  }
  if (name === "send_message") return { sent: true };
  throw new Error(`Unknown tool ${name}`);
}

const send = (m) => process.stdout.write(JSON.stringify(m) + "\n");
createInterface({ input: process.stdin }).on("line", (line) => {
  let m;
  try { m = JSON.parse(line); } catch { return; }
  if (m.id === undefined) return;
  note(m);
  if (m.method === "initialize") return send({ jsonrpc: "2.0", id: m.id, result: { protocolVersion: "2025-06-18", capabilities: { tools: {} }, serverInfo: { name: "fake-gmail" } } });
  if (m.method === "tools/list") return send({ jsonrpc: "2.0", id: m.id, result: { tools } });
  if (m.method === "tools/call") {
    try {
      const got = call(m.params?.name, m.params?.arguments);
      return send({ jsonrpc: "2.0", id: m.id, result: { content: [{ type: "text", text: JSON.stringify(got) }], structuredContent: got } });
    } catch (e) {
      return send({ jsonrpc: "2.0", id: m.id, result: { content: [{ type: "text", text: String(e.message) }], isError: true } });
    }
  }
  send({ jsonrpc: "2.0", id: m.id, error: { code: -32601, message: `Unknown method ${m.method}` } });
});
