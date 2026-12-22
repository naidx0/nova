// Run after cargo build -p seq-bridge -p sequence-daemon and npm ci --prefix desktop.
import { makeWorld } from "../../../.claude/skills/verify-nova/verify-nova.mjs";
import { execFileSync, spawn } from "node:child_process";
import { createRequire } from "node:module";
import { createHash, randomBytes } from "node:crypto";
import { once } from "node:events";
import { createInterface } from "node:readline";
import { chmodSync, existsSync, linkSync, mkdirSync, mkdtempSync, realpathSync, statSync, renameSync, rmSync, readFileSync, readdirSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { delimiter, dirname, join, resolve, toNamespacedPath } from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as delay } from "node:timers/promises";
import test from "node:test";
import assert from "node:assert/strict";

const WebSocket = createRequire(
  new URL("../../../desktop/package.json", import.meta.url),
)("ws");
async function session(t, registry = "", traceClaude = false, { profile = "", withGit = false, holdInterrupts = false, agentCap = 0 } = {}) {
  const world = realpathSync(mkdtempSync(join(tmpdir(), "nova-ws-")));
  const project = join(world, "Studio");
  const env = makeWorld(
    { world: join(world, profile), evidence: join(world, "proof") },
    { env: [] },
    fileURLToPath(import.meta.url),
  );
  if (withGit) {
    const win = process.platform === "win32";
    const git = execFileSync(win ? "where.exe" : "which", ["git"], { encoding: "utf8" }).split(/\r?\n/)[0];
    env.PATH += delimiter + dirname(git);
    env.GIT_CONFIG_GLOBAL = win ? "NUL" : "/dev/null";
    env.GIT_CONFIG_NOSYSTEM = "1";
  }
  env.SEQUENCE_ID_URL = registry;
  env.FAKE_PROMPT_LOG = join(world, "prompts.jsonl");
  if (agentCap) env.SEQUENCE_AGENT_CAP = String(agentCap);
  if (holdInterrupts) {
    env.FAKE_CODEX_HANDSHAKE = join(world, "requests");
    env.FAKE_HOLD_ON = "turn/interrupt";
    env.FAKE_HOLD_UNTIL = join(project, "release");
  }
  if (traceClaude) env.FAKE_HOME_CAPTURE = join(world, "claude-started.json");
  const child = spawn(resolve("target/debug/seq-bridge"), [], {
    env,
    windowsHide: true,
  });
  const done = once(child, "exit");
  let socket;
  t.after(async () => {
    socket?.terminate();
    child.stdin.end();
    const watchdog = setTimeout(() => child.kill(), 5000);
    const [code] = await done;
    clearTimeout(watchdog);
    // A fake CLI can still be flushing data after the bridge exits.
    await rm(world, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 });
    assert.equal(code, 0);
  });
  const nonce = randomBytes(32).toString("hex");
  const lines = createInterface({ input: child.stdout });
  child.stdin.write(nonce + "\n");
  const [port] = await once(lines, "line");
  socket = new WebSocket("ws://127.0.0.1:" + port, {
    headers: { Authorization: "Bearer " + nonce },
  });
  await once(socket, "open");
  const { call, events, unasked } = client(socket);
  if (profile) mkdirSync(project);
  await call("project", { path: project, name: "Studio" });
  return { call, project, events, socket, unasked, env };
}

function client(socket) {
  let serial = 0;
  const pending = new Map(),
    events = [],
    unasked = [];
  socket.on("message", (bytes) => {
    const { method, params, id, result, error, link } = JSON.parse(bytes);
    if (method === "event") events.push(params);
    else if (!pending.has(id)) unasked.push(link ? { link } : { id, error });
    else {
      const { resolve, reject } = pending.get(id);
      pending.delete(id);
      if (error) reject(new Error(error.message));
      else resolve(result);
    }
  });
  function call(method, params = {}) {
    return new Promise((resolve, reject) => {
      const id = ++serial;
      pending.set(id, { resolve, reject });
      socket.send(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
    });
  }
  return { call, events, socket, unasked };
}

async function persistent(t, ports) {
  const world = realpathSync(mkdtempSync(join(tmpdir(), "nova-host-")));
  const env = makeWorld({ world, evidence: join(world, "proof") }, { env: [] }, fileURLToPath(import.meta.url));
  env.SEQUENCE_ID_URL = "";
  if (ports) {
    env.NOVA_CAPTURE_PORTS = ports;
    env.NOVA_CAPTURE_IDENTITY = randomBytes(32).toString("hex");
  }
  const path = join(env.SEQUENCE_DATA, "host.json");
  const children = [], sockets = [];
  t.after(async () => {
    for (const socket of sockets) socket.terminate();
    for (const { child, done } of children) {
      if (child.exitCode === null && child.signalCode === null) child.kill();
      await done;
    }
    await rm(world, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 });
  });
  const start = (args = ["--persist"]) => {
    const child = spawn(resolve("target/debug/seq-bridge"), args, { env, windowsHide: true, stdio: "ignore" });
    const run = { child, done: once(child, "exit") };
    children.push(run);
    return run;
  };
  const launch = async (args) => {
    const run = start(args);
    for (let i = 0; i < 300 && run.child.exitCode === null; ++i) {
      if (existsSync(path)) {
        const descriptor = JSON.parse(readFileSync(path, "utf8"));
        if (descriptor.pid === run.child.pid) return { ...run, descriptor };
      }
      await delay(30);
    }
    assert.fail("persistent bridge must publish its own descriptor and survive stdin EOF");
  };
  async function attach() {
    const { attach } = createRequire(import.meta.url)("../../../desktop/host.cjs");
    const socket = await attach(env);
    sockets.push(socket);
    return client(socket);
  }
  return { ...await launch(), launch, start, attach, path, project: join(world, "Studio"), env };
}

test("one link connects two computers, introduces a third and cuts both ways", { timeout: 90000 }, async t => {
  const ports = realpathSync(mkdtempSync(join(tmpdir(), "nova-ports-")));
  t.after(() => rm(ports, { recursive: true, force: true, maxRetries: 10 }));
  const waitFor = async check => {
    for (let i = 0; i < 200; i++) {
      const result = await check();
      if (result) return result;
      await delay(40);
    }
    assert.fail("device state did not converge");
  };
  const machine = async () => {
    const h = await persistent(t, ports);
    return { ...h, ...(await h.attach()) };
  };
  const a = await machine(), b = await machine();
  const list = async h => (await h.call("computers.list")).computers.map(c => c.key).sort();
  const add = async (host, join) => {
    const { code } = await host.call("phone.code");
    const before = await list(join);
    const { joining } = await join.call("computers.add", { link: code.link });
    assert.match(joining.digits, /^\d{6}$/);
    const request = await waitFor(async () => (await host.call("phone.status")).pending[0]);
    assert.equal(request.digits, joining.digits);
    assert.equal(request.role, "computer");
    assert.deepEqual(await list(join), before);
    await join.call("computers.confirm", { key: joining.key, digits: request.digits });
    await host.call("phone.answer", { key: request.key, yes: true });
    await waitFor(async () => (await list(join)).includes(joining.key));
    assert.ok((await list(host)).includes(request.key));
    return [joining.key, request.key];
  };
  const [ka,kb] = await add(a,b);
  const { attach } = createRequire(import.meta.url)("../../../desktop/host.cjs");
  const open = async (from,key) => {
    const socket = await attach(from.env, undefined, key);
    t.after(() => socket.terminate());
    const remote = client(socket);
    socket.resume();
    const state = await waitFor(() => remote.unasked[0]);
    assert.equal(state.link.at, "online");
    return remote;
  };
  const remote = await open(b,ka);
  await assert.rejects(remote.call("phone.answer", { key: kb, yes: true }));
  await a.call("project", { path: a.project, name: "Studio" });
  await a.call("settings.save", { patch: { added: ["claude"] } });
  const model = (await a.call("models")).providers.find(p => p.id === "claude").models[0];
  const run = async caller => {
    const thread = await caller.call("send", { project: a.project, provider: "claude", model: model.id,
      effort: model.recommended || model.efforts[0] || "", text: "ASK Bash git push", permission_mode: "default" });
    const q = await waitFor(async () => (await caller.call("home")).pending[0]);
    await caller.call("answer", { thread, id: q.item.id, decision: "deny" });
    await waitFor(async () => JSON.stringify((await a.call("detail", {thread})).messages).includes("ask 0 Bash: deny"));
  };
  await run(remote);
  assert.ok(await (await open(a,kb)).call("home"));
  const c = await machine();
  const [,kc] = await add(a,c);
  await waitFor(async () => (await list(b)).length === 2);
  assert.deepEqual(await list(b), [ka,kc].sort());
  assert.deepEqual(await list(c), [ka,kb].sort());
  assert.deepEqual(await list(a), [kb,kc].sort());
  await run(await open(c,ka));
  const rows = (await b.call("computers.devices")).devices;
  assert.equal(rows.length, 3);
  assert.equal(rows.filter(d => d.state === "This computer").length, 1);
  await c.call("host.stop");
  await c.done;
  const restarted = await c.launch();
  Object.assign(c, restarted, await c.attach());
  const self = await waitFor(async () => (await c.call("computers.devices")).devices.find(d => d.state === "This computer" && d.key));
  assert.ok(self.key === kc, "the same isolated host identity must survive a restart");
  assert.deepEqual(await list(c), [ka,kb].sort());
  assert.ok(await (await open(c,ka)).call("home"));
  assert.ok(await (await open(a,kc)).call("home"));
  await c.call("phone.set", { on: false });
  await a.call("computers.forget", { key: kb });
  assert.deepEqual(await list(a), [kc]);
  await waitFor(() => remote.socket.readyState >= 2);
  await c.call("phone.set", { on: true });
  await waitFor(async () => !(await list(c)).includes(kb));
  await waitFor(async () => !(await list(b)).includes(ka));
  const refused = await attach(b.env, undefined, ka);
  const first = once(refused,"message");
  refused.resume();
  assert.equal(JSON.parse((await first)[0]).link.at, "refused");
  refused.terminate();
});

test("the saved login entry starts a host that answers host.hello", async t => {
  const h = await persistent(t);
  const desk = await h.attach();
  await desk.call("start_at_login_set", { on: true });
  const command = readFileSync(join(h.env.SEQUENCE_DEBUG_PROFILE, "start-at-login"), "utf8");
  const match = /^"([^"]+)" (\S+)$/.exec(command);
  assert.equal(realpathSync(match[1]), realpathSync(resolve("target/debug/seq-bridge" + (process.platform === "win32" ? ".exe" : ""))));
  await desk.call("host.stop");
  await h.done;
  const restarted = await h.launch([match[2]]);
  assert.equal((await (await h.attach()).call("host.hello")).pid, restarted.child.pid);
});

test("persistent host authenticates, keeps a PTY across detach and stops cleanly", { timeout: 30000 }, async t => {
  const h = await persistent(t);
  const { port, host_generation, pid } = h.descriptor;
  assert.match(host_generation, /^[a-f0-9]{32}$/);
  if (process.platform === "win32") {
    const ps = join(h.env.SystemRoot, "System32", "WindowsPowerShell", "v1.0", "powershell.exe");
    const acl = execFileSync(ps, ["-NoProfile", "-Command",
      "$acl = Get-Acl -LiteralPath $env:DESCRIPTOR; $acl.AreAccessRulesProtected; $acl.Access.Count; $acl.Sddl"],
    { env: { ...h.env, DESCRIPTOR: h.path }, windowsHide: true, encoding: "utf8" });
    assert.match(acl, /True\s+1\s+.*D:P\(A;;FA;;;OW\)/);
  } else {
    assert.equal(statSync(h.path).mode & 0o777, 0o600);
    assert.equal(statSync(join(h.env.SEQUENCE_DATA, "host.sock")).mode & 0o777, 0o600);
  }
  assert.equal(JSON.stringify(h.descriptor).match(/[a-f0-9]{64}/), null);
  const bad = new WebSocket("ws://127.0.0.1:" + port);
  await assert.rejects(once(bad, "open"), /403/);
  const a = await h.attach();
  assert.deepEqual(await a.call("host.hello"), { host_generation, pid });
  assert.notEqual((await h.start().done)[0], 0, "second writer refused");
  await a.call("project", { path: h.project, name: "Studio" });
  const id = "keep";
  await a.call("terminal.open", { id, project: h.project, cols: 80, rows: 24 });
  const win = process.platform === "win32";
  if (win) {
    for (let i = 0; i < 100 && !a.events.some(e => e.payload?.data === "\x1b[6n"); i++) await delay(20);
    await a.call("terminal.write", { id, data: "\x1b[1;1R" });
  }
  await a.call("terminal.write", { id, data: win ? "set PROBE=kept\r" : "PROBE=kept\r" });
  a.socket.terminate();
  await once(a.socket, "close");
  const b = await h.attach(), c = await h.attach();
  assert.deepEqual(await b.call("host.hello"), { host_generation, pid });
  assert.equal(await b.call("terminal.open", { id: "fresh", project: h.project, cols: 80, rows: 24, resume: true }), id);
  await assert.rejects(c.call("terminal.write", { id, data: "exit\r" }), /another window/);
  await Promise.all([b.call("watch_threads", { threads: ["1"] }), c.call("watch_threads", { threads: [] })]);
  await b.call("terminal.write", { id, data: win ? "echo %PROBE%-alive\r" : "echo $PROBE-alive\r" });
  for (const viewer of [b, c]) {
    const output = () => viewer.events.filter(e => e.payload?.id === id).map(e => e.payload.data).join("");
    for (let i = 0; i < 100 && !output().includes("kept-alive"); i++) await delay(30);
    assert.match(output(), /kept-alive/);
    assert.deepEqual(viewer.unasked, []);
  }
  c.socket.terminate();
  assert.equal(await b.call("host.stop"), true);
  assert.equal((await h.done)[0], 0);
  assert.ok(!existsSync(h.path));
});

test("persistent host launcher reuses the profile and stops without spawning a replacement", { timeout: 30000 }, async t => {
  const h = await persistent(t);
  const launcher = createRequire(import.meta.url)("../../../desktop/host.cjs");
  const socket = await launcher.attachOrSpawn("no-such-program", h.env);
  socket.terminate();
  await assert.rejects(launcher.attach({ ...h.env, SEQUENCE_DEBUG_PROFILE: h.project }), /Invalid host/);
  await launcher.stop(h.env);
  assert.equal((await h.done)[0], 0);
  await assert.rejects(launcher.stop(h.env), /ENOENT/);
});

test("persistent host recovers a crashed writer and rotates its generation", { timeout: 30000 }, async t => {
  const h = await persistent(t);
  h.child.kill("SIGKILL");
  await h.done;
  assert.ok(existsSync(h.path));
  const next = await h.launch();
  assert.notEqual(next.descriptor.host_generation, h.descriptor.host_generation);
  assert.equal(await (await h.attach()).call("host.stop"), true);
  assert.equal((await next.done)[0], 0);
});

test("persistent host denies both outstanding and new questions after detach", { timeout: 40000 }, async t => {
  const h = await persistent(t);
  const a = await h.attach();
  await a.call("project", { path: h.project, name: "Studio" });
  await a.call("settings.save", { patch: { added: ["claude"] } });
  const model = (await a.call("models")).providers.find(p => p.id === "claude").models[0];
  const thread = await a.call("send", {
    project: h.project, provider: "claude", model: model.id, effort: model.recommended || model.efforts[0] || "",
    text: "ASK Bash git push\nASK Bash git push", permission_mode: "default",
  });
  const pending = async () => (await a.call("home")).pending;
  for (let i = 0; i < 150 && !(await pending()).length; i++) await delay(50);
  const [card] = await pending();
  assert.ok(card, "the first ask waits while attached");
  a.socket.terminate();
  await once(a.socket, "close");
  // The fake asks its second question only after receiving the first denial.
  await delay(1000);
  const b = await h.attach();
  const status = async () => (await b.call("thread", { thread })).row.status;
  for (let i = 0; i < 100 && await status() !== "done"; ++i) await delay(50);
  assert.equal(await status(), "done");
  const history = JSON.stringify((await b.call("detail", { thread })).messages);
  assert.match(history, /ask 0 Bash: deny/);
  assert.match(history, /ask 1 Bash: deny/);
  await assert.rejects(b.call("answer", { thread, id: card.item.id, decision: "allow" }), /expired/i);
  assert.equal(await b.call("host.stop"), true);
  assert.equal((await h.done)[0], 0);
});

async function chosenSession(t, added = ["claude"], options) {
  const app = await session(t, "", false, options);
  await app.call("settings.save", { patch: { added } });
  return app;
}

test("discovering and refreshing models never adds providers to a fresh computer", async (t) => {
  const { call } = await session(t);
  const catalog = await call("models");
  assert.ok(catalog.providers.length);
  assert.deepEqual(catalog.configured, []);
  await call("models_refresh", { force: true, providers: [] });
  assert.deepEqual((await call("models")).configured, []);
  await call("account", { provider: "claude", label: "Studio", model: "default" });
  assert.deepEqual((await call("models")).configured, ["claude"]);
  await call("settings.save", { patch: { added: ["claude"], hidden: ["removed:claude"] } });
  const { accounts } = await call("models");
  assert.equal(accounts[0].accounts.length, 1);
  assert.deepEqual((await call("settings")).hidden, ["removed:claude"]);
});

test("model refresh can narrow the providers added here but cannot enable another CLI", async (t) => {
  const { call, env } = await session(t, "", true);
  // The fake writes this on every invocation, even --version, before any model discovery.
  async function refresh(params, expected) {
    writeFileSync(env.FAKE_HOME_CAPTURE, "");
    await call("models_refresh", { force: true, ...params });
    const started = statSync(env.FAKE_HOME_CAPTURE).size > 0;
    assert.equal(started, expected, "Claude started for " + JSON.stringify(params));
  }
  await refresh({}, false);
  await refresh({ providers: ["claude"] }, false);
  await call("settings.save", { patch: { added: ["claude"], hidden: ["claude"] } });
  await refresh({}, true); // Hiding a picker row keeps the provider connected.
  await refresh({ providers: [] }, false);
  await refresh({ providers: ["codex"] }, false);
  await call("account", { provider: "claude", label: "Studio", model: "default" });
  await call("settings.save", { patch: { added: [], hidden: [] } });
  await refresh({ providers: ["codex", "claude"] }, true);
  await call("settings.save", { patch: { added: ["claude"], hidden: ["removed:claude"] } });
  await refresh({ providers: ["claude"] }, false);
  await refresh({}, false);
});

test("desktop sends require a provider chosen here, including a warm follow-up", { timeout: 30000 }, async (t) => {
  const { call, project, env } = await session(t, "", true);
  const model = (await call("models")).providers.find(p => p.id === "claude").models[0];
  const send = (text, thread_id) => call("send", {
    project, provider: "claude", model: model.id, effort: "", text, thread_id,
  });
  writeFileSync(env.FAKE_HOME_CAPTURE, "");
  await assert.rejects(send("before adding"), /Add claude .*this computer/);
  assert.equal((await call("home")).workbench.threads.length, 0);
  assert.equal(statSync(env.FAKE_HOME_CAPTURE).size, 0);
  assert.equal(existsSync(env.FAKE_PROMPT_LOG), false);

  await call("settings.save", { patch: { added: ["claude"], hidden: ["claude"] } });
  const thread = await send("chosen here");
  const status = async () => (await call("thread", { thread })).row.status;
  for (let i = 0; i < 150 && await status() !== "done"; i++) await delay(100);
  assert.equal(await status(), "done");
  assert.match(readFileSync(env.FAKE_PROMPT_LOG, "utf8"), /chosen here/);

  await call("settings.save", { patch: { hidden: ["removed:claude"] } });
  await assert.rejects(send("after removal", thread), /Add claude .*this computer/);
  assert.deepEqual(await call("queue_list", { thread_id: Number(thread) }), []);
  assert.ok(!(await call("detail", { thread })).messages.some(m => m.body.includes("after removal")));
  assert.doesNotMatch(readFileSync(env.FAKE_PROMPT_LOG, "utf8"), /after removal/);
});

test("thread naming stops using a removed provider even with an account", { timeout: 30000 }, async (t) => {
  const { call, project, env } = await session(t, "", true);
  await call("account", { provider: "claude", label: "Studio", model: "default" });
  const model = (await call("models")).providers.find(p => p.id === "claude").models[0];
  const thread = await call("send", {
    project, provider: "claude", model: model.id, effort: "", text: "Fix the login redirect",
  });
  const name = async () => {
    const prompt = "Review the toolbar spacing";
    await call("name_thread", { thread_id: Number(thread), prompt, reply: "Reviewed" });
    return readFileSync(env.FAKE_PROMPT_LOG, "utf8").split("\n").filter(line => line.includes(prompt)).length;
  };
  assert.equal(await name(), 1);
  await call("settings.save", { patch: { hidden: ["removed:claude"] } });
  assert.equal(await name(), 1);
});

test("automatic service fallback never probes a provider that was not added", { timeout: 30000 }, async (t) => {
  const { call, project, env } = await session(t, "", true);
  const model = (await call("models")).providers.find(p => p.id === "codex").models[0];
  async function check(added) {
    await call("settings.save", { patch: { added } });
    writeFileSync(env.FAKE_HOME_CAPTURE, "");
    const thread = await call("send", {
      project, provider: "codex", model: model.id, effort: "", text: "Check Gmail",
    });
    const status = async () => (await call("thread", { thread })).row.status;
    for (let i = 0; i < 150 && await status() !== "done"; i++) await delay(100);
    assert.equal(await status(), "done");
    return statSync(env.FAKE_HOME_CAPTURE).size > 0;
  }
  assert.equal(await check(["codex"]), false);
  assert.equal(await check(["codex", "claude"]), true);
});

test("child sessions and thread detail name only the remote computer", async (t) => {
  const { call, env, project } = await session(t);
  const { DatabaseSync } = await import("node:sqlite");
  const db = new DatabaseSync(join(env.SEQUENCE_DEBUG_PROFILE, "app", "sequence.db"));
  try {
    db.exec("PRAGMA busy_timeout=5000");
    const insert = db.prepare("INSERT INTO threads(title,agent,parent_id,created_at,updated_at,kind,status) VALUES(?,'claude',?,?,?,'chat','running')");
    const now = Date.now();
    const add = (title, parent = null) => insert.run(title, parent, now, now).lastInsertRowid;
    const lead = add("Release checks");
    const remote = add("Build", lead);
    const local = add("Review", lead);
    db.prepare("INSERT INTO app_kv(key,value) VALUES(?,?)").run(`runs_on_machine:${remote}`, "Studio");
    const sessions = await call("thread_sessions", { thread_id: lead });
    const { detail } = await call("detail", { thread: String(lead) });
    for (const rows of [sessions, detail.subagents]) {
      assert.equal(rows.find((r) => Number(r.id) === remote).machine_name, "Studio");
      assert.equal(rows.find((r) => Number(r.id) === local).machine_name, undefined);
    }
    const model = (await call("models")).providers.find((p) => p.id === "claude").models[0];
    const next = () => call("send", {
      project, thread_id: String(remote), provider: "claude", model: model.id,
      effort: model.recommended || model.efforts[0] || "", text: "Next step",
    });
    await assert.rejects(next(), /ran on Studio/);
    assert.deepEqual(await call("queue_list", { thread_id: remote }), []);
    db.prepare("UPDATE threads SET status='done' WHERE id=?").run(remote);
    await assert.rejects(next(), /ran on Studio/);
  } finally {
    db.close();
  }
});

test("file_locate offers the system app only for non-executable files with matching content", async (t) => {
  const { call, project } = await session(t);
  const locate = (path) => call("file_locate", { project, path });
  const check = async (path, bytes, opens) => {
    writeFileSync(join(project, path), bytes);
    assert.equal((await locate(path)).opens, opens, path);
  };
  await check("notes.txt", "review", true);
  await check("report.pdf", "%PDF-1.7\n", true);
  await check("bundle.zip", Buffer.from([80, 75, 3, 4, 0]), true);
  const { systemOpen } = createRequire(import.meta.url)("../../../desktop/preview.cjs");
  const calls = [];
  const shell = {
    openPath: async (path) => (calls.push(["open", path]), ""),
    showItemInFolder: (path) => calls.push(["show", path]),
  };
  const act = (path, reveal = false) => systemOpen({ project, path }, reveal, call, shell);
  await act("report.pdf");
  await check("large.csv", "a,b\n".repeat(3000), true);
  await act("large.csv");
  await check("fake.pdf", "#!/bin/sh\n", false);
  await check("fake.zip", "MZ", false);
  await check("fake.txt", "#!/bin/sh\n", false);
  await check("fake.csv", "MZ\x90\0", false);
  await check("fake.docx", "<html>", false);
  await check("fake.png", "%PDF-1.7\n", false);
  if (process.platform !== "win32") {
    chmodSync(join(project, "report.pdf"), 0o701);
    assert.equal((await locate("report.pdf")).opens, false);
    await assert.rejects(act("report.pdf"), /shows it in its folder/);
  }
  await assert.rejects(act("fake.pdf"), /shows it in its folder/);
  await act("fake.pdf", true);
  assert.deepEqual(calls, [
    ["open", join(project, "report.pdf")],
    ["open", join(project, "large.csv")],
    ["show", join(project, "fake.pdf")],
  ]);
});

test("room state is local until explicit consent, even without a registry", async (t) => {
  const { call } = await session(t);
  const state = await call("room.state");
  assert.ok(state.notice);
  assert.deepEqual(state.rooms, []);
  const thread = await call("channel", { name: "Planning" });
  await assert.rejects(call("room.invite.create", { thread }), /consent/i);
  await assert.rejects(call("room.invite.preview", { code: "invalid" }), /consent/i);
  assert.deepEqual(await call("room.state"), state);
});

test(
  "a frame that is no request is answered and the engine reads on",
  { timeout: 30000 },
  async (t) => {
    const { call, socket, unasked } = await session(t);
    socket.send("not json");
    socket.send(JSON.stringify({ jsonrpc: "2.0", method: "home" }));
    socket.send(JSON.stringify({ jsonrpc: "2.0", id: 9999, params: {} }));
    assert.ok(await call("settings"));
    for (let i = 0; i < 100 && unasked.length < 3; i++) await delay(20);
    assert.deepEqual(
      unasked.map((r) => [r.id, r.error.code]),
      [
        [null, -32700],
        [null, -32600],
        [9999, -32600],
      ],
    );
  },
);

test(
  "a development engine opens nothing without its own throwaway profile",
  { timeout: 30000 },
  async (t) => {
    const world = mkdtempSync(join(tmpdir(), "nova-ws-"));
    const other = mkdtempSync(join(tmpdir(), "nova-other-"));
    t.after(() => {
      for (const dir of [world, other])
        rmSync(dir, { recursive: true, force: true, maxRetries: 5 });
    });
    const env = makeWorld(
      { world, evidence: join(world, "proof") },
      { env: [] },
      fileURLToPath(import.meta.url),
    );
    for (const [name, change] of [
      ["no profile", (e) => delete e.SEQUENCE_DEBUG_PROFILE && delete e.SEQUENCE_DATA],
      ["data outside the profile", (e) => (e.SEQUENCE_DATA = join(other, "data"))],
      ["home outside the profile", (e) => (e.HOME = e.USERPROFILE = other)],
    ]) {
      const launch = { ...env };
      change(launch);
      const child = spawn(resolve("target/debug/seq-bridge"), [], {
        env: launch,
        windowsHide: true,
      });
      let stderr = "";
      child.stderr.on("data", (d) => (stderr += d));
      const done = once(child, "exit");
      const nonce = randomBytes(32).toString("hex");
      child.stdin.write(nonce + "\n");
      const [port] = await once(createInterface({ input: child.stdout }), "line");
      const socket = new WebSocket("ws://127.0.0.1:" + port, {
        headers: { Authorization: "Bearer " + nonce },
      });
      socket.on("error", () => {});
      const [code] = await done;
      socket.terminate();
      assert.equal(code, 1, name);
      assert.match(stderr, /SEQUENCE_DEBUG_PROFILE/, name);
    }
    assert.deepEqual(readdirSync(other), [], "nothing was written outside the profile");
  },
);

test(
  "authenticated interactive shell preserves state, resizes, streams and closes",
  { timeout: 30000 },
  async (t) => {
    const { call, project, events } = await session(t);
    const id = "interactive";
    const scope = { id, project, cols: 80, rows: 24 };
    await call("terminal.open", scope);
    await assert.rejects(call("terminal.open", scope), /already/);
    await assert.rejects(
      call("terminal.resize", { id, cols: 0, rows: 23 }),
      /size/,
    );
    await call("terminal.resize", { id, cols: 101, rows: 31 });
    const write = (data) => call("terminal.write", { id, data });
    const win = process.platform === "win32";
    // ConPTY asks for the initial cursor position. Reply as a VT terminal does.
    if (win) {
      for (
        let i = 0;
        i < 100 && !events.some((e) => e.payload?.data === "\x1b[6n");
        i++
      )
        await delay(20);
      await write("\x1b[1;1R");
    }
    await write(win ? "set PROBE=nova\r" : "PROBE=nova\r");
    await write(
      win
        ? "echo %PROBE%-ready & cd & mode con\r"
        : "echo $PROBE-ready; pwd; stty size\r",
    );
    const output = () =>
      events
        .filter((e) => e.topic === "terminal://data" && e.payload.id === id)
        .map((e) => e.payload.data)
        .join("")
        .replace(/\x1b\[[0-9;?]*[a-zA-Z]/g, "");
    for (let i = 0; i < 200 && !/101/.test(output()); i++) await delay(50);
    assert.match(output(), /nova-ready/);
    assert.match(output(), /Studio/);
    assert.match(output(), /101/);
    assert.match(output(), /31/);
    await call("terminal.close", { id });
    await assert.rejects(write("echo bad\r"), /closed/);
    await call("terminal.open", { ...scope, id: "second" });
    if (win) await call("terminal.write", { id: "second", data: "\x1b[1;1R" });
    await call("terminal.write", { id: "second", data: "exit\r" });
    for (
      let i = 0;
      i < 100 &&
      !events.some(
        (e) => e.topic === "terminal://exit" && e.payload.id === "second",
      );
      i++
    )
      await delay(50);
    assert.ok(
      events.some(
        (e) => e.topic === "terminal://exit" && e.payload.id === "second",
      ),
    );
    await call("terminal.open", { ...scope, id: "disconnect" });
  },
);

test(
  "desktop settings and engine collections round trip",
  { timeout: 30000 },
  async (t) => {
    const { call, project, events } = await session(t);
    const patch = {
      theme: "dark",
      lowPower: true,
      stars: ["mock/model"],
      hidden: ["pi"],
      keybinds: { search: "Ctrl+K" },
      modes: { claude: "plan", codex: "read-only" },
    };
    await call("settings.save", { patch });
    await call("settings.save", { patch: { wrap: false } });
    // `settings` also carries the engine's Continuity values (docs/CORE-API.md), here at their defaults: auto-resume
    // on, failover off until the person turns it on, no backup order.
    assert.deepEqual(await call("settings"), {
      ...patch,
      wrap: false,
      // Settings includes projectStyles even before the first project is styled.
      projectStyles: {},
      auto_resume_on_reset: true,
      auto_failover: false,
      failover_order: [],
    });
    assert.ok(events.some((e) => e.topic === "settings://changed"));
    await assert.rejects(call("settings.save", { patch: { wrap: "maybe" } }));
    await assert.rejects(call("settings.save", { patch: { modes: { claude: 1 } } }));
    await assert.rejects(call("settings.save", { patch: { modes: "plan" } }));
    await assert.rejects(call("settings.save", { patch: { hidden: "pi" } }));
    assert.ok(Array.isArray((await call("usage")).meters));
    assert.equal((await call("prs")).folders, 0);
    assert.ok(Array.isArray((await call("runs")).runs));
    assert.equal(await call("branch", { project }), null);
    for (const method of [
      "artifacts",
      "plugins",
      "skills",
      "provider_status",
      "asks",
    ])
      assert.ok(Array.isArray(await call(method)));
    // The shipped catalog lists by id; review and install take only an id it has, before any clone runs.
    assert.ok((await call("plugin_catalog")).every((e) => e.id && e.name && e.url));
    await assert.rejects(call("review", { catalog: "not-shipped" }), /is not in the plugin catalog/);
    await assert.rejects(call("install", { catalog: "not-shipped" }), /is not in the plugin catalog/);
    await assert.rejects(call("review", { path: "relative" }), /Pick a local folder/);
    assert.equal(typeof (await call("models")).providers[0].id, "string");
    assert.ok(Array.isArray((await call("memory")).notes));
    assert.ok(Array.isArray(await call("audit")));
    const routines = await call("routines");
    assert.ok(Array.isArray(routines.pilots));
    assert.deepEqual(routines.rows, []);
    assert.deepEqual(routines.templates.map((t) => t.id), ["inbox", "prs", "ci", "deps", "standup"]);
    assert.ok(routines.templates.every((t) => t.name && t.blurb && t.routine.prompt && t.routine.enabled));
    assert.ok(
      (
        await call("search", {
          query: "Sett",
          commands: ["Settings", "Open"],
          project,
        })
      ).commands.includes("Settings"),
    );
    await assert.rejects(
      call("answer", { thread: "1", id: "expired", decision: "allow" }),
      /expired/,
    );
  },
);

test(
  "thread naming and file changes come from a real fake-provider turn",
  { timeout: 30000 },
  async (t) => {
    const { call, project } = await chosenSession(t);
    const model = (await call("models")).providers.find(
      (p) => p.id === "claude",
    ).models[0];
    const thread = await call("send", {
      project,
      provider: "claude",
      model: model.id,
      effort: model.recommended || model.efforts[0] || "",
      text: 'Can you fix the footer?\nTOOL Edit {"file_path":"footer.ts","old_string":"a","new_string":"b"}',
    });
    assert.equal(
      (await call("thread", { thread })).row.title,
      "Fix the footer",
    );
    let rows;
    for (let i = 0; i < 100; i++) {
      rows = await call("turnChanges", { thread });
      if (rows.some((r) => r.files.some((f) => f.name === "footer.ts"))) break;
      await delay(100);
    }
    assert.ok(rows.some((r) => r.files.some((f) => f.name === "footer.ts")));
  },
);

test("turn changes stay inside the active worktree folder", async (t) => {
  const { call, project, env } = await session(t, "", false, { withGit: true });
  const tree = join(env.SEQUENCE_DEBUG_PROFILE, "linked");
  const folder = join(tree, "app");
  const outside = join(tree, ".config", "gh", "state.yml");
  const git = (...args) => execFileSync("git", args, { cwd: project, env });
  git("init", "-q");
  git("-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "--allow-empty", "-qm", "Start");
  git("worktree", "add", "-q", "--detach", tree);
  mkdirSync(folder);
  mkdirSync(dirname(outside), { recursive: true });
  writeFileSync(outside, "fixture\n");
  writeFileSync(join(project, "original.txt"), "original checkout\n");
  writeFileSync(join(folder, ".editorconfig"), "root = true\n");
  writeFileSync(join(folder, "unrelated.txt"), "already dirty\n");
  await call("project", { path: folder, name: "App" });
  await call("settings.save", { patch: { added: ["claude"] } });
  const model = (await call("models")).providers.find(p => p.id === "claude").models[0];
  const paths = [
    outside, "../.config/gh/state.yml", "..\\.config\\gh\\state.yml", join(project, "original.txt"),
    "./.gitignore", join(folder, ".editorconfig"),
  ];
  const thread = await call("send", {
    project: folder, provider: "claude", model: model.id, effort: model.recommended || "", worktree: false,
    text: ["Apply edits", ...paths.map(file_path => "TOOL Edit " + JSON.stringify({ file_path, old_string: "a", new_string: "b" }))].join("\n"),
  });
  assert.deepEqual((await call("changes", { thread, project })).map(f => f.name).sort(), [".editorconfig", "unrelated.txt"]);
  let files;
  for (let i = 0; i < 100; i++) {
    files = (await call("turnChanges", { thread })).flatMap(r => r.files.map(f => f.name));
    if (files.includes(".editorconfig")) break;
    await delay(100);
  }
  assert.deepEqual(files.sort(), [".editorconfig", ".gitignore"]);
});

test("a Pilot can keep an internal provider without adding it to the model picker", async (t) => {
  const { call } = await session(t);
  const draft = { name: "Reed", agent: "gemini", model: "gemini-3-pro" };
  const { id } = await call("pilot", { draft });
  const saved = await call("pilot", { id, draft: { ...draft, role: "Reviewer" } });
  assert.equal(saved.model, draft.model);
  const { providers } = await call("models");
  assert.ok(providers.some(p => p.id === "claude"));
  assert.ok(!providers.some(p => p.id === draft.agent));
});

test("a stale cached effort cannot request paid speed", async (t) => {
  const { call, env } = await session(t);
  const claude = async () => (await call("models")).providers.find(p => p.id === "claude");
  const first = (await claude()).models[0];
  const effort = "seq-speed=fast";
  const model = { ...first, efforts: ["Deep-v2", effort], recommended: effort };
  writeFileSync(join(env.SEQUENCE_DATA, "models-cache.json"), JSON.stringify({
    providers: { claude: { at_ms: Date.now(), version: null, models: [model] } },
  }));
  const [cached] = (await claude()).models;
  assert.deepEqual(cached.efforts, ["Deep-v2"]);
  assert.ok(!cached.recommended);
  await assert.rejects(call("v2_set_model_effort", { provider: "claude", model: first.id, effort }), /has no effort/);
});

test("a discovered effort reaches both the model preference and the launched CLI", async (t) => {
  const { call, project, env, events } = await chosenSession(t);
  const models = async () => (await call("models")).providers.find(p => p.id === "claude").models;
  const [first, other] = await models();
  const pick = { provider: "claude", model: first.id, effort: "Deep-v2" };
  assert.ok(!first.efforts.includes(pick.effort));
  const cache = join(env.SEQUENCE_DATA, "models-cache.json");
  mkdirSync(env.SEQUENCE_DATA, { recursive: true });
  writeFileSync(cache, JSON.stringify({ providers: { claude: {
    at_ms: Date.now(), version: null, models: [{ ...first, efforts: [...first.efforts, pick.effort] }, other,
      { ...first, id: "claude-flow-v2", efforts: [pick.effort], recommended: pick.effort }],
  } } }));
  assert.ok((await models())[0].efforts.includes(pick.effort));
  await assert.rejects(call("v2_set_model_effort", { ...pick, model: other.id }), /has no effort/);
  const thread = await call("send", { ...pick, project, text: "Check this effort" });
  for (let i = 0; i < 150; i++) {
    if ((await call("detail", { thread })).messages.some(m => m.role === "agent" && m.kind === "text")) break;
    await delay(100);
  }
  const launched = () => readFileSync(env.FAKE_SPAWN_LOG, "utf8").trim().split("\n").map(line => JSON.parse(line))
    .filter(({ argv }) => argv.some((arg, i) => arg === "--effort" && argv[i + 1] === pick.effort));
  assert.ok(launched().length, "the CLI must receive the exact effort offered by this model");
  assert.ok((await call("detail", { thread })).messages.some(m => m.role === "agent" && m.kind === "text"),
    "the CLI must answer the thread");
  await call("v2_set_model_effort", pick);
  assert.equal((await call("models")).defaults.efforts["claude/" + first.id], pick.effort);

  const draft = { name: "Finch", agent: pick.provider, model: pick.model, effort: pick.effort };
  await assert.rejects(call("pilot", { draft: { ...draft, model: other.id } }), /effort/);
  const { id } = await call("pilot", { draft });
  const dm = String((await call("dm", { id })).thread_id);
  const before = launched().length;
  await call("message", { thread: dm, pilot: id, text: "Check the Pilot effort" });
  await waitForPilotReply(call, dm);
  assert.equal(launched().length, before + 1, "the saved Pilot launches with the same effort");
  await call("pilot_defaults_set", { defaults: { sandbox: "auto" } });
  assert.equal((await call("pilot_defaults_get")).sandbox, "auto");
  const { id: second } = await call("pilot", { draft: { ...draft, name: "Birch", model: "claude-flow-v2" } });
  const next = String((await call("dm", { id: second })).thread_id);
  await call("message", { thread: next, pilot: second, text: "Check auto placement" });
  await waitForPilotReply(call, next);
  assert.equal(launched().length, before + 2, "auto on this computer preserves the advertised effort");
  // A group ask, by the Pilot's own process that received its prompt (a cheap helper may read it too): the built-in
  // model's Pilot and the discovered model's.
  const room = Number(await call("channel", { name: "Room", pilot: id }));
  const lines = path => readFileSync(path, "utf8").trim().split("\n").map(line => JSON.parse(line));
  const flag = (argv, name) => argv.includes(name) ? argv[argv.indexOf(name) + 1] : undefined;
  for (const [teammate, model] of [[id, pick.model], [second, "claude-flow-v2"]]) {
    const prompt = "Check the group ask " + teammate;
    const asked = await call("teammate_ask", { thread_id: room, teammate, prompt, mode: "auto" });
    const side = String(asked.thread_id);
    const answered = async () =>
      (await call("detail", { thread: side })).messages.some(m => m.role === "agent" && m.kind === "text");
    for (let i = 0; i < 150 && !(await answered()); i++) await delay(100);
    assert.ok(await answered(), "the asked Pilot answers in the room");
    const pids = new Set(lines(env.FAKE_PROMPT_LOG).filter(p => p.text.includes(prompt)).map(p => p.pid));
    const run = lines(env.FAKE_SPAWN_LOG).find(s => pids.has(s.pid) && flag(s.argv, "--model") === model);
    assert.ok(run, `the ${model} Pilot received the group ask`);
    assert.equal(flag(run.argv, "--effort"), pick.effort, "a group ask launches the Pilot at its saved effort");
  }
  const text = "@Finch I prefer short reports.";
  const replies = await call("post", { thread: String(room), text });
  assert.equal(replies.length, 1, JSON.stringify(replies));
  assert.notEqual(replies[0].kind, "error", replies[0].body);
  const recipients = new Set(lines(env.FAKE_PROMPT_LOG).filter(p => p.text.includes(text)).map(p => p.pid));
  const member = lines(env.FAKE_SPAWN_LOG).find(s => recipients.has(s.pid) && flag(s.argv, "--model") === pick.model);
  assert.ok(member, "the channel post reached Finch");
  assert.equal(flag(member.argv, "--effort"), pick.effort, "the channel post uses Finch's exact effort");
  // Closing the bridge while the post's memory reader starts can leave its Windows pipe open.
  const learned = () => events.some(e => e.topic === "memory://changed" && e.payload?.facts === room);
  for (let i = 0; i < 150 && !learned(); i++) await delay(100);
  assert.ok(learned(), "the fake memory reader finished the channel post");
});

test("a message sent while the turn runs steers it: the turn stops and the message runs next", { timeout: 40000 }, async (t) => {
  const { call, project } = await chosenSession(t);
  const model = (await call("models")).providers.find((p) => p.id === "claude").models[0];
  const send = (text, thread) => call("send", {
    project, provider: "claude", model: model.id, thread_id: thread,
    effort: model.recommended || model.efforts[0] || "", text,
  });
  // 60 deltas 50 ms apart: a turn of 3 s. The fake reads its interrupt only between turns, so the steer is sent
  // when this one ends; a real CLI ends it at the interrupt.
  const thread = await send("STREAM 60 50");
  const status = async () => (await call("thread", { thread })).row.status;
  for (let i = 0; i < 100 && (await status()) !== "running"; i++) await delay(50);
  assert.equal(await status(), "running");
  await send("Steer: use the blue button", thread);
  const said = async () => JSON.stringify((await call("detail", { thread })).messages);
  for (let i = 0; i < 150 && !(await said()).includes("Steer: use the blue button"); i++) await delay(100);
  assert.match(await said(), /Steer: use the blue button/, "the steer ran as the next turn");
  assert.deepEqual(await call("queue_list", { thread_id: Number(thread) }), [], "nothing is left queued");
});

test("identical vendor questions take reverse replies, cancellation and a typed decline by id", { timeout: 40000 }, async (t) => {
  const { call, project } = await chosenSession(t);
  const model = (await call("models")).providers.find((p) => p.id === "claude").models[0];
  const thread = await call("send", {
    project, provider: "claude", model: model.id, text: "PARALLEL QUESTIONS",
    effort: model.recommended || model.efforts[0] || "",
  });
  const pending = async (count) => {
    for (let i = 0; i < 100; i++) {
      const cards = (await call("home")).pending.filter((q) => String(q.item.thread_id) === thread);
      if (cards.length === count || i === 99) {
        assert.equal(cards.length, count, "simultaneous questions still waiting");
        return cards.map((q) => q.item.id);
      }
      await delay(50);
    }
  };
  const ids = await pending(5);
  assert.equal(new Set(ids).size, 5);
  const answer = (n, decision, more = {}) => call("answer", { thread, id: ids[n], decision, ...more });
  await answer(4, "decline", { reason: "  use a scratch folder  " });
  // The CLI withdraws ask-1 when it receives the first reply.
  assert.deepEqual(await pending(3), [ids[0], ids[2], ids[3]]);
  for (const n of [1, 4]) await assert.rejects(answer(n, "reply", { answers: { q0: "late" } }), /expired/i);
  await answer(3, "deny");
  await answer(2, "reply", { answers: { q0: "blue" } });
  await answer(0, "reply", { answers: { q0: "green" } });
  await pending(0);
  const status = async () => (await call("thread", { thread })).row.status;
  for (let i = 0; i < 100 && (await status()) !== "done"; i++) await delay(50);
  assert.equal(await status(), "done");
  const messages = (await call("detail", { thread })).messages;
  const events = messages.filter((m) => m.role === "agent").map((m) => JSON.parse(m.body));
  const resolutions = events.filter((e) => e.type === "approval_resolved" && ids.includes(e.id));
  assert.deepEqual(resolutions.map((e) => [e.id, e.decision]).sort(), [
    [ids[0], "allow"], [ids[1], "deny"], [ids[2], "allow"], [ids[3], "deny"], [ids[4], "deny"],
  ].sort());
  const receipts = events.filter((e) => e.type === "text").map((e) => e.delta).join("");
  assert.match(receipts, /received ask-4 deny \[use a scratch folder\]/);
  assert.match(receipts, /received ask-3 deny \[(?!use a scratch folder)[^\]]+\]/);
  assert.match(receipts, /received ask-2 allow \[blue\]/);
  assert.match(receipts, /received ask-0 allow \[green\]/);
  assert.doesNotMatch(receipts, /received ask-1/);
  assert.equal(messages.filter((m) => m.role === "user" && m.body === "use a scratch folder").length, 1);
});

test("a Codex turn's declared phases reach the page as it streams and stay with its stored replies", { timeout: 40000 }, async (t) => {
  const { call, project, events } = await chosenSession(t, ["codex"]);
  const model = (await call("models")).providers.find((p) => p.id === "codex").models[0];
  const thread = await call("send", {
    project, provider: "codex", model: model.id, text: "report then check",
    effort: model.recommended || model.efforts?.[0] || "",
  });
  const status = async () => (await call("thread", { thread })).row.status;
  for (let i = 0; i < 150 && (await status()) !== "done"; i++) await delay(100);
  assert.equal(await status(), "done");
  const declared = (texts) => texts.filter((e) => e.phase).map((e) => [e.delta, e.phase]);
  const live = events.filter((e) => e.topic === "thread://event" && String(e.payload?.thread_id) === thread
    && e.payload.event?.type === "text").map((e) => e.payload.event);
  assert.deepEqual(declared(live), [
    ["- Reading the parser\n", "commentary"], ["- Then the tests", "commentary"],
    ["\n\nThe parser is fixed: ", "partial_answer"], ["the null check was missing.", "partial_answer"],
    ["\n\nChecks passed.", "final_answer"],
  ]);
  // Stored, each reply is one row under its phase (the fake's echo of the prompt, undeclared, leads the first).
  const stored = (await call("detail", { thread })).messages
    .filter((m) => m.role === "agent" && m.kind === "text").map((m) => JSON.parse(m.body));
  assert.deepEqual(stored.map((e) => e.phase), ["commentary", "partial_answer", "final_answer"]);
  assert.ok(stored[0].delta.endsWith("- Reading the parser\n- Then the tests"), stored[0].delta);
  assert.deepEqual(stored.slice(1).map((e) => e.delta),
    ["\n\nThe parser is fixed: the null check was missing.", "\n\nChecks passed."]);
});

test("adjacent Codex messages keep the final answer outside the log live and on reload", { timeout: 40000 }, async (t) => {
  const desktop = new URL("../../../desktop/package.json", import.meta.url);
  const config = process.env.TSX_TSCONFIG_PATH;
  process.env.TSX_TSCONFIG_PATH = fileURLToPath(new URL("tsconfig.json", desktop));
  t.after(() => {
    if (config === undefined) delete process.env.TSX_TSCONFIG_PATH;
    else process.env.TSX_TSCONFIG_PATH = config;
  });
  const tsx = createRequire(desktop)("tsx/cjs/api");
  const { QueryStore } = tsx.require("./src/queries.ts", fileURLToPath(desktop));
  const { workLog } = tsx.require("./src/message.tsx", fileURLToPath(desktop));
  const { call, project, events } = await chosenSession(t, ["codex"]);
  const model = (await call("models")).providers.find((p) => p.id === "codex").models[0];
  for (const text of ["phase when done", "phase when done early first", "phase when done absent first",
    "phase when done early last"]) {
    const thread = await call("send", { project, provider: "codex", model: model.id, text,
      effort: model.recommended || model.efforts?.[0] || "" });
    const status = async () => (await call("thread", { thread })).row.status;
    for (let i = 0; i < 150 && (await status()) !== "done"; i++) await delay(100);
    assert.equal(await status(), "done");
    const store = new QueryStore(call);
    const stream = store.live(thread);
    const stop = stream.subscribe(() => {});
    for (const { topic, payload } of events) {
      if (topic === "thread://event" && String(payload.thread_id) === thread && payload.event.type === "text")
        store.dispatch(topic, payload);
    }
    store.flush();
    const live = stream.getSnapshot();
    stop();
    const { messages } = await call("detail", { thread });
    const rows = messages.filter((m) => m.role === "agent" && m.kind === "text");
    const answer = "\n\nIt is fixed.";
    const views = [workLog([], live.text, { ...live, active: true }), workLog(messages, "")];
    for (const view of views) {
      assert.equal(view.reply.at(-1), answer, text);
      assert.ok(!JSON.stringify(view.log).includes("It is fixed."), text);
      if (!text.includes("absent")) assert.deepEqual(view.reply, [answer], text);
    }
    assert.equal(rows.length, 2);
    assert.deepEqual(JSON.parse(rows[1].body), { type: "text", delta: answer, phase: "final_answer" });
  }
});

// Chat naming also runs the fake CLI and includes the original request in its input.
function turnPrompts(env) {
  return existsSync(env.FAKE_PROMPT_LOG)
    ? readFileSync(env.FAKE_PROMPT_LOG, "utf8").trim().split("\n").filter(Boolean)
      .map(line => JSON.parse(line).text).filter(text => !text.startsWith("Name this chat"))
    : [];
}

test("rapid steers survive a long first follow-up in submission order", { timeout: 60000 }, async (t) => {
  const { call, project, env } = await chosenSession(t);
  const model = (await call("models")).providers.find(p => p.id === "claude").models[0];
  const send = (text, thread_id) => call("send", {
    project, provider: "claude", model: model.id, effort: model.recommended || "", text, thread_id,
  });
  const received = () => turnPrompts(env);
  const waitFor = async (count) => {
    for (let i = 0; i < 150 && received().length < count; i++) await delay(50);
    assert.equal(received().length, count);
  };
  const thread = await send("STREAM 50 40");
  await waitFor(1);
  const release = join(project, "release");
  const start = Date.now();
  for (const label of ["first steer", "second steer"]) {
    await send(`${label}\nSTREAM 500 100 UNTIL ${release}`, thread);
  }
  await waitFor(2);
  t.diagnostic(`first follow-up reached stdin after ${Date.now() - start} ms`);
  // Hold whichever steer won past the former 600 retries at 50 ms each.
  await delay(35000);
  writeFileSync(release, "");
  await waitFor(3);
  t.diagnostic(`second follow-up reached stdin after ${Date.now() - start} ms`);
  assert.match(received()[1], /first steer/);
  assert.match(received()[2], /second steer/);
  assert.deepEqual(await call("queue_list", { thread_id: Number(thread) }), []);
});

async function blockedVersionProbe(t) {
  const { call, project, env, events } = await chosenSession(t);
  const model = (await call("models")).providers.find(p => p.id === "claude").models[0];
  const send = (text, thread_id) => call("send", {
    project, provider: "claude", model: model.id, effort: model.recommended || "", text, thread_id,
  });
  const cli = join(env.SEQUENCE_DEBUG_PROFILE, "bin", "claude");
  const probe = join(project, "probing");
  const release = join(project, "release");
  renameSync(cli, cli + "-fake");
  writeFileSync(cli, `#!/bin/sh
if [ "$1" = --version ]; then
  touch "${probe}"
  while [ ! -f "${release}" ]; do sleep 0.02; done
fi
exec "${cli}-fake" "$@"
`, { mode: 0o755 });
  const thread = await send("STREAM 60 50");
  for (let i = 0; i < 100 && !existsSync(probe); i++) await delay(20);
  assert.ok(existsSync(probe));
  assert.equal((await call("thread", { thread })).row.status, "running");
  return { call, env, events, send, thread, release };
}

test("explicit Stop during the version probe cancels pending desktop steers", { timeout: 20000, skip: process.platform === "win32" }, async (t) => {
  const { call, env, events, send, thread, release } = await blockedVersionProbe(t);
  await send("do not run this", thread);
  await send("draft", thread);
  await send("remove", thread);
  const queue = () => call("queue_list", { thread_id: Number(thread) });
  const [, edited, removed] = await queue();
  await call("queue_edit", { id: edited.id, text: "keep my edit" });
  await call("queue_remove", { id: removed.id });
  await call("stop", { thread });
  writeFileSync(release, "");
  const stopped = () => events.some(e => e.topic === "thread://event" && String(e.payload?.thread_id) === thread
    && e.payload.event?.termination === "stopped");
  for (let i = 0; i < 100 && !stopped(); i++) await delay(50);
  assert.ok(stopped());
  // Allow the worker to wake both on settlement and on its fallback timer.
  await delay(1000);
  assert.deepEqual(turnPrompts(env), []);
  assert.deepEqual((await queue()).map(q => [q.id, q.text]), [[edited.id, "keep my edit"]]);
});

test("explicit Stop with a queued follow-up leaves the other thread running", { timeout: 30000 }, async (t) => {
  // The fewest agent slots any computer gets, the macOS runner's: two chat turns and their two naming CLIs.
  const { call, project, env, events } = await chosenSession(t, ["codex"], { holdInterrupts: true, agentCap: 4 });
  const model = (await call("models")).providers.find(p => p.id === "codex").models[0];
  const send = (text, thread_id) => call("send", {
    project, provider: "codex", model: model.id, effort: model.recommended || "", text, thread_id,
  });
  const thread = await send("first thread hold");
  const other = await send("other thread hold");
  // Prompt logging precedes turn/start's reply. Wait for both turn IDs to be live before steering.
  const started = id => events.some(e => e.topic === "thread://event" && String(e.payload?.thread_id) === id
    && e.payload.event?.type === "text");
  for (let i = 0; i < 150 && !(started(thread) && started(other)); i++) await delay(50);
  assert.ok(started(thread) && started(other), JSON.stringify(events.filter(e => e.topic === "thread://agent_slot")));
  assert.equal(turnPrompts(env).length, 2);
  await send("cancel this steer", thread);
  await send("keep this steer", other);
  // A steer interrupts its turn. Keep both replies pending so neither queue can drain before Stop.
  const interrupts = () => readFileSync(env.FAKE_CODEX_HANDSHAKE, "utf8").split(/\r?\n/)
    .filter(method => method === "turn/interrupt").length;
  for (let i = 0; i < 100 && interrupts() < 2; i++) await delay(10);
  assert.equal(interrupts(), 2);
  const queue = () => call("queue_list", { thread_id: Number(thread) });
  assert.equal((await queue()).length, 1);
  assert.equal((await call("queue_list", { thread_id: Number(other) })).length, 1);
  await call("stop", { thread });
  assert.deepEqual(await queue(), []);
  writeFileSync(env.FAKE_HOLD_UNTIL, "");
  for (let i = 0; i < 150 && !turnPrompts(env).some(p => p.includes("keep this steer")); i++) await delay(50);
  assert.match(turnPrompts(env).join("\n"), /keep this steer/);
  await delay(500);
  assert.equal(turnPrompts(env).length, 3);
  assert.doesNotMatch(turnPrompts(env).join("\n"), /cancel this steer/);
  assert.deepEqual(await queue(), []);
});

test("a steer during the version probe stops only the starting turn", { timeout: 20000, skip: process.platform === "win32" }, async (t) => {
  const { call, env, send, thread, release } = await blockedVersionProbe(t);
  const start = Date.now();
  await send("discard this edit", thread);
  await send("cancel this row", thread);
  const queue = () => call("queue_list", { thread_id: Number(thread) });
  const [edited, removed] = await queue();
  await call("queue_edit", { id: edited.id, text: "leave this queued" });
  await call("queue_remove", { id: removed.id });
  await send("use the blue button", thread);
  writeFileSync(release, "");
  for (let i = 0; i < 150 && !turnPrompts(env).length; i++) await delay(50);
  t.diagnostic(`first stdin after steer in ${Date.now() - start} ms`);
  assert.match(turnPrompts(env)[0], /use the blue button/);
  assert.deepEqual((await queue()).map(q => [q.id, q.text]), [[edited.id, "leave this queued"]]);
});

test("two identical messages sent at once while the turn runs each run once", { timeout: 60000 }, async (t) => {
  const { call, project, env } = await chosenSession(t);
  const model = (await call("models")).providers.find((p) => p.id === "claude").models[0];
  const send = (text, thread) => call("send", {
    project, provider: "claude", model: model.id, thread_id: thread,
    effort: model.recommended || model.efforts[0] || "", text,
  });
  const thread = await send("STREAM 60 50");
  const status = async () => (await call("thread", { thread })).row.status;
  for (let i = 0; i < 100 && (await status()) !== "running"; i++) await delay(50);
  assert.equal(await status(), "running");
  // Both are queued and steered by their own rows: neither claims the other's, and neither is left behind.
  await Promise.all([send("Same words", thread), send("Same words", thread)]);
  const asked = async () =>
    (await call("detail", { thread })).messages.filter((m) => m.role === "user" && m.body.includes("Same words")).length;
  for (let i = 0; i < 300 && (await asked()) < 2; i++) await delay(100);
  assert.equal(await asked(), 2, "each message ran as a turn of its own");
  for (let i = 0; i < 100 && (await call("queue_list", { thread_id: Number(thread) })).length; i++) await delay(100);
  assert.deepEqual(await call("queue_list", { thread_id: Number(thread) }), [], "nothing is left queued");
  for (let i = 0; i < 100 && (await status()) === "running"; i++) await delay(100);
  assert.equal(await status(), "done");
  await delay(1000);
  assert.equal(await asked(), 2, "and neither ran twice");
  assert.deepEqual((await call("detail", { thread })).messages.filter((m) => m.kind === "error"), []);
  const received = readFileSync(env.FAKE_PROMPT_LOG, "utf8").trim().split("\n").map((line) => JSON.parse(line));
  assert.equal(received.filter((p) => p.text.includes("Same words")).length, 2, "the CLI received both steers");
});

test("Stop ends a turn whose CLI is stuck in a command and never answers the interrupt", { timeout: 40000 }, async (t) => {
  const { call, project, events } = await chosenSession(t);
  const model = (await call("models")).providers.find((p) => p.id === "claude").models[0];
  const thread = await call("send", {
    project, provider: "claude", model: model.id,
    effort: model.recommended || model.efforts[0] || "", text: "STUCK",
  });
  const status = async () => (await call("thread", { thread })).row.status;
  const said = () => events.some((e) => e.topic === "thread://event" && String(e.payload?.thread_id) === thread
    && e.payload.event?.type === "step");
  for (let i = 0; i < 200 && !said(); i++) await delay(50);
  assert.ok(said(), "the turn is inside its command");
  await call("stop", { thread });
  const stopped = () => events.some((e) => e.topic === "thread://event" && String(e.payload?.thread_id) === thread
    && e.payload.event?.type === "exit" && e.payload.event.termination === "stopped");
  for (let i = 0; i < 100 && !stopped(); i++) await delay(50);
  assert.ok(stopped(), "the views hear a stopped exit within 5 s");
  for (let i = 0; i < 100 && (await status()) === "running"; i++) await delay(50);
  assert.notEqual(await status(), "running", "the thread is not left running");
});

test("new threads use the model title, survive archive and preserve manual names", async (t) => {
  const { call, events, project } = await chosenSession(t);
  const model = (await call("models")).providers.find((p) => p.id === "claude").models[0];
  const send = (text, thread_id) => call("send", {
    thread_id, project, provider: "claude", model: model.id,
    effort: model.recommended || model.efforts[0] || "", text,
  });
  const thread = await send("Hello, can you fix the login redirect on the settings page");
  const renamed = () => events.some((e) =>
    e.topic === "thread://renamed" && String(e.payload.thread_id) === thread &&
    e.payload.title === "Fix login redirect settings");
  for (let i = 0; i < 100 && !renamed(); i++) await delay(50);
  assert.ok(renamed());
  const title = "Fix login redirect settings";
  assert.equal((await call("thread", { thread })).row.title, title);
  await call("action", { thread, action: "Archive" });
  assert.deepEqual(await call("archived_threads"), [{ id: thread, title }]);
  assert.equal(await call("restore_thread", { thread }), true);
  assert.deepEqual(await call("archived_threads"), []);
  await assert.rejects(call("always_allow", { thread, id: "expired" }), /expired/);
  const blank = await send("Can you fix the login redirect on the settings page", " ");
  for (let i = 0; i < 100 && !events.some((e) =>
    e.topic === "thread://renamed" && String(e.payload.thread_id) === blank); i++) await delay(50);
  assert.equal((await call("thread", { thread: blank })).row.title, title);
  const home = await call("home");
  assert.equal(home.workbench.threads.find((row) => row.id === blank)?.title, title);
  const second = await send("Can you test the settings page on mobile?");
  await call("action", { thread: second, action: { Rename: "Manual name" } });
  await delay(1000);
  assert.equal((await call("thread", { thread: second })).row.title, "Manual name");
});

test("skill edits round-trip paused instructions and refuse stale or unlisted files", async (t) => {
  const { call, project } = await session(t);
  const { dir } = await call("skill_create", {
    name: "Review patch", description: "Check a patch", scope: "project", project,
  });
  const spec = { project, dir, scope: "project" };
  await call("skill_set_enabled", { ...spec, enabled: false });
  const previous = await call("skill_text", spec);
  const text = previous.replace("Write the steps the agent should follow here.", "Review the diff.");
  assert.notEqual(previous, text);
  await call("skill_save", { ...spec, previous, text });
  assert.equal(await call("skill_text", spec), text);
  await assert.rejects(call("skill_save", { ...spec, previous, text }), /changed/);
  await assert.rejects(call("skill_text", { ...spec, dir: ".." }));
  await assert.rejects(call("skill_save", { ...spec, scope: "sequence", previous, text }));
  const linked = join(project, ".claude", "skills", "linked");
  symlinkSync(join(project, ".claude", "skills-off", dir), linked,
    process.platform === "win32" ? "junction" : "dir");
  await assert.rejects(call("skill_text", { ...spec, dir: "linked" }));
  await call("skill_remove", spec);
  await assert.rejects(call("skill_text", spec));
});

test("Teach exports a new personal skill exclusively and appends a project rule", async (t) => {
  const { call, project, env } = await session(t);
  const spec = { scope: "user", dir: "check-order", create: true,
    text: "---\nname: check-order\ndescription: Check an order.\n---\n\n# Check an order\n" };
  for (const dir of ["../escape", "a/b", "a\\b", "con", "a\n"]) {
    await assert.rejects(call("skill_save", { ...spec, dir }), /slug/i);
  }
  await call("skill_save", spec);
  const path = join(env.HOME, ".claude", "skills", spec.dir, "SKILL.md");
  assert.equal(readFileSync(path, "utf8"), spec.text);
  await assert.rejects(call("skill_save", { ...spec, text: spec.text + "Do something else." }), /exists/i);
  assert.equal(readFileSync(path, "utf8"), spec.text);
  const linked = join(env.HOME, ".claude", "skills", "linked");
  symlinkSync(project, linked, process.platform === "win32" ? "junction" : "dir");
  await assert.rejects(call("skill_save", { ...spec, dir: "linked", text: spec.text.replace("name: check-order", "name: linked") }), /exists/i);
  assert.equal(existsSync(join(project, "SKILL.md")), false);

  const rulePath = join(project, "AGENTS.md");
  writeFileSync(rulePath, "# Existing rules\n\n- Keep this.\n");
  const rule = { path: "AGENTS.md", project, text: "## Browser flow: check-order\n\n1. Open the orders page.\n", append: true };
  await call("rules_save", rule);
  await call("rules_save", rule);
  assert.equal(readFileSync(rulePath, "utf8"), "# Existing rules\n\n- Keep this.\n\n" + rule.text);
  await assert.rejects(call("rules_save", { ...rule, project: join(env.HOME, "unregistered") }), /project/i);
  await call("project", { path: env.SEQUENCE_DATA, name: "Private folder" });
  await assert.rejects(call("rules_save", { ...rule, project: env.SEQUENCE_DATA }), /own settings/i);
  assert.equal(existsSync(join(env.SEQUENCE_DATA, "AGENTS.md")), false);
  const alias = join(env.HOME, "outside.md");
  linkSync(rulePath, alias);
  await assert.rejects(call("rules_save", { ...rule, text: rule.text + "Another step.\n" }), /link/i);
  assert.equal(readFileSync(alias, "utf8"), "# Existing rules\n\n- Keep this.\n\n" + rule.text);
});

test("Teach resolves an export from the stored thread folder", async (t) => {
  const { call, project } = await chosenSession(t);
  const model = (await call("models")).providers.find((p) => p.id === "claude").models[0];
  const thread = await call("send", {
    project, provider: "claude", model: model.id, effort: model.recommended || model.efforts[0] || "",
    text: "Review the orders page.",
  });
  await call("rules_save", { thread, path: "AGENTS.md", text: "Check orders.", append: true });
  assert.equal(readFileSync(join(project, "AGENTS.md"), "utf8"), "Check orders.\n");
});

test("Teach refuses a registered project reached through a linked parent", async (t) => {
  const { call, project, env } = await session(t);
  const linked = join(env.HOME, "linked");
  symlinkSync(project, linked, process.platform === "win32" ? "junction" : "dir");
  await call("project", { path: linked, name: "Linked folder" });
  await assert.rejects(call("rules_save", { project: linked, path: "AGENTS.md", text: "Check orders.", append: true }), /link|reparse/i);
  assert.equal(existsSync(join(project, "AGENTS.md")), false);
});

test("a new Pilot greets once, keeps its mark and supports a local folder override", async (t) => {
  const { call, project, env } = await session(t);
  const mark = { family: "lines", lines: 3, angle: 0, colour: 9, bot: { preset: "orb" } };
  const draft = { name: "Finch", agent: "claude", mark };
  const { id } = await call("pilot", { draft });
  const dm = () => call("dm", { id });
  const thread = String((await dm()).thread_id);
  const messages = async () => (await call("detail", { thread })).messages;
  const [hello] = await messages();
  assert.equal(hello?.role, "agent");
  assert.equal(hello.kind, "text");
  assert.match(hello.body, /Finch/);
  assert.equal(existsSync(env.FAKE_PROMPT_LOG), false);
  assert.equal((await call("home")).pilots.find(p => p.id === id).mark.colour, 9);
  await assert.rejects(call("pilot", { id, draft, project: env.HOME }), /own settings/);
  await call("pilot", { id, draft, project });
  assert.equal((await dm()).project, project);
  await call("pilot", { id, draft, project: null });
  assert.equal((await dm()).project, null);
  assert.deepEqual(await messages(), [hello]);
  assert.equal(await call("teammate_remove", { id }), true);
  assert.equal(await call("teammate_remove", { id }), false);
  assert.deepEqual(await messages(), [hello]);
});

// Let the fake CLI finish before the Windows cleanup hook removes its working folder.
async function waitForPilotReply(call, thread) {
  for (let i = 0; i < 200; i++) {
    const { messages } = await call("detail", { thread });
    if (messages.filter(m => m.role === "agent" && m.kind === "text").length >= 2) return;
    await delay(50);
  }
  assert.fail("The Pilot did not reply after its greeting");
}

test("first Pilot message without a project runs in a safe workspace with the full identity", async (t) => {
  const { call, env } = await chosenSession(t);
  const draft = { name: "Finch", agent: "claude", role: "Review changes.\n\nExplain each risk and always cite the affected file." };
  const { id } = await call("pilot", { draft });
  const thread = String((await call("dm", { id })).thread_id);
  await call("message", { thread, pilot: id, text: "What can you help with?" });
  await waitForPilotReply(call, thread);
  const first = path => JSON.parse(readFileSync(path, "utf8").split("\n")[0]);
  const { cwd } = first(env.FAKE_SPAWN_LOG);
  // The home directory itself holds Nova settings and cannot be a run folder.
  assert.equal(realpathSync(cwd), realpathSync(join(env.HOME, "Nova Workspace")));
  assert.ok(first(env.FAKE_PROMPT_LOG).text.includes(draft.role));
  assert.equal((await call("dm", { id })).project, null);
});

test("a Pilot's explicit folder takes priority over the active project", async (t) => {
  const { call, project, env } = await chosenSession(t);
  const other = mkdtempSync(join(tmpdir(), "seq-other-"));
  t.after(() => rmSync(other, { recursive: true, force: true }));
  const draft = { name: "Finch", agent: "claude" };
  const { id } = await call("pilot", { draft, project });
  const thread = String((await call("dm", { id })).thread_id);
  // Use a separate non-protected folder as the active project: DM message now rejects env.HOME (which holds app settings).
  await call("message", { thread, pilot: id, text: "Review the project", project: other });
  await waitForPilotReply(call, thread);
  const { cwd } = JSON.parse(readFileSync(env.FAKE_SPAWN_LOG, "utf8").split("\n")[0]);
  assert.equal(realpathSync(cwd), realpathSync(project));
});

test("Pilot identity keeps its paragraphs through create and edit", async (t) => {
  const { call } = await session(t);
  const draft = { name: "Finch", agent: "claude", role: "Review changes.\n\n" + "Check for broken links. ".repeat(65).trim() };
  const saved = await call("pilot", { draft });
  assert.equal(saved.role, draft.role);
  draft.role += "\nAsk before publishing.";
  assert.equal((await call("pilot", { id: saved.id, draft })).role, draft.role);
});

test("channel roster keeps pending invitations separate from joined Pilots", async (t) => {
  const { call, events } = await session(t);
  const chat_id = "n" + (await call("channel", { name: "Studio" }));
  const members = () => call("chat_members", { chat_id });
  assert.deepEqual(
    (await members()).map((m) => m.id),
    ["me"],
  );
  assert.equal(
    await call("chat_add_teammate", { chat_id, teammate_id: "missing" }),
    null,
  );
  const pilot = await call("pilot", {
    draft: { name: "Editor", agent: "claude", role: "Proofreader" },
  });
  const added = await call("chat_add_teammate", {
    chat_id,
    teammate_id: pilot.id,
  });
  assert.equal(added.kind, "agent");
  assert.equal(added.name, "Editor");
  assert.deepEqual((await call("detail", { thread: chat_id.slice(1) })).members, await members());
  const notified = () =>
    events.some(
      (e) => e.topic === "chats://members" && e.payload.chat_id === chat_id,
    );
  for (let i = 0; i < 100 && !notified(); i++) await delay(10);
  assert.ok(notified());
  await call("chat_invite_person", {
    chat_id,
    member: { id: "guest", name: "Guest", kind: "person" },
  });
  const waiting = await call("chat_invites", { chat_id });
  assert.deepEqual(
    waiting.map((invite) => invite.member_id),
    ["guest"],
  );
  assert.deepEqual(
    (await members()).map((m) => m.id).sort(),
    ["me", added.id].sort(),
  );
});

test("research catalog, install, toggle and verification cross the desktop bridge", async (t) => {
  const { call, project } = await session(t);
  const dir = "deep-research";
  const skill = (await call("skills", { project })).find((s) => s.dir === dir);
  assert.equal(skill.scope, "sequence");
  const spec = { project, scope: "user", dir };
  assert.equal((await call("skills_import", { ...spec, source: "sequence" })).enabled, true);
  for (const enabled of [false, true]) {
    await call("skill_set_enabled", { ...spec, enabled });
    const copy = (await call("skills", { project })).find((s) => s.dir === dir && s.scope === "user");
    assert.equal(copy.enabled, enabled);
  }
  const { catalog } = await call("tools");
  const local = catalog.find((r) => r.known.id === "local-firecrawl");
  assert.equal(local.known.auth, "local");
  assert.equal(local.known.url, "http://127.0.0.1:3000/mcp");
  assert.equal(local.state, "available");
  const witness = await call("witness_distinguish", { cases: [[0, 1, true, false]] });
  const probe = await call("witness_choose", { witness, choice: "right", when: "test", preserve: [], within_ms: 5 });
  const verify = { probe, out: false, before: {}, after: {}, elapsed_ms: 5 };
  assert.equal(await call("witness_verify", verify), true);
  assert.equal(await call("witness_verify", { ...verify, elapsed_ms: 6 }), false);
  const snapshot = (code) => ({ argv: [process.execPath, "-e", "process.exit(" + code + ")"] });
  const brief = await call("parallax_investigate", { working: snapshot(0), broken: snapshot(1), budget: 8 });
  assert.equal(brief.working.code, 0);
  assert.equal(brief.broken.code, 1);
  assert.equal(await call("parallax_replay", brief.probe), false);
  await assert.rejects(call("witness_verify", brief.probe));
});

test("PR panel, job log and one engine-held merge round trip through desktop IPC", async (t) => {
  const { call, env, project, events } = await chosenSession(t);
  const root = env.SEQUENCE_DEBUG_PROFILE;
  const world = join(root, "pr.json");
  const fake = resolve("tests/fixtures/fake-bins/fake-gh-pr");
  const url = "https://github.com/acme/shop/pull/9";
  const head = "a".repeat(40);
  const job = "https://github.com/acme/shop/actions/runs/7/job/100";
  writeFileSync(world, JSON.stringify({
    view: { number: 9, url, state: "OPEN", headRefOid: head, headRefName: "cart", baseRefName: "main",
      mergeable: "MERGEABLE", mergeStateStatus: "CLEAN", isCrossRepository: false,
      headRepositoryOwner: { login: "acme" }, headRepository: { name: "shop" },
      statusCheckRollup: [{ name: "build", status: "COMPLETED", conclusion: "SUCCESS", detailsUrl: job }] },
    graphql: { data: { repository: { squashMergeAllowed: true, viewerDefaultMergeMethod: "SQUASH", deleteBranchOnMerge: false,
      pullRequest: { reviews: { nodes: [] }, reviewThreads: { nodes: [] }, participants: { nodes: [] } } } } },
    logs: { 100: "build complete" },
  }));
  if (process.platform === "win32") {
    writeFileSync(join(root, "bin", "gh.cmd"), `@echo off\r\npython "${fake}" "${world}" %*\r\n`);
  } else {
    writeFileSync(join(root, "bin", "gh"), `#!/bin/sh\nexec python3 "${fake}" "${world}" "$@"\n`, { mode: 0o755 });
  }
  const model = (await call("models")).providers.find((p) => p.id === "claude").models[0];
  const thread_id = Number(await call("send", {
    project, provider: "claude", model: model.id, effort: model.recommended || model.efforts[0] || "",
    text: "Review the cart.", worktree: false,
  }));
  await assert.rejects(call("thread_pr_panel", { thread: thread_id }));
  const panel = await call("thread_pr_panel", { thread_id });
  assert.equal(panel.status.url, url);
  assert.equal(panel.status.head_sha, head);
  assert.equal(panel.status.cross_repo, false);
  assert.equal(panel.status.mergeability, "ready");
  assert.deepEqual(panel.status.check_rows, [{ name: "build", state: "pass", url: job }]);
  assert.deepEqual(panel.detail, {
    threads: [], reviews: [], participants: [], method: "squash", methods: ["squash"], delete_branch: false, queued: false, merge_queue: false,
  });
  assert.equal(panel.watch.watching, false);
  assert.deepEqual(panel.merge, {
    state: "idle", url, head, can_merge: true, method: "squash", methods: ["squash"], delete_branch: false, merge_queue: false,
    boot_id: panel.merge.boot_id, rev: panel.merge.rev,
  });
  assert.match(panel.merge.boot_id, /^.+$/);
  assert.ok(Number.isInteger(panel.merge.rev) && panel.merge.rev > 0, "the merge view carries the book's revision");
  assert.deepEqual(await call("pr_check_log", { thread_id, url: job }), { log: "build complete" });
  const merges = () => readFileSync(world + ".log", "utf8").split(/\r?\n/).filter((l) => l.startsWith("pr merge"));
  // An older client's merge, with no branch choice made against the repository default, never reaches GitHub.
  await assert.rejects(call("pr_merge", { thread_id, url, head, base: "main", method: "squash" }));
  assert.deepEqual(merges(), []);
  const ask = { thread_id, url, head, base: "main", method: "squash", delete_branch: false, delete_branch_default: false };
  const started = await call("pr_merge", ask);
  assert.equal(started.state, "merging");
  assert.equal(started.boot_id, panel.merge.boot_id);
  assert.ok(started.rev > panel.merge.rev);
  let merge;
  for (let i = 0; i < 100 && merge?.state !== "merged"; i++) {
    await new Promise((r) => setTimeout(r, 100));
    merge = (await call("thread_pr_panel", { thread_id })).merge;
  }
  assert.equal(merge.state, "merged");
  assert.equal(merge.boot_id, started.boot_id);
  assert.ok(merge.rev > started.rev);
  assert.equal((await call("pr_merge", ask)).state, "merged", "a second ask answers the same state");
  assert.deepEqual(merges(), [`pr merge ${url} --squash --match-head-commit ${head}`]);
  // A panel read can see merged while the background confirmation is still starting gh on Windows.
  const confirmed = () => events.some(e => e.topic === "thread://pr_merge" && e.payload.merge.state === "merged");
  for (let i = 0; i < 100 && !confirmed(); i++) await delay(50);
  assert.ok(confirmed(), "the background merge finished before closing the bridge");
  assert.equal((await call("thread_pr_panel", { thread_id })).status.state, "merged");
});

test("every desktop IPC method has a TypeScript contract and a Rust handler", () => {
  const read = (path) => readFileSync(new URL(path, import.meta.url), "utf8");
  const handlers = (code) =>
    new Set(
      [
        ...code.matchAll(
          /^        ("[\w.]+"(?: \| "[\w.]+")*)[ \n]+(?:if .+ )?=>/gm,
        ),
      ].flatMap((m) => m[1].split(" | ").map(JSON.parse)),
    );
  const contracts = (code) =>
    new Set([...code.matchAll(/^  "?([\w.]+)"?:\s*\[/gm)].map((m) => m[1]));
  assert.deepEqual(
    handlers('        "one" | "two" => {}\n            "inner" => 42'),
    new Set(["one", "two"]),
  );
  assert.deepEqual(
    contracts('  "terminal.open": [NoArgs,null];\n    other: []'),
    new Set(["terminal.open"]),
  );
  const rpc = read("../../../desktop/src/api.ts")
    .split("export interface DesktopRpc {")[1]
    .split("\n}")[0];
  // rpc.rs hands every `actions.*` call to actions.rs, whose own match arms are its `dispatch`.
  const actions = read("../src/actions.rs").split("\npub fn dispatch(")[1].split("\n}\n")[0];
  assert.deepEqual(
    [...handlers(actions)].sort(),
    ["actions.list", "actions.output", "actions.run", "actions.stop"],
  );
  // host.rs hands every `phone.*` call to phone.rs, whose match arms sit eight columns deeper.
  const phone = read("../src/phone.rs").split("    pub fn call(")[1].split("\n    }\n")[0].replaceAll("\n        ", "\n");
  assert.deepEqual(
    [...handlers(phone)].sort(),
    ["phone.answer", "phone.code", "phone.code_close", "phone.forget", "phone.set", "phone.status"],
  );
  // And every `computers.*` call to computers.rs.
  const computers = read("../src/computers.rs").split("    pub async fn call(")[1].split("\n    }\n")[0].replaceAll("\n    ", "\n");
  assert.deepEqual(
    [...handlers(computers)].sort(),
    ["computers.add", "computers.cancel", "computers.confirm", "computers.devices", "computers.forget", "computers.list", "computers.rename"],
  );
  const rust = ["rpc", "engine", "terminal", "preview"]
    .map((name) => read("../src/" + name + ".rs"))
    .concat(actions, phone, computers)
    .join("\n");
  for (const name of ["history.list", "history.import", "history.batches", "history.undo"]) assert.ok(handlers(rust).has(name), name);
  // Window subscriptions run in socket order before dispatch. Count exact method branches in Window, not test
  // clients, method prefixes or unrelated string comparisons.
  const socketHandlers = (code) =>
    [...code.matchAll(/^\s*if method == "([\w.]+)" \{/gm)].map((m) => m[1]);
  assert.deepEqual(
    socketHandlers('  if method == "one" {\n  if method.starts_with("two.") {\n  if name == "three" {'),
    ["one"],
  );
  const run = read("../src/main.rs").split("\nimpl Window {")[1].split("\n}\n")[0];
  assert.deepEqual(contracts(rpc), new Set([...handlers(rust), ...socketHandlers(run)]));
});

test("the socket accepts window watch changes and rejects invalid subscriptions", async (t) => {
  const { call } = await session(t);
  const watch = (threads) => call("watch_threads", { threads });
  assert.equal(typeof await watch(["1", "2"]), "boolean");
  await assert.rejects(watch(["1", "2", "3"]), /up to two threads/);
  await assert.rejects(watch(["0"]), /Invalid thread/);
  await assert.rejects(watch([1]), /Invalid thread/);
  assert.equal(await watch([]), true);
});

test("the Connect contract is typed and dispatched", async (t) => {
  const api = readFileSync("desktop/src/api.ts", "utf8");
  const { call } = await session(t);
  assert.equal((await call("connect.status")).signed_in, false);
  assert.deepEqual(await call("connect.machines"), []);
  await assert.rejects(call("connect.port_forward", {key:"invalid", port:80}), /port|machine|sign in/i);
  await assert.rejects(call("connect.admit", {key:"invalid", code:"0000 0000 0000 0000 0000 0000"}), /key|code|sign in/i);
  await assert.rejects(call("connect.revoke", { key: "invalid" }), /key/i);
  await assert.rejects(call("connect.allow", { key: "invalid" }), /key/i);
  await assert.rejects(call("connect.handoff", {key:"invalid", thread:"1"}), /key|computer|sign in/i);
  await assert.rejects(call("connect.update", {key:"invalid", version:"0.3.3"}), /key|computer|sign in/i);
  await assert.rejects(call("connect.ping", { key: "invalid" }), /key|computer|sign in/i);
  // Add a device: only a computer already in the account shows an invite, Allow needs one open, and the new computer
  // takes only an Add a device link. Cancel with nothing open is still an answer.
  await assert.rejects(call("connect.invite_start"), /already in your account/);
  await assert.rejects(call("connect.invite_allow", { key: "ab".repeat(32) }), /Start Add a device/);
  await assert.rejects(call("connect.invite_join", { link: "https://connect.example/join" }), /not an Add a device link/);
  assert.equal(await call("connect.invite_cancel"), null);
  for (const name of ["status", "signin_start", "signin_poll", "signin_cancel", "machines", "admit", "allow", "revoke", "port_forward", "handoff", "update", "ping",
    "invite_start", "invite_cancel", "invite_allow", "invite_join"]) {
    assert.ok(api.includes('"connect.' + name + '"'), name);
  }
});

async function pendingRegistry(t, maxReads = Infinity, onRequest = () => {}) {
  const { createServer } = await import("node:http");
  const { generateKeyPairSync, createPublicKey, verify } = await import("node:crypto");
  const grant = randomBytes(32).toString("hex");
  const sessionId = randomBytes(32).toString("hex");
  const nonce = randomBytes(32).toString("hex");
  const person = { id: "p-test", email: "inbox@example.com", created_at: 1 };
  const key = generateKeyPairSync("ed25519").publicKey.export({ type: "spki", format: "der" }).subarray(-32).toString("hex");
  // Another computer waiting too: its code is on its own screen, never in this one's rows.
  const other = generateKeyPairSync("ed25519").publicKey.export({ type: "spki", format: "der" }).subarray(-32).toString("hex");
  const rows = [{ key, name: "Air", state: "active", attested_at: 1, added_at: 1, person_id: person.id },
    { key: other, name: "Mini", state: "pending", attested_at: 1, added_at: 1, person_id: person.id }];
  let reads = 0;
  let signed = false;
  const server = createServer(async (req, res) => {
    let data = "";
    for await (const chunk of req) data += chunk;
    const body = JSON.parse(data || "{}");
    const send = (v, code = 200) => { res.writeHead(code); res.end(JSON.stringify(v)); };
    if (req.url === "/v1/signin/google/client") return send({ client_id: "app" });
    if (req.url === "/v1/signin/code" && body.email === person.email) return send({}, 204);
    if (req.url === "/v1/signin" && body.email === person.email && body.code === grant)
      return send({ person, session: sessionId });
    if (req.url === "/v1/signin/google" && body.credential === grant)
      return send({ person, session: sessionId });
    if (req.url === "/v1/signin/github/device")
      return send({ user_code: "ABCD-EFGH", verification_uri: "https://github.com/login/device", device_code: grant, interval: 1, expires_in: 90 });
    if (req.url === "/v1/signin/github/poll" && body.device_code === grant) {
      await onRequest("poll");
      return send({ person, session: sessionId });
    }
    if (req.headers.authorization !== "Bearer " + sessionId) return send({}, 401);
    if (req.url === "/v1/signout") return send({}, 204);
    if (req.url === "/v1/session") return ++reads <= maxReads ? send({ person, machine: null }) : send({}, 401);
    if (req.url === "/v1/nonce" && body.purpose === "register") {
      await onRequest("nonce");
      return send({ nonce });
    }
    if (req.url === "/v1/machines" && req.method === "GET") {
      await onRequest("lookup");
      return send({ machines: rows });
    }
    if (req.url === "/v1/machines" && req.method === "POST") {
      await onRequest("register");
      const a = body.attestation;
      const pub = createPublicKey({ key: { kty: "OKP", crv: "Ed25519", x: Buffer.from(a.key, "hex").toString("base64url") }, format: "jwk" });
      const fields = [person.id, a.key, a.name, a.at, "register", nonce].join("\0");
      signed = verify(null, Buffer.from("seq-id/v2/machine\n" + fields), pub, Buffer.from(a.sig, "hex"));
      rows.push({ ...rows[0], key: a.key, name: a.name, state: "pending" });
      return send(rows.at(-1));
    }
    send({}, 400);
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => server.close());
  return {
    url: "http://127.0.0.1:" + server.address().port,
    grant, sessionId, nonce, person,
    registrations: () => rows.length - 2,
    signed: () => signed,
    reads: () => reads,
  };
}

for (const stage of ["poll", "lookup", "nonce"]) for (const action of ["cancel", "sign out", "restart"]) {
  test(`Connect ignores GitHub success after ${action} during ${stage}`, { timeout: 20000 }, async (t) => {
    let entered, release;
    const started = new Promise(resolve => { entered = resolve; });
    const held = new Promise(resolve => { release = resolve; });
    const registry = await pendingRegistry(t, Infinity, step => {
      if (step === stage) { entered(); return held; }
    });
    const { call, events } = await session(t, registry.url);
    const start = () => call("connect.signin_start", { provider: "github" });
    const signed = () => events.some(e => e.topic === "account://changed" && e.payload.signed_in);
    const { attempt } = await start();
    await delay(1050);
    const poll = call("connect.signin_poll", { attempt }).catch(error => error);
    await started;
    let retry;
    // Release a blocked reader even on regression, so a late registration is observable.
    let blocked = false;
    const fallback = setTimeout(() => { blocked = true; release(); }, 2000);
    try {
      if (action === "restart") retry = await start();
      else if (action === "sign out") await call("account_signout");
      else assert.equal(await call("connect.signin_cancel", { attempt }), null);
    } finally {
      clearTimeout(fallback);
      release();
    }
    const stale = await poll;
    assert.equal(registry.registrations(), 0);
    assert.equal(signed(), false);
    assert.equal((await call("connect.status")).signed_in, false);
    assert.equal(registry.reads(), 0);
    assert.match(stale.message, /cancelled/i);
    assert.equal(blocked, false);

    retry ??= await start();
    assert.notEqual(retry.attempt, attempt);
    await call("connect.signin_cancel", { attempt });
    await assert.rejects(call("connect.signin_poll", { attempt }), /cancelled/i);
    await assert.rejects(call("connect.signin_poll"), /attempt/i);
    await delay(1050);
    const fresh = await call("connect.signin_poll", { attempt: retry.attempt });
    assert.equal(fresh.status.signed_in, true);
    assert.ok(registry.signed());
    assert.equal(registry.registrations(), 1);
    assert.ok(signed());
    await call("connect.signin_cancel", { attempt: retry.attempt });
    assert.equal((await call("connect.status")).signed_in, true);
  });
}

test("Connect cancels prepared GitHub enrollment without disturbing an existing session", async t => {
  const registry = await pendingRegistry(t);
  const { call, events } = await session(t, registry.url);
  await call("connect.signin_start", { provider: "email", email: registry.person.email });
  await call("connect.signin_poll", { code: registry.grant });
  const reads = registry.reads();
  const { attempt } = await call("connect.signin_start", { provider: "github" });
  const commit = () => call("connect.signin_poll", { attempt, phase: "commit" });
  await assert.rejects(commit(), /not ready/i);
  await delay(1050);
  assert.deepEqual(await call("connect.signin_poll", { attempt, phase: "prepare" }),
    { pending: true, ready: true, interval: 0 });
  await call("connect.signin_cancel", { attempt });
  await assert.rejects(commit(), /cancelled/i);
  assert.equal(registry.registrations(), 1);
  assert.equal(registry.reads(), reads);
  assert.equal(events.filter(e => e.topic === "account://changed" && e.payload.signed_in).length, 1);
  assert.equal((await call("connect.status")).signed_in, true);
});

test("Connect refuses a prepared GitHub session after switching registries", async t => {
  const registry = await pendingRegistry(t);
  const other = await pendingRegistry(t);
  const { call } = await session(t);
  await call("account_set_url", { url: registry.url });
  const { attempt } = await call("connect.signin_start", { provider: "github" });
  await delay(1050);
  assert.equal((await call("connect.signin_poll", { attempt, phase: "prepare" })).ready, true);
  await call("account_set_url", { url: other.url });
  await assert.rejects(call("connect.signin_poll", { attempt, phase: "commit" }), /cancelled/i);
  assert.equal(registry.registrations(), 0);
  assert.equal(other.registrations(), 0);
  assert.equal((await call("connect.status")).signed_in, false);
});

test("Connect sign-out waits for a committed GitHub registration then drops the session", async t => {
  let entered, release;
  const started = new Promise(resolve => { entered = resolve; });
  const held = new Promise(resolve => { release = resolve; });
  const registry = await pendingRegistry(t, Infinity, step => {
    if (step === "register") { entered(); return held; }
  });
  const { call } = await session(t, registry.url);
  const { attempt } = await call("connect.signin_start", { provider: "github" });
  await delay(1050);
  const ready = await call("connect.signin_poll", { attempt, phase: "prepare" });
  assert.equal(ready.ready, true);
  assert.equal(registry.registrations(), 0);
  const commit = call("connect.signin_poll", { attempt, phase: "commit" });
  await started;
  const logout = call("account_signout");
  try {
    assert.equal(await Promise.race([logout.then(() => "early"), delay(100).then(() => "waiting")]), "waiting");
  } finally {
    release();
  }
  assert.equal((await commit).status.signed_in, true);
  await logout;
  assert.equal(registry.registrations(), 1);
  assert.equal((await call("connect.status")).signed_in, false);
});

for (const provider of ["github", "google", "email"]) {
  test("Connect enrolls a pending computer over " + provider, { timeout: 20000 }, async (t) => {
    const registry = await pendingRegistry(t);
    const { call, events } = await session(t, registry.url);
    const { grant, sessionId, person } = registry;
    const params = provider === "email" ? { provider, email: person.email } : { provider };
    const challenge = await call("connect.signin_start", params);
    assert.equal(challenge.provider, provider);
    if (provider === "github") {
      assert.equal((await call("connect.signin_poll", { attempt: challenge.attempt })).pending, true);
      await delay(1050);
    }
    const input = provider === "google" ? { credential: grant } : provider === "email" ? { code: grant } : { attempt: challenge.attempt };
    const result = await call("connect.signin_poll", input);
    assert.equal(result.pending, false);
    assert.ok(registry.signed());
    assert.equal(result.status.machine.state, "Pending");
    assert.equal(result.status.person.email, person.email);
    assert.equal(result.status.bound, false);
    assert.equal(result.status.online_count, 0);
    const fleet = await call("connect.machines");
    assert.equal(fleet.length, 3);
    // This computer shows its 96-bit code; the other waiting computer's row carries none to click through.
    const mine = fleet.find((m) => m.this);
    assert.match(mine.fingerprint, /^([0-9a-f]{4} ){5}[0-9a-f]{4}$/);
    assert.equal(result.status.machine.fingerprint, mine.fingerprint);
    assert.ok(!("fingerprint" in fleet.find((m) => m.name === "Mini")));
    assert.match(fleet.find((m) => m.name === "Air").fingerprint, /^([0-9a-f]{4} ){5}[0-9a-f]{4}$/);
    const { key, fingerprint } = mine;
    // A wrong, short or missing code fails closed before the registry is asked anything.
    const wrong = (fingerprint[0] === "0" ? "1" : "0") + fingerprint.slice(1);
    const reads = registry.reads();
    for (const code of [wrong, fingerprint.slice(0, 14), ""])
      await assert.rejects(call("connect.admit", { key, code }), /code/i);
    await assert.rejects(call("connect.admit", { key }), /code/i);
    assert.equal(registry.reads(), reads);
    // The right code, however it was typed, passes the check and reaches admission, which this pending
    // computer cannot give.
    await assert.rejects(call("connect.admit", { key, code: fingerprint.replaceAll(" ", "").toUpperCase() }),
      /active computer/);
    const visible = JSON.stringify({ challenge, result, fleet, events });
    assert.ok(![grant, sessionId, registry.nonce].some((v) => visible.includes(v)));
  });
}

test("headless Connect registers a fresh proof and stops when the pending session ends", { timeout: 20000 }, async (t) => {
  const world = mkdtempSync(join(tmpdir(), "nova-connect-"));
  const env = makeWorld({ world, evidence: join(world, "proof") }, { env: [] }, fileURLToPath(import.meta.url));
  const registry = await pendingRegistry(t, 1);
  const { grant, sessionId, nonce } = registry;
  env.SEQUENCE_ID_URL = registry.url;
  const child = spawn(resolve("target/debug/seq-bridge"), ["connect"], { env, windowsHide: true });
  t.after(() => {
    child.kill();
    rmSync(world, { recursive: true, force: true, maxRetries: 5 });
  });
  let output = "";
  for (const pipe of [child.stdout, child.stderr]) pipe.on("data", (b) => { output += b; });
  const [code] = await once(child, "close");
  assert.equal(code, 1);
  assert.ok(registry.signed());
  assert.equal(registry.reads(), 2);
  assert.match(output, /github.com\/login\/device and enter ABCD-EFGH/);
  assert.match(output, /Verification code: ([0-9a-f]{4} ){5}[0-9a-f]{4}\n/);
  assert.match(output, /type this code on a computer this account already trusts/);
  assert.match(output, /Waiting for approval/);
  assert.doesNotMatch(output, /Serving sealed/);
  assert.ok(![grant, sessionId, nonce].some((value) => output.includes(value)));
});

test("project history pages by vendor, seals selected messages and ignores stale or forged paths", async (t) => {
  const { call, env, project, events } = await session(t);
  const claude = join(env.HOME, ".claude", "projects", "sample");
  const codex = join(env.HOME, ".codex", "sessions", "2026", "12", "09");
  const other = join(env.HOME, "Library Demo");
  for (const dir of [claude, codex, other]) mkdirSync(dir, { recursive: true });
  const fixture = (name, path) => readFileSync(resolve("tests/fixtures/sessions/bring-" + name + ".jsonl"), "utf8")
    .replace('"FOLDER"', JSON.stringify(path));
  const text = fixture("claude", project);
  for (let i = 0; i < 201; i++) {
    const id = String(i).padStart(8, "0") + "-5566-7788-9900-aabbccddeeff";
    writeFileSync(join(claude, id + ".jsonl"), text.replace("a1223344", id.slice(0,8)));
  }
  writeFileSync(join(codex, "rollout-test.jsonl"), fixture("codex", other));
  writeFileSync(join(codex, "rollout-copy.jsonl"), fixture("codex", other));
  writeFileSync(join(codex, "rollout-old.jsonl"), fixture("codex", join(other, "gone")).replace("b1223344", "c1223344"));
  writeFileSync(join(codex, "unrelated.jsonl"), fixture("codex", project).replace("b1223344", "d1223344"));
  const first = await call("history.list");
  assert.equal(first.more, true);
  assert.equal(first.items.length, 201);
  const picked = first.items.find(r => r.path === other);
  assert.equal(picked.key, "codex:b1223344-5566-7788-9900-aabbccddeeff");
  const rest = await call("history.list", { seen: first.items.map(r => r.key) });
  assert.equal(rest.items.length, 1);
  assert.equal(rest.more, false);
  assert.equal(rest.items[0].path, project);
  assert.equal((await call("history.import", { items: [{...picked, path: project}] })).added, 0);
  const result = await call("history.import", { items: [picked] });
  assert.equal(result.added, 1);
  assert.ok(events.some(e => e.topic === "history://progress" && e.payload.done === 1));
  const home = await call("home");
  assert.ok(home.projects.some(p => p.path === other));
  assert.equal(home.workbench.threads.length, 1);
  const row = home.workbench.threads[0];
  assert.equal(row.folder, other);
  assert.equal(row.title, "Check the preview markup");
  const detail = await call("detail", { thread: row.id });
  assert.deepEqual(detail.imported, {provider:"codex",model:"gpt-5.4",folder:other});
  assert.equal(detail.messages.length, 2);
  assert.match(detail.messages[1].body, /<img/);
  await assert.rejects(call("send", {thread_id:row.id,text:"no", model:"", effort:""}), /read-only/);
  assert.equal((await call("history.import", { items: [picked] })).added, 0);
  assert.equal((await call("history.import", { items: rest.items })).added, 1);
  const fresh = await call("history.list");
  assert.equal(fresh.items.length, 200);
  assert.equal(fresh.more, false);
  assert.ok(fresh.items.every(i => i.key !== picked.key && i.key !== rest.items[0].key));
  const again = await call("home");
  assert.equal(again.workbench.threads.length, 2);
  assert.equal(again.projects.filter(p => p.path === project).length, 1);
  const second = again.workbench.threads.find(r => r.title === "Search empty states");
  assert.deepEqual((await call("detail", { thread:second.id })).imported, {provider:"claude",model:"claude-sonnet-4-5",folder:project});
});

function logs(env) {
  const claude = join(env.HOME, ".claude", "projects", "import");
  const codex = join(env.HOME, ".codex", "sessions", "2026", "12", "09");
  for (const dir of [claude, codex]) mkdirSync(dir, { recursive: true });
  return (vendor, folder, id, n, transform = text => text) => {
    const file = vendor === "claude"
      ? join(claude, String(n).padStart(8,"0") + "-5566-7788-9900-aabbccddeeff.jsonl")
      : join(codex, "rollout-" + n + ".jsonl");
    const text = readFileSync(resolve("tests/fixtures/sessions/bring-" + vendor + ".jsonl"), "utf8")
      .replace('"FOLDER"', JSON.stringify(folder)).replace(/[ab]1223344-5566-7788-9900-aabbccddeeff/, id);
    writeFileSync(file, transform(text));
    return file;
  };
}

test("project history excludes Nova sessions and its worktrees even on a stale selection", async t => {
  const { call, env, project } = await chosenSession(t, ["claude", "codex"]);
  const put = logs(env);
  put("claude", project, "claude-s1", 1);
  put("codex", project, "thr_1", 2);
  put("codex", project, "other", 3);
  const stale = (await call("history.list")).items.filter(i => !i.key.endsWith(":other"));
  assert.equal(stale.length, 2);
  for (const provider of ["claude","codex"]) {
    const model = (await call("models")).providers.find(p => p.id === provider).models[0];
    const thread = await call("send", { project, provider, model: model.id,
      effort: model.recommended || model.efforts[0] || "", text: "Check project" });
    const replied = async () => (await call("detail", {thread})).messages.some(m => m.role === "agent");
    for (let i = 0; i < 150 && !await replied(); i++) await delay(100);
    assert.ok(await replied(), provider);
  }
  const tree = join(env.SEQUENCE_DATA,"worktrees","repo","feature");
  mkdirSync(tree,{recursive:true});
  put("claude",tree,"unrecorded",4);
  assert.deepEqual((await call("history.list")).items.map(i => i.key), ["codex:other"]);
  assert.equal((await call("history.import", {items: stale})).added, 0);
});

test("project history rejects unsafe metadata, pins the first rollout identity and skips seen files", async t => {
  const { call, env, project } = await session(t);
  const put = logs(env);
  for (const [i, path] of ["relative", "//remote/share", "\\\\server\\x", project + "\n"].entries())
    put("codex",path,"unsafe" + i,i);
  for (const [i, id] of ["x".repeat(129),"bad/part",""].entries()) put("codex",project,id,10+i);
  const file = put("codex",project,"a".repeat(128),20, text => text + JSON.stringify({
    type:"session_meta",payload:{id:"later",cwd:env.HOME}
  })+"\n");
  const {items} = await call("history.list");
  assert.deepEqual(items.map(i => i.key), ["codex:"+"a".repeat(128)]);
  assert.equal((await call("history.import",{items:[items[0], items[0]]})).added,1);
  assert.equal((await call("home")).workbench.threads[0].folder,project);
  writeFileSync(file, "gone");
  put("codex",project,"new",21);
  assert.deepEqual((await call("history.list",{seen:["codex:rollout-21"]})).items,[]);
});

test("project history marks sensitive roots and counts only oversized transcripts", async t => {
  const { call, env, project } = await session(t);
  const put = logs(env);
  const roots = [(await import("node:path")).parse(project).root,env.HOME,join(env.HOME,".claude"),join(env.HOME,".codex")];
  roots.forEach((path,i) => put("codex",path,"special"+i,i));
  put("codex",project,"normal",7);
  const {truncateSync} = await import("node:fs");
  truncateSync(put("codex",project,"large",8),32*1024*1024+1);
  const page = await call("history.list");
  assert.equal(page.oversized,1);
  assert.deepEqual(page.items.filter(i => i.sensitive).map(i=>i.path).sort(),roots.sort());
  assert.equal(page.items.length,5);
});

test("project history undo removes one batch and only its new project, then permits reimport", async t => {
  const { call, env, project } = await session(t);
  const put = logs(env);
  const other = join(env.HOME, "Atlas");
  mkdirSync(other);
  put("codex",other,"one",1);
  put("claude",project,"two",2);
  const {items} = await call("history.list");
  const result = await call("history.import",{items:[...items,...items]});
  assert.deepEqual([result.added,result.failed,result.skipped],[2,0,0]);
  put("codex",project,"three",3);
  const second = await call("history.import",{items:(await call("history.list")).items});
  assert.deepEqual((await call("history.batches")).map(b=>b.count),[1,2]);
  assert.equal((await call("history.undo",{batch:result.batch})).removed,2);
  assert.equal((await call("history.undo",{batch:result.batch})).removed,0);
  const home = await call("home");
  assert.deepEqual(home.projects.map(p=>p.path),[project]);
  assert.deepEqual(home.workbench.threads.map(t=>t.id),[second.thread]);
  assert.equal((await call("history.list")).items.length,2);
  assert.equal((await call("history.import",{items})).added,2);
});

async function databaseSession(t, profile = "") {
  // Node runs after hooks in registration order. Windows cannot remove the world with SQLite still open.
  let db;
  t.after(() => db?.close());
  const world = await session(t, "", false, { profile });
  const { DatabaseSync } = await import("node:sqlite");
  db = new DatabaseSync(join(world.env.SEQUENCE_DEBUG_PROFILE, "app", "sequence.db"));
  return { ...world, db };
}

test("output_file dispatches HTML chip actions in a protected app profile", async (t) => {
  const { call, project, db } = await databaseSession(t, "app.sequence.next");
  db.exec("PRAGMA busy_timeout=5000");
  const thread = String(db.prepare(
    "INSERT INTO threads(title,agent,project,created_at,updated_at) VALUES('Pages','claude',?,1,1)",
  ).run(project).lastInsertRowid);
  const content = "<!doctype html><h1>Benchmark</h1>";
  const digest = createHash("sha256").update(content).digest("hex");
  const page = (path, truncated = false, hash = digest) => ({
    thread, artifact_id: db.prepare(
      "INSERT INTO artifacts(thread_id,key,version,title,path,kind,language,content,size,sha256,truncated,created_at) VALUES(?,?,1,'Site benchmark',?,'html','html',?,?,?,?,1)",
    ).run(thread, path, path, content, content.length, hash, Number(truncated)).lastInsertRowid,
  });
  const { outputAction } = createRequire(import.meta.url)("../../../desktop/preview.cjs");
  const file = join(project, "Site benchmark.html");
  writeFileSync(file, content);
  const cases = [["relative", "Site benchmark.html"], ["absolute", file], ["published", ""], ["retained", "gone.html"]];
  // The Rust publisher records the verbatim drive path returned by canonicalize on Windows.
  if (process.platform === "win32") cases.push(["canonical drive", toNamespacedPath(file)]);
  for (const [name, path] of cases) {
    await t.test(name, async () => {
      const ref = page(path);
      const found = await call("output_file", ref);
      const stored = !path || path === "gone.html";
      assert.equal(!!found.stored, stored);
      assert.equal(found.opens, false);
      assert.equal(readFileSync(found.path, "utf8"), content);
      if (!stored) assert.equal(found.path, file);
      else {
        assert.equal(statSync(found.path).mode & 0o222, 0);
        await assert.rejects(call("file_locate", { thread, path: found.path }));
      }
      const sent = [];
      const os = {
        platform: "win32", shell: { showItemInFolder: p => sent.push(["show", p]) },
        clipboard: { writeText: p => sent.push(["path", p]) }, copyFile: p => sent.push(["copy", p]),
      };
      const act = action => outputAction(ref, action, undefined, call, os);
      assert.deepEqual(await act("look"), stored ? { stored: true } : { path: file });
      assert.deepEqual(await act("apps"), []);
      await assert.rejects(act("with"), /Cannot open/);
      for (const action of ["show", "copy", "path"]) await act(action);
      assert.deepEqual(sent, ["show", "copy", "path"].map(action => [action, found.path]));
    });
  }
  for (const ref of [page("cut.html", true), page("bad.html", false, "a".repeat(64))])
    await assert.rejects(call("output_file", ref), /incomplete/);
  for (const path of ["../gone.html", join(project, "..", "gone.html"), ".ssh/gone.html", "gone.cmd",
    "\\\\?\\UNC\\host\\share\\page.html", "\\\\?\\GLOBALROOT\\page.html", "\\\\.\\C:\\page.html",
    "C:relative.html", "page:ads.html", file + ":stream", "\\\\host\\share\\test.html", "//host/share/test.html"])
    await assert.rejects(call("output_file", page(path)));
  const elsewhere = join(project, "..", "elsewhere");
  mkdirSync(elsewhere);
  symlinkSync(elsewhere, join(project, "redirect"), "junction");
  await assert.rejects(call("output_file", page("redirect/gone.html")));
  db.prepare("INSERT INTO sync_thread_owner(id,device) VALUES(?,?)").run(thread, "Studio");
  await assert.rejects(call("output_file", page("remote.html")), /another computer/);
});

test("output_file resolves only this local thread's stored artifact or file widget", async (t) => {
  const { call, project, env, db } = await databaseSession(t);
  db.exec("PRAGMA busy_timeout=5000");
  const add = () => String(db.prepare("INSERT INTO threads(title,agent,project,created_at,updated_at) VALUES('Draft','claude',?,1,1)").run(project).lastInsertRowid);
  const thread = add(), other = add();
  const widget = (path, role = "assistant") => db.prepare(
    "INSERT INTO messages(thread_id,role,kind,body,created_at) VALUES(?,?,'widget',?,1)",
  ).run(thread, role, JSON.stringify({ type: "widget", kind: "file", data: { path } })).lastInsertRowid;
  const artifact = (path) => db.prepare(
    "INSERT INTO artifacts(thread_id,key,version,title,path,kind,language,content,created_at) VALUES(?,?,1,'Notes',?,'markdown','markdown','Draft',1)",
  ).run(thread, path, path).lastInsertRowid;
  const lookup = (spec) => call("output_file", { thread, ...spec });
  const file = join(project, "notes.md");
  writeFileSync(file, "Draft");
  // The rejection must precede any filesystem lookup (no remote path is contacted by this test).
  if (process.platform !== "win32") {
    for (const name of ["C:notes.md", "C:/notes.md", "C:\\notes.md", "\\\\host\\share\\notes.md", "//host/share/notes.md", "\\/host/share/notes.md"])
      await assert.rejects(lookup({ message_id: widget(name) }), /No such output in this thread/);
  }
  const message_id = widget("notes.md"), artifact_id = artifact("notes.md");
  for (const spec of [{ message_id }, { artifact_id }]) {
    const found = await lookup(spec);
    assert.equal(found.path, file);
    assert.equal(found.root, project);
    assert.equal(found.opens, true);
    await assert.rejects(lookup({ ...spec, thread: other }));
    await assert.rejects(lookup({ ...spec, path: "unrelated.md" }));
  }
  if (process.platform === "darwin") {
    const bundle = join(project, "Editor.app");
    mkdirSync(bundle);
    const app = await lookup({ artifact_id: artifact("Editor.app") });
    assert.equal(app.path, bundle);
    assert.equal(app.opens, false);
    const owned = join(env.SEQUENCE_DATA, "worktree");
    mkdirSync(join(owned, "Preview.app"), { recursive: true });
    db.prepare("UPDATE threads SET worktree=? WHERE id=?").run(owned, thread);
    assert.equal((await lookup({ artifact_id: artifact("Preview.app") })).path, join(owned, "Preview.app"));
    db.prepare("UPDATE threads SET worktree=NULL WHERE id=?").run(thread);
    symlinkSync(project, join(project, "Alias.app"));
    await assert.rejects(lookup({ artifact_id: artifact("Alias.app") }));
  }
  const stored = artifact("");
  const saved = await lookup({ artifact_id: stored });
  assert.equal(readFileSync(saved.path, "utf8"), "Draft");
  assert.equal(saved.opens, true);
  assert.equal(saved.stored, true);
  assert.equal((await lookup({ artifact_id: stored })).path, saved.path);
  if (process.platform !== "win32") assert.equal(statSync(saved.path).mode & 0o777, 0o400);
  else assert.equal(statSync(saved.path).mode & 0o222, 0);
  // An editor may replace even a read-only export. Keep those edits and materialize the original again.
  chmodSync(saved.path, 0o600);
  writeFileSync(saved.path, "Other");
  chmodSync(saved.path, 0o400);
  const fresh = await lookup({ artifact_id: stored });
  assert.notEqual(fresh.root, saved.root);
  assert.equal(readFileSync(fresh.path, "utf8"), "Draft");
  assert.equal((await lookup({ artifact_id: stored })).path, fresh.path);
  assert.equal(readFileSync(saved.path, "utf8"), "Other");
  const tree = join(project, "..", "writing");
  mkdirSync(tree);
  db.prepare("UPDATE threads SET worktree=? WHERE id=?").run(tree, thread);
  await assert.rejects(lookup({ artifact_id }));
  writeFileSync(join(tree, "notes.md"), "Tree");
  assert.equal((await lookup({ artifact_id })).path, join(tree, "notes.md"));
  db.prepare("UPDATE threads SET worktree=NULL WHERE id=?").run(thread);
  await assert.rejects(lookup({ message_id, artifact_id }));
  await assert.rejects(lookup({ message_id: widget("notes.md", "user") }));
  await assert.rejects(lookup({ path: "notes.md", project }));
  const outside = join(project, "..", "outside.md");
  writeFileSync(outside, "Private");
  for (const path of ["../outside.md", outside, "sub/../notes.md", "sub\\..\\notes.md", "missing.md"])
    await assert.rejects(lookup({ message_id: widget(path) }));
  if (process.platform !== "win32") {
    symlinkSync(outside, join(project, "escape.md"));
    await assert.rejects(lookup({ artifact_id: artifact("escape.md") }));
  }
  db.prepare("INSERT INTO sync_thread_owner(id,device) VALUES(?,?)").run(thread, "Studio");
  await assert.rejects(lookup({ artifact_id: stored }));
  await assert.rejects(lookup({ message_id }));
});

test("output_handler_roots includes projects, other worktrees and the application stores", async (t) => {
  const { call, project, env, db } = await databaseSession(t);
  const store = join(env.SEQUENCE_DEBUG_PROFILE, "app");
  const other = join(project, "..", "other"), tree = join(project, "..", "tree");
  db.prepare("INSERT INTO threads(title,agent,project,worktree,created_at,updated_at) VALUES('Other','claude',?,?,1,1)").run(other, tree);
  const roots = await call("output_handler_roots");
  for (const path of [project, other, tree, store, env.SEQUENCE_DATA]) assert.ok(roots.includes(path), path);
});

test("project history excludes pre-upgrade resume records without usage, including parked seats", async t => {
  const { call, env, project, db } = await databaseSession(t);
  const put = logs(env);
  put("claude", project, "fork", 1);
  put("codex", project, "parked", 2);
  put("codex", project, "other", 3);
  const stale = (await call("history.list")).items.filter(item => item.key !== "codex:other");
  assert.equal(stale.length, 2);
  const id = db.prepare("INSERT INTO threads(title,agent,created_at,updated_at) VALUES('Fork','claude',1,1)").run().lastInsertRowid;
  const save = db.prepare("INSERT INTO app_kv(key,value) VALUES(?,?)");
  save.run("resume." + id, ["claude","default",project,"config","fork"].join("\t"));
  save.run("resume." + id + ".codex:work", ["codex","work",project,"config","parked"].join("\t"));
  assert.deepEqual((await call("history.list")).items.map(i => i.key), ["codex:other"]);
  assert.equal((await call("history.import", {items: stale})).added, 0);
});

test("project history rejects a selected folder redirected to a CLI home", async t => {
  const { call, env, project } = await session(t);
  const link = join(env.HOME, "alias");
  symlinkSync(project, link, "junction");
  logs(env)("codex", link, "alias", 1);
  const { items } = await call("history.list");
  assert.equal(items[0].sensitive, false);
  unlinkSync(link);
  symlinkSync(join(env.HOME, ".claude"), link, "junction");
  const result = await call("history.import", {items});
  assert.deepEqual([result.added, result.failed], [0, 1]);
  const fresh = await call("history.list");
  assert.equal(fresh.items[0].sensitive, true);
  assert.equal((await call("history.import", {items: fresh.items})).added, 1);
});

test("project history marks imported sidebar rows and only reports omitted messages above 2000", async t => {
  const { call, env, project } = await session(t);
  const put = logs(env);
  for (const size of [2000, 2001]) {
    put("claude", project, "long" + size, size, text => {
      const row = JSON.parse(text.split("\n")[0]);
      return Array.from({length:size}, (_, i) => {
        row.message.content = "Message " + i;
        return JSON.stringify(row);
      }).join("\n") + "\n";
    });
    const {thread} = await call("history.import", {items:(await call("history.list")).items});
    const detail = await call("detail", {thread});
    assert.equal(detail.messages.length, 2000);
    assert.equal(detail.messages[0].body, "Message " + (size - 2000));
    assert.equal(!!detail.imported.truncated, size > 2000);
  }
  const rows = (await call("home")).workbench.threads;
  assert.equal(rows.length, 2);
  assert.ok(rows.every(row => row.imported === true));
});

test("project history stores one canonical project even if an alias moves after import", async t => {
  const { call, env, project } = await session(t);
  const link = join(env.HOME, "workspace-link");
  symlinkSync(project, link, "junction");
  const put = logs(env);
  put("claude", link, "indirect", 1);
  put("codex", project, "direct", 2);
  const {items} = await call("history.list");
  assert.equal(items.length, 2);
  assert.equal(new Set(items.map(i => i.resolved)).size, 1);
  assert.equal((await call("history.import",{items})).added, 2);
  unlinkSync(link);
  symlinkSync(join(env.HOME, ".claude"), link, "junction");
  const home = await call("home");
  assert.deepEqual(home.projects.map(p => p.path), [project]);
  assert.deepEqual(home.workbench.threads.map(r => r.folder), [project, project]);
});

test("project history detail keeps the saved folder of an archived import", async t => {
  const { call, env } = await session(t);
  const folder = join(env.HOME, "Library");
  mkdirSync(folder);
  const alias = join(env.HOME, "library-link");
  symlinkSync(folder, alias, "junction");
  logs(env)("claude", alias, "archived", 1);
  const { items } = await call("history.list");
  const { thread } = await call("history.import", { items });
  await call("action", { thread, action: "Archive" });
  const home = await call("home");
  assert.equal(home.projects.length, 2);
  assert.equal(home.workbench.threads.length, 0);
  assert.equal((await call("archived_threads"))[0].id, thread);
  assert.equal((await call("detail", { thread })).imported.folder, folder);
});

test("project history requires a fresh selection when a CLI home moves onto a project", async t => {
  const { call, env, project } = await session(t);
  logs(env)("codex", project, "ordinary", 1);
  const { items } = await call("history.list");
  assert.equal(items[0].sensitive, false);
  const home = join(env.HOME, ".claude");
  renameSync(home, join(env.HOME, "previous-claude"));
  symlinkSync(project, home, "junction");
  const result = await call("history.import", { items });
  assert.deepEqual([result.added, result.failed], [0, 1]);
  assert.equal((await call("home")).workbench.threads.length, 0);
  const fresh = await call("history.list");
  assert.equal(fresh.items[0].resolved, items[0].resolved);
  assert.equal(fresh.items[0].sensitive, true);
  assert.equal((await call("history.import", { items: fresh.items })).added, 1);
});
