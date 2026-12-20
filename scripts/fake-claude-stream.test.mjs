// fake-claude's STREAM mode (the long streaming soak's answer): deltas in order, adding up to the whole text, paced. Python only, no real CLI.
import test from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const FAKE = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "tests", "fixtures", "fake-bins", "fake-claude");

/** One user turn through the fake as the app sends it; resolves with the text events (each with its arrival time), every
 * stdout line, and the elapsed ms. `extra` adds flags (the app's `--include-partial-messages`), `env` the fake's knobs. */
function ask(prompt, extra = [], env = {}) {
  return new Promise((ok, no) => {
    const p = spawn(process.platform === "win32" ? "python" : "python3", [FAKE, "-p", "--input-format", "stream-json", "--output-format", "stream-json", ...extra], { stdio: ["pipe", "pipe", "inherit"], windowsHide: true, env: { ...process.env, CLAUDE_CONFIG_DIR: "", ...env } });
    const t0 = Date.now(), events = [], lines = []; let buf = "", done = false;
    p.on("error", no);
    p.stdout.on("data", (d) => {
      buf += d; const got = buf.split("\n"); buf = got.pop();
      for (const l of got) {
        if (!l.trim()) continue;
        const m = JSON.parse(l);
        lines.push(m);
        if (m.type === "assistant") events.push({ at: Date.now() - t0, id: m.message.id, text: m.message.content.map((c) => c.text ?? "").join("") });
        if (m.type === "result" && !done) { done = true; p.stdin.end(); }
      }
    });
    p.on("close", () => ok({ events, lines, ms: Date.now() - t0 }));
    p.stdin.write(JSON.stringify({ type: "user", message: { content: [{ type: "text", text: prompt }] } }) + "\n");
  });
}

test("STREAM n ms: n small text events in order that add up to one markdown answer with a code block, list and table", async () => {
  const { events } = await ask("STREAM 120 0");
  assert.equal(events.length, 120, "one text event per delta");
  assert.equal(new Set(events.map((e) => e.id)).size, 120, "each delta is its own message id");
  assert.ok(events.every((e) => e.text.length > 0 && e.text.length < 60), "small deltas, never the whole answer in one");
  const all = events.map((e) => e.text).join("");
  const sections = [...all.matchAll(/^## Section (\d+)$/gm)].map((m) => Number(m[1]));
  assert.ok(sections.length >= 2, "several sections");
  assert.deepEqual(sections, sections.map((_, i) => i + 1), "the sections come out in order, none lost or repeated");
  assert.equal((all.match(/^```/gm) ?? []).length % 2, 0, "code fences balance");
  assert.ok(/^```js$/m.test(all) && /^\| key \| value \|$/m.test(all) && /^- first point of 1$/m.test(all), "a code block, a table and a list");
  assert.ok(all.endsWith(`Done. STREAM-END ${sections.length}\n`), "ends on its sentinel with the section count");
  // The same prompt again gives the same text: the soak compares like with like from cycle to cycle.
  assert.equal((await ask("STREAM 120 0")).events.map((e) => e.text).join(""), all);
});

test("STREAM n ms: the deltas are spread over time, ms apart", async () => {
  const { events, ms } = await ask("STREAM 10 40");
  assert.equal(events.length, 10);
  assert.ok(events.at(-1).at - events[0].at >= 9 * 40 * 0.8, `first to last delta ${events.at(-1).at - events[0].at} ms, 9 gaps of 40`);
  assert.ok(ms >= 9 * 40 * 0.8);
  const fast = await ask("STREAM 10 0");
  assert.ok(fast.events.at(-1).at - fast.events[0].at < 9 * 40 * 0.8, "negative control: ms 0 does not wait");
});

test("STREAM n ms UNTIL path: paced only until that file exists, then the same text at once", async () => {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "fake-claude-until-"));
  const release = path.join(dir, "release");
  // The file comes 300 ms in, while 10 deltas 2000 ms apart would take 18 s.
  const timer = setTimeout(() => fs.writeFileSync(release, ""), 300);
  const held = await ask(`STREAM 10 2000 UNTIL ${release}`);
  clearTimeout(timer);
  assert.equal(held.events.length, 10, "every delta still comes");
  assert.ok(held.events.at(-1).at >= 250, `held open until the file: last delta at ${held.events.at(-1).at} ms`);
  assert.ok(held.ms < 5000, `released at once once the file exists: ${held.ms} ms`);
  assert.equal(held.events.map((e) => e.text).join(""), (await ask("STREAM 10 0")).events.map((e) => e.text).join(""), "the same text");
  const partial = await ask(`STREAM 10 2000 UNTIL ${release}`, ["--include-partial-messages"]);
  assert.ok(partial.ms < 5000, `with partial messages too: ${partial.ms} ms`);
  const unreleased = await ask(`STREAM 5 100 UNTIL ${path.join(dir, "never")}`);
  assert.ok(unreleased.ms >= 4 * 100 * 0.8, `negative control: no file, the full pacing: ${unreleased.ms} ms`);
  fs.rmSync(dir, { recursive: true, force: true });
});

test("a prompt that only mentions STREAM, and a plain one, still get the one echoing reply", async () => {
  for (const p of ["please STREAM 5 0 for me", "hello"]) {
    const { events } = await ask(p);
    assert.equal(events.length, 1, p);
    assert.ok(events[0].text.includes(`got: ${p}`), p);
  }
});

test("--include-partial-messages: a reply streams as one message's text deltas, then its whole block once, as the real CLI does", async () => {
  const { lines, events } = await ask("STREAM 30 0", ["--include-partial-messages"]);
  const partial = lines.filter((m) => m.type === "stream_event").map((m) => m.event);
  assert.deepEqual(partial.filter((e) => e.type === "message_start").length, 1, "one message");
  const deltas = partial.filter((e) => e.type === "content_block_delta" && e.delta.type === "text_delta").map((e) => e.delta.text);
  assert.equal(deltas.length, 30, "one delta per piece");
  assert.equal(events.length, 1, "the whole block comes once");
  assert.equal(deltas.join(""), events[0].text, "the deltas add up to the whole block");
  // The real CLI's order (one real turn, checked): the whole block comes after its last delta and before its stop, and
  // message_delta before message_stop.
  const at = (pred) => lines.findIndex(pred);
  const last = lines.findLastIndex((m) => m.type === "stream_event" && m.event.delta?.type === "text_delta");
  assert.ok(last < at((m) => m.type === "assistant") && at((m) => m.type === "assistant") < at((m) => m.event?.type === "content_block_stop"), "the whole block comes between its last delta and its stop");
  assert.ok(at((m) => m.event?.type === "message_delta") < at((m) => m.event?.type === "message_stop"));
  // Among the deltas, as the real CLI sends them: a rate_limit_event and a system status line.
  const first = lines.findIndex((m) => m.event?.delta?.type === "text_delta");
  for (const kind of ["rate_limit_event", "system"]) {
    const k = lines.findIndex((m, i) => i > first && m.type === kind);
    assert.ok(k > first && k < last, `a ${kind} line mid-text`);
  }
  const plain = await ask("hello", ["--include-partial-messages"]);
  const said = plain.lines.filter((m) => m.type === "stream_event" && m.event.type === "content_block_delta").map((m) => m.event.delta.text).join("");
  assert.ok(said.includes("got: hello") && said === plain.events[0].text, "every reply streams, the echo too");
  const without = await ask("STREAM 30 0");
  assert.ok(!without.lines.some((m) => m.type === "stream_event"), "negative control: no partial lines unless asked");
});

test("--include-partial-messages: a thinking block first and a tool call whose input streams with no gap, when asked", async () => {
  const { lines } = await ask("hello", ["--include-partial-messages"], { FAKE_PARTIAL_THINK: "1", FAKE_PARTIAL_TOOL_MS: "200" });
  const blocks = lines.filter((m) => m.event?.type === "content_block_start").map((m) => [m.event.index, m.event.content_block.type]);
  assert.deepEqual(blocks, [[0, "thinking"], [1, "text"], [2, "tool_use"]], "thinking, then text, then the tool call, one message");
  const kinds = lines.filter((m) => m.event?.type === "content_block_delta").map((m) => m.event.delta.type);
  assert.ok(kinds.includes("thinking_delta") && kinds.includes("signature_delta"), "the thought streams and is signed");
  assert.ok(lines.some((m) => m.type === "system" && m.subtype === "thinking_tokens"));
  const input = kinds.filter((k) => k === "input_json_delta").length;
  assert.ok(input > 1000, `the tool call's input streams densely for its time: ${input} lines`);
  const whole = (type) => lines.findIndex((m) => m.type === "assistant" && m.message.content[0].type === type);
  const stop = (ix) => lines.findIndex((m) => m.event?.type === "content_block_stop" && m.event.index === ix);
  assert.ok(whole("thinking") < stop(0) && whole("text") < stop(1) && whole("tool_use") < stop(2), "each whole block before its stop");
  assert.ok(lines.findIndex((m) => m.type === "user") > lines.findIndex((m) => m.event?.type === "message_stop"), "the tool's result after the message");
  const plain = await ask("hello", ["--include-partial-messages"]);
  assert.ok(!plain.lines.some((m) => ["thinking", "tool_use"].includes(m.event?.content_block?.type)), "negative control: neither unless asked");
});

test("fakes answering at once each leave one whole line per spawn and per prompt", async () => {
  const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "fake-claude-logs-")));
  const spawnLog = path.join(dir, "spawn.jsonl"), promptLog = path.join(dir, "prompts.jsonl");
  const env = { ...process.env, CLAUDE_CONFIG_DIR: "", FAKE_SPAWN_LOG: spawnLog, FAKE_PROMPT_LOG: promptLog };
  const n = 16, turns = 40;
  // Every turn is on stdin before the fake reads the first, so the processes write their prompt lines together.
  const run = () => new Promise((ok, no) => {
    const p = spawn(process.platform === "win32" ? "python" : "python3", [FAKE, "-p", "--input-format", "stream-json", "--output-format", "stream-json"], { stdio: ["pipe", "ignore", "inherit"], windowsHide: true, env });
    p.on("error", no).on("close", ok);
    for (let i = 0; i < turns; i++) p.stdin.write(JSON.stringify({ type: "user", message: { content: [{ type: "text", text: `turn ${i}` }] } }) + "\n");
    p.stdin.end();
  });
  try {
    await Promise.all(Array.from({ length: n }, run));
    const rows = (log) => fs.readFileSync(log, "utf8").trim().split("\n").map((l) => JSON.parse(l));
    assert.equal(rows(spawnLog).length, n, "one spawn line per process");
    assert.equal(rows(promptLog).length, n * turns, "one prompt line per turn");
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
