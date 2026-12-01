import test from "node:test";
import assert from "node:assert/strict";
import { parseClaude, parseCodex, summarize, row, COLUMNS } from "./bench-turn.mjs";

const stamps = (n, step = 100) => Array.from({ length: n }, (_, i) => 1000 + step * (i + 1));
const claudeOk = [
  JSON.stringify({ type: "system", subtype: "init" }),
  JSON.stringify({ type: "stream_event", event: { type: "message_start" } }),
  JSON.stringify({ type: "stream_event", event: { type: "content_block_delta" } }),
  JSON.stringify({ type: "result", usage: { input_tokens: 5, cache_read_input_tokens: 800, cache_creation_input_tokens: 195, output_tokens: 4 } }),
];

test("claude: context is input + cached + written, first event is the first delta", () => {
  const r = parseClaude(claudeOk, stamps(4), 1000);
  assert.equal(r.context_tokens, 1000);
  assert.equal(r.cache_hit, 0.8);
  assert.equal(r.first_event_ms, 300);
  assert.equal(r.error, "");
});

test("claude: an api error row has an error and no numbers, never zeros", () => {
  const bad = [JSON.stringify({ type: "result", terminal_reason: "api_error", result: "Failed to authenticate", usage: { input_tokens: 0, cache_read_input_tokens: 0, cache_creation_input_tokens: 0, output_tokens: 0 } })];
  const r = parseClaude(bad, stamps(1), 1000);
  assert.match(r.error, /authenticate/);
  assert.equal(r.context_tokens, undefined);
  assert.equal(r.input, undefined);
});

test("codex: input includes the cached part and is split out; first event is the agent message", () => {
  const lines = [
    JSON.stringify({ type: "turn.started" }),
    JSON.stringify({ type: "item.completed", item: { type: "agent_message", text: "OK" } }),
    JSON.stringify({ type: "turn.completed", usage: { input_tokens: 22425, cached_input_tokens: 10880, cache_write_input_tokens: 0, output_tokens: 5 } }),
  ];
  const r = parseCodex(lines, stamps(3), 1000);
  assert.equal(r.context_tokens, 22425);
  assert.equal(r.input, 11545);
  assert.equal(r.first_event_ms, 200);
});

test("a run with no usage line is an error, not a zero-token run", () => {
  assert.equal(parseCodex(["not json"], stamps(1), 0).error, "no usage in the output");
});

test("the summary takes the cache hit from repeat 2 on and marks a config with no good run", () => {
  const mk = (o) => row({ agent: "claude", config: "default", ...o });
  const csv = [COLUMNS.join(","),
    mk({ repeat: 1, context_tokens: 1000, cache_hit: 0, first_event_ms: 500, wall_ms: 900, output: 4 }),
    mk({ repeat: 2, context_tokens: 1000, cache_hit: 0.9, first_event_ms: 400, wall_ms: 800, output: 4 }),
    row({ agent: "codex", config: "default", repeat: 1, error: "no usage" })].join("\n");
  const s = summarize(csv);
  assert.match(s, /claude\/default \| 2\/2 \| 1000 \| 90% \|/);
  assert.match(s, /codex\/default \| 0\/1 \(no usage\)/);
});
