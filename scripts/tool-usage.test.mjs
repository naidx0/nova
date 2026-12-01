import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { usage, report } from "./tool-usage.mjs";

// A store of its own: thread 1 is a chat (no project), thread 2 a coding thread, thread 3 has no log.
function specimen() {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "tool-usage-"));
  const db = new DatabaseSync(path.join(dir, "sequence.db"));
  db.exec("CREATE TABLE threads(id INTEGER PRIMARY KEY, agent TEXT, project TEXT)");
  db.exec("INSERT INTO threads VALUES (1, 'claude', NULL), (2, 'claude', '/repo'), (3, 'codex', '')");
  db.close();
  fs.mkdirSync(path.join(dir, "runlogs"));
  const line = (o) => JSON.stringify(o) + "\n";
  fs.writeFileSync(path.join(dir, "runlogs", "1.jsonl"),
    line({ seq: 1, kind: "user", provider: "claude", text: "hi" }) +
    line({ seq: 2, kind: "tool_call", provider: "claude", name: "mcp__seq__memory" }) +
    line({ seq: 3, kind: "tool_call", provider: "claude", name: "mcp__seq__memory" }) +
    "not json\n");
  fs.writeFileSync(path.join(dir, "runlogs", "2.jsonl"),
    line({ seq: 1, kind: "tool_call", provider: "claude", name: "Bash" }) +
    line({ seq: 2, kind: "tool_result", provider: "claude", name: "Bash" }));
  fs.writeFileSync(path.join(dir, "runlogs", "9.jsonl"), line({ seq: 1, kind: "tool_call", provider: "claude", name: "Read" }));
  return dir;
}

test("tool calls are counted per kind of thread and agent; results, bad lines and unknown threads are skipped", () => {
  const u = usage(specimen());
  assert.deepEqual(u, {
    chat: { claude: { mcp__seq__memory: { calls: 2, threads: 1 } } },
    code: { claude: { Bash: { calls: 1, threads: 1 } } },
  });
  assert.match(report(u), /chat threads, claude:\n  mcp__seq__memory +2 calls in 1 threads/);
});

test("an empty store reports that there is nothing to count", () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "tool-usage-"));
  const db = new DatabaseSync(path.join(dir, "sequence.db"));
  db.exec("CREATE TABLE threads(id INTEGER PRIMARY KEY, agent TEXT, project TEXT)");
  db.close();
  assert.equal(report(usage(dir)), "no tool calls in the run logs");
});
