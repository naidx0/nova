import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

test("fake MCP ignores a late answer once the asking tool has finished", () => {
  const server = fileURLToPath(new URL("../tests/fixtures/fake-mcp/server.mjs", import.meta.url));
  const input = [
    { id: 2, method: "tools/call", params: { name: "ask" } },
    { id: 7, result: { action: "decline" } },
    { id: 3, method: "unknown" },
  ].map((message) => JSON.stringify({ jsonrpc: "2.0", ...message })).join("\n") + "\n";
  const run = spawnSync(process.execPath, [server, "--ask-id", "7"], { input, encoding: "utf8", windowsHide: true });
  assert.equal(run.status, 0, run.stderr);
  const messages = run.stdout.trim().split("\n").map((line) => JSON.parse(line));
  assert.deepEqual(messages.map((m) => m.id), [7, 2, 3]);
  assert.equal(messages[0].method, "elicitation/create");
  assert.equal(messages[1].result.content[0].text, "asked without an id");
  assert.equal(messages[2].error.code, -32601);
});
