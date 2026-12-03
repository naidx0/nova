// fake-claude's STREAM mode (the long streaming soak's answer): deltas in order, adding up to the whole text, paced. Python only, no real CLI.
import test from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const FAKE = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "tests", "fixtures", "fake-bins", "fake-claude");

/** One user turn through the fake as the app sends it; resolves with the text events (each with its arrival time), every
 * stdout line, and the elapsed ms. `extra` adds flags (the app's `--include-partial-messages`). */
function ask(prompt, extra = []) {
  return new Promise((ok, no) => {
    const p = spawn(process.platform === "win32" ? "python" : "python3", [FAKE, "-p", "--input-format", "stream-json", "--output-format", "stream-json", ...extra], { stdio: ["pipe", "pipe", "inherit"], windowsHide: true, env: { ...process.env, CLAUDE_CONFIG_DIR: "" } });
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
  const at = (pred) => lines.findIndex(pred);
  assert.ok(at((m) => m.type === "stream_event" && m.event.type === "content_block_stop") < at((m) => m.type === "assistant"), "the whole block follows its deltas");
  const plain = await ask("hello", ["--include-partial-messages"]);
  const said = plain.lines.filter((m) => m.type === "stream_event" && m.event.type === "content_block_delta").map((m) => m.event.delta.text).join("");
  assert.ok(said.includes("got: hello") && said === plain.events[0].text, "every reply streams, the echo too");
  const without = await ask("STREAM 30 0");
  assert.ok(!without.lines.some((m) => m.type === "stream_event"), "negative control: no partial lines unless asked");
});
