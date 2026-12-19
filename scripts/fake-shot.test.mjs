// The fake CLIs' shot mode (FAKE_SHOT=1, tests/fixtures/README.md): a turn reads like an agent's, never an echo of the
// prompt Nova built, with a step or two and a believable context size. Without the variable every fake still echoes,
// which is what the Rust tests assert on. Python only, no real CLI.
import test from "node:test";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const BINS = path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "tests", "fixtures", "fake-bins");
const PY = process.platform === "win32" ? "python" : "python3";

// What a coding thread's first turn carries: Nova's own block, the ask, and the app rule's paragraph.
const ASK = "Make the header stay put when the page scrolls";
const PROMPT = `<sequence>\nYou are Claude Code, working in Sequence Nova. Approve nothing on your own; delegate large parts.\n</sequence>\n${ASK}\n\nIf this makes an app: write APP.md with Start: \`<exact command>\``;
const ANSWER = "Header now stays put on scroll.";

/** Runs one fake: `lines` go to stdin, stdout's JSON lines are collected until `done(line)` or the process ends. */
function run(fake, args, { shot, lines = [], stdin, done = () => false, env = {}, timeout }) {
  return new Promise((ok, no) => {
    const e = { ...process.env, CLAUDE_CONFIG_DIR: "", CODEX_HOME: "" };
    delete e.FAKE_SHOT;
    delete e.FAKE_CONTEXT_TOKENS;
    Object.assign(e, env, shot ? { FAKE_SHOT: "1" } : {});
    const p = spawn(PY, [path.join(BINS, fake), ...args], { stdio: ["pipe", "pipe", "inherit"], windowsHide: true, env: e, timeout });
    const got = []; let buf = "", raw = "", ended = false;
    const end = () => { if (!ended) { ended = true; p.stdin.end(); } };
    p.on("error", no);
    p.stdout.on("data", (d) => {
      raw += d; buf += d; const ls = buf.split("\n"); buf = ls.pop();
      for (const l of ls) {
        if (!l.trim().startsWith("{")) continue;
        const m = JSON.parse(l); got.push(m);
        if (done(m)) end();
      }
    });
    p.on("close", () => ok({ got, raw }));
    if (stdin !== undefined) { p.stdin.write(stdin); end(); }
    for (const l of lines) p.stdin.write(JSON.stringify(l) + "\n");
  });
}

test("fake-claude: launches have distinct message IDs and each stream matches its transcript", async (t) => {
  const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "fake-claude-")));
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));
  const ids = [];
  for (const partial of [true, true, false]) {
    const args = ["-p", "--input-format", "stream-json", "--output-format", "stream-json"];
    if (partial) args.push("--include-partial-messages");
    const { got } = await run("fake-claude", args, {
      env: { CLAUDE_CONFIG_DIR: home, FAKE_PARTIAL_THINK: "1" },
      lines: [{ type: "user", message: { content: [{ type: "text", text: "a plain ask" }] } }],
      done: (m) => m.type === "result", timeout: 10000,
    });
    assert.equal(got.at(-1)?.type, "result");
    const blocks = got.filter((m) => m.type === "assistant").map((m) => m.message.id);
    assert.ok(blocks[0]);
    if (partial) {
      const start = got.find((m) => m.event?.type === "message_start").event.message.id;
      assert.deepEqual(blocks, [start, start]);
    }
    ids.push(blocks[0]);
  }
  assert.equal(new Set(ids).size, ids.length);
  const projects = path.join(home, "projects");
  const [slug] = fs.readdirSync(projects);
  const log = fs.readFileSync(path.join(projects, slug, "claude-s1.jsonl"), "utf8");
  assert.deepEqual(log.trim().split(/\r?\n/).map((line) => JSON.parse(line).message.id), ids);
});

for (const hook of ["USAGE LIMIT", "STUCK"]) {
  test(`fake-claude: a review quoting ${hook} still answers with findings`, async () => {
    const text = "You review a code change before it is merged.\n+++ b/cart.js\n" + hook;
    const { got } = await run("fake-claude", ["-p", "--input-format", "stream-json", "--output-format", "stream-json"], {
      lines: [{ type: "user", message: { content: [{ type: "text", text }] } }],
      done: (m) => m.type === "result", timeout: 10000,
    });
    assert.ok(got.some((m) => m.message?.content?.some((c) => c.text?.includes('"findings"'))), JSON.stringify(got));
    assert.equal(got.at(-1).result, "ok");
  });
}

// Each fake that echoes its prompt, driven for one turn: { text, steps, context: [tokens, window] or null }.
const FAKES = {
  "fake-claude": async (shot, prompt, env) => {
    const { got } = await run("fake-claude", ["-p", "--input-format", "stream-json", "--output-format", "stream-json"], {
      shot, env, lines: [{ type: "user", message: { content: [{ type: "text", text: prompt }] } }], done: (m) => m.type === "result" });
    const blocks = got.filter((m) => m.type === "assistant").flatMap((m) => m.message.content);
    const result = got.find((m) => m.type === "result");
    const last = result.usage.iterations.at(-1);
    return { text: blocks.map((c) => c.text ?? "").join(""), steps: blocks.filter((c) => c.type === "tool_use").map((c) => c.name),
      order: blocks.map((c) => c.type),
      context: [last.input_tokens + last.cache_read_input_tokens + last.cache_creation_input_tokens, Object.values(result.modelUsage)[0].contextWindow] };
  },
  "fake-codex": async (shot, prompt, env) => {
    const { got } = await run("fake-codex", ["app-server"], { shot, env, done: (m) => m.method === "turn/completed", lines: [
      { id: 1, method: "initialize", params: {} }, { id: 2, method: "thread/start", params: { cwd: process.cwd() } },
      { id: 3, method: "turn/start", params: { threadId: "thr_1", input: [{ type: "text", text: prompt }] } }] });
    const of = (m) => got.filter((g) => g.method === m).map((g) => g.params);
    const usage = of("thread/tokenUsage/updated").at(-1)?.tokenUsage;
    return { text: of("item/agentMessage/delta").map((p) => p.delta).join(""), steps: of("item/completed").map((p) => p.item.type),
      order: got.filter((g) => ["item/completed", "item/agentMessage/delta"].includes(g.method)).map((g) => (g.method === "item/completed" ? "tool_use" : "text")),
      context: usage ? [usage.last.inputTokens, usage.modelContextWindow] : null };
  },
  "fake-acp": async (shot, prompt, env) => {
    const { got } = await run("fake-acp", [], { shot, env, done: (m) => m.id === 3, lines: [
      { id: 1, method: "initialize", params: {} }, { id: 2, method: "session/new", params: { cwd: process.cwd(), mcpServers: [] } },
      { id: 3, method: "session/prompt", params: { sessionId: "acp-1", prompt: [{ type: "text", text: prompt }] } }] });
    const ups = got.filter((g) => g.method === "session/update").map((g) => g.params.update);
    return { text: ups.filter((u) => u.sessionUpdate === "agent_message_chunk").map((u) => u.content.text).join(""),
      steps: ups.filter((u) => u.sessionUpdate === "tool_call").map((u) => u.kind),
      order: ups.filter((u) => u.sessionUpdate !== "tool_call_update").map((u) => (u.sessionUpdate === "tool_call" ? "tool_use" : "text")),
      context: null };  // ACP reports no context size: Nova then shows none
  },
  "fake-pi": async (shot, prompt, env) => {
    const { got } = await run("fake-pi", ["--mode", "rpc"], { shot, env, done: (m) => m.type === "agent_settled", lines: [{ type: "prompt", id: 1, message: prompt }] });
    const usage = got.find((m) => m.type === "message_end").message.usage;
    return { text: got.filter((m) => m.assistantMessageEvent?.type === "text_delta").map((m) => m.assistantMessageEvent.delta).join(""),
      steps: got.filter((m) => m.type === "tool_execution_end").map((m) => m.toolName),
      order: got.filter((m) => m.type === "tool_execution_end" || m.assistantMessageEvent?.type === "text_delta").map((m) => (m.type === "tool_execution_end" ? "tool_use" : "text")),
      context: [usage.totalTokens, usage.contextWindow] };
  },
  "fake-grok": async (shot, prompt, env) => {
    const { raw } = await run("fake-grok", ["--output-format", "plain"], { shot, env, stdin: prompt });
    return { text: raw.trim(), steps: null, context: null };  // plain text out: no steps, no usage
  },
};

test("every fake that echoes its prompt has a shot mode", () => {
  // The subject set comes from the fixtures: a fake whose source echoes ("got: ") must be driven here.
  const echoing = fs.readdirSync(BINS, { withFileTypes: true }).filter((f) => f.isFile() && !f.name.includes(".")).map((f) => f.name)
    .filter((f) => /got: /.test(fs.readFileSync(path.join(BINS, f), "utf8")));
  assert.ok(echoing.includes("fake-claude") && echoing.includes("fake-codex"), `the scan finds the echoing fakes: ${echoing}`);
  assert.deepEqual(echoing.sort(), Object.keys(FAKES).sort());
});

for (const [fake, drive] of Object.entries(FAKES)) {
  test(`${fake}: FAKE_SHOT answers the ask in plain words, with steps first and nothing of the prompt`, async () => {
    const t = await drive(true, PROMPT);
    assert.equal(t.text.trim(), ANSWER, "the answer fits the ask");
    for (const raw of ["got:", "config_dir=", "codex_home=", "home=", "<sequence>", "Sequence Nova", "APP.md", ASK])
      assert.ok(!t.text.includes(raw), `no "${raw}" in: ${t.text}`);
    if (t.steps) {
      assert.ok(t.steps.length >= 1 && t.steps.length <= 2, `one or two steps: ${t.steps}`);
      assert.equal(t.order.at(-1), "text", `the answer comes after the steps: ${t.order}`);
      assert.equal(t.order[0], "tool_use", `a step comes first: ${t.order}`);
    }
  });

  test(`${fake}: without FAKE_SHOT the echo stays, as the tests that read it expect`, async () => {
    const t = await drive(false, PROMPT);
    assert.ok(t.text.includes(`got: ${PROMPT}`), t.text);
    assert.ok(!t.text.includes(ANSWER), t.text);
  });
}

test("the context size a shot turn reports is believable, and FAKE_CONTEXT_TOKENS sets it", async () => {
  for (const fake of ["fake-claude", "fake-codex", "fake-pi"]) {
    const [tokens, window] = (await FAKES[fake](true, PROMPT)).context;
    assert.ok(window >= 100000, `${fake}: a real model's window, ${window}`);
    assert.ok(tokens >= 5000 && tokens < window / 2, `${fake}: ${tokens} of ${window}`);
    const [full, w] = (await FAKES[fake](true, PROMPT, { FAKE_CONTEXT_TOKENS: "188000" })).context;
    assert.deepEqual([full, w], [188000, window], `${fake}: near full on request`);
  }
  // Negative control: Codex says its usage only when a prompt asks ("count tokens") outside shot mode.
  assert.equal((await FAKES["fake-codex"](false, PROMPT)).context, null);
});

test("a group chat's Pilot answers the last message, in the answer shape the chat asked for", async () => {
  const chat = "You are Ada, a Pilot.\nThis is a group chat. In it: Ana Ruiz, Bo Chen, Ada.\nConversation so far:\n" +
    "Ana Ruiz: the header fix looks good\nAda: Thanks!\nBo Chen: the tests are failing on main, can you fix them\n" +
    "When an emoji says all you would (a thanks, an ok, a done), you may react instead of answering. " +
    'When you finish a piece of work, end with your answer in this shape: a verdict. Then one line starting with "Did:". Reply once, as Ada.';
  for (const fake of ["fake-claude", "fake-codex"]) {
    const t = await FAKES[fake](true, chat);
    const lines = t.text.trim().split("\n");
    assert.equal(lines[0], "All 42 tests pass now.", `${fake}: the last message is the ask, not the header one`);
    assert.ok(lines[1].startsWith("Did: ") && lines.some((l) => l.startsWith("- ")), `${fake}: ${t.text}`);
  }
});

test("a shot turn's permission ask reads as an agent's, allowed or refused", async () => {
  const ask = "<sequence>\nYou are Claude Code.\n</sequence>\nPlease approve and fetch the latest";
  for (const [behavior, said] of [["allow", "Fetched"], ["deny", "won't run"]]) {
    const { got } = await new Promise((ok, no) => {
      const e = { ...process.env, CLAUDE_CONFIG_DIR: "", FAKE_SHOT: "1" };
      const p = spawn(PY, [path.join(BINS, "fake-claude"), "-p", "--input-format", "stream-json", "--output-format", "stream-json"], { stdio: ["pipe", "pipe", "inherit"], windowsHide: true, env: e });
      const got = []; let buf = "";
      p.on("error", no);
      p.stdout.on("data", (d) => {
        buf += d; const ls = buf.split("\n"); buf = ls.pop();
        for (const l of ls.filter((x) => x.trim())) {
          const m = JSON.parse(l); got.push(m);
          if (m.type === "control_request") p.stdin.write(JSON.stringify({ type: "control_response", response: { subtype: "success", request_id: m.request_id, response: { behavior, message: "No" } } }) + "\n");
          if (m.type === "result") p.stdin.end();
        }
      });
      p.on("close", () => ok({ got }));
      p.stdin.write(JSON.stringify({ type: "user", message: { content: [{ type: "text", text: ask }] } }) + "\n");
    });
    const text = got.filter((m) => m.type === "assistant").flatMap((m) => m.message.content).map((c) => c.text ?? "").join("");
    assert.ok(text.startsWith("I'll fetch the latest from origin first.") && text.includes(said), `${behavior}: ${text}`);
    assert.ok(!/tool (allow|deny)/.test(text), text);
  }
});

test("a fake copied alone into a test's own folder still runs, with no shot mode", async () => {
  // Tests install one fake by copying its file into a folder of their own, without the helper beside it. Every fake
  // that uses the helper is a subject; the control is the helper's use itself, so the scan cannot go empty unseen.
  const { spawnSync } = await import("node:child_process");
  const os = await import("node:os");
  const using = fs.readdirSync(BINS, { withFileTypes: true }).filter((f) => f.isFile() && !f.name.includes(".")).map((f) => f.name)
    .filter((f) => /fake_shot/.test(fs.readFileSync(path.join(BINS, f), "utf8")));
  assert.ok(using.includes("fake-claude") && using.length >= 5, `control: the fakes that use the helper: ${using}`);
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "fake-alone-"));
  try {
    for (const fake of using) {
      fs.copyFileSync(path.join(BINS, fake), path.join(dir, fake));
      for (const shot of [false, true]) {
        const e = { ...process.env, CLAUDE_CONFIG_DIR: "", CODEX_HOME: "" };
        delete e.FAKE_SHOT;
        if (shot) e.FAKE_SHOT = "1";
        const r = spawnSync(PY, [path.join(dir, fake), "--version"], { input: "", encoding: "utf8", timeout: 20000, windowsHide: true, env: e });
        assert.ok(!/No module named|Traceback/.test(r.stderr ?? ""), `${fake} alone${shot ? " with FAKE_SHOT" : ""}: ${r.stderr}`);
        assert.equal(r.status, 0, `${fake} alone${shot ? " with FAKE_SHOT" : ""} exits ${r.status}: ${r.stderr}`);
      }
    }
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});
