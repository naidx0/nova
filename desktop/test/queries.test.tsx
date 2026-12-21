import assert from "node:assert/strict";
import { test } from "node:test";
import { QueryStore } from "../src/queries";
import type { Data } from "../src/api";

const tick = () => new Promise<void>((resolve) => setImmediate(resolve));
const listen = () => {};
const snapshot = (thread: string, body: string) => ({
  detail: { thread_id: thread, turn_started_at_ms: null }, messages: [{ body }],
});
function fixture() {
  const reads: string[] = [];
  const frames: (() => void)[] = [];
  const store = new QueryStore(async (method, params) => {
    reads.push(method + (params.thread ? "/" + params.thread : ""));
    return snapshot(params.thread, "stored");
  });
  const watch = (method: string, thread?: string) => store.query(method, { thread }).subscribe(listen);
  const event = (thread_id: number, type: string, delta?: string) =>
    store.dispatch("thread://event", { thread_id, event: { type, delta } }, (fn) => frames.push(fn));
  return { store, reads, watch, event, frames };
}

test("a declared phase sorts live text: a new phase starts a reply, a mark names only the words right before it", () => {
  const { store } = fixture();
  const send = (event: Data) => store.dispatch("thread://event", { thread_id: 1, event });
  const live = store.live("1");
  const stop = live.subscribe(listen);
  const now = () => {
    store.flush();
    const { text, breaks, phases } = live.getSnapshot()!;
    return { text, breaks, phases };
  };
  // Codex: every delta carries its message's phase, so its answer right after its narration is a reply of its own.
  send({ type: "text", delta: "Reading.", phase: "commentary" });
  send({ type: "text", delta: " More.", phase: "commentary" });
  send({ type: "text", delta: "\n\nFixed.", phase: "final_answer" });
  assert.deepEqual(now(), { text: "Reading. More.\n\nFixed.", breaks: [14], phases: ["commentary", "final_answer"] });
  send({ type: "done" });
  // Claude: its words come undeclared, and a mark with no words names them once the response shows what it was.
  send({ type: "text", delta: "Looking." });
  send({ type: "text", delta: "", phase: "commentary" });
  send({ type: "step", id: "t1" });
  send({ type: "text", delta: "", phase: "final_answer" });
  send({ type: "text", delta: "Empty." });
  assert.deepEqual(now(), { text: "Looking.Empty.", breaks: [8], phases: ["commentary"] });
  send({ type: "text", delta: "", phase: "final_answer" });
  assert.deepEqual(now(), { text: "Looking.Empty.", breaks: [8], phases: ["commentary", "final_answer"] });
  stop();
});

test("a tool finishing after text does not start a new paragraph, but another call does", () => {
  const { store, event } = fixture();
  const step = (id: string) => store.dispatch("thread://event", { thread_id: 1, event: { type: "step", id } });
  const live = store.live("1");
  const stop = live.subscribe(listen);
  step("c1");
  event(1, "text", "First ");
  store.flush();
  step("c1");
  event(1, "text", "second");
  step("c2");
  event(1, "text", "Next");
  store.flush();
  assert.deepEqual(live.getSnapshot()?.breaks, [12]);
  event(1, "done");
  event(1, "text", "New");
  step("c1");
  event(1, "text", "turn");
  store.flush();
  assert.deepEqual(live.getSnapshot()?.breaks, [3]);
  stop();
});

test("live boundaries survive frame batching and clear on a new turn", () => {
  const { store, event, frames } = fixture();
  const live = store.live("1");
  const stop = live.subscribe(listen);
  event(1, "text", "one");
  event(1, "step");
  event(1, "step");
  event(1, "text", "two");
  event(2, "text", "elsewhere");
  frames.shift()!();
  assert.deepEqual(live.getSnapshot()?.breaks, [3]);
  assert.equal(store.live("2").getSnapshot()?.breaks, undefined);
  event(1, "widget");
  event(1, "text", "three");
  event(1, "thinking");
  event(1, "text", "four");
  event(1, "done");
  assert.equal(live.getSnapshot()?.text, "onetwothreefour");
  assert.deepEqual(live.getSnapshot()?.breaks, [3, 6, 11]);
  event(1, "text", "new answer");
  frames.shift()!();
  assert.equal(live.getSnapshot()?.breaks, undefined);
  stop();
});

test("1,000 deltas are local, a background message burst only reconciles its own thread and sidebar", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { store, reads, watch, event, frames } = fixture();
  watch("home");
  watch("remote_jobs");
  for (const method of ["branch", "changes", "access", "detail"]) watch(method, "1");
  watch("detail", "2");
  await tick();
  assert.deepEqual(reads.splice(0), ["home", "remote_jobs", "branch/1", "changes/1", "access/1", "detail/1", "detail/2"]);
  for (let i = 0; i < 500; i++) {
    event(1, "text", "a");
    event(2, "text", "b");
  }
  assert.equal(frames.length, 1);
  frames.shift()!();
  t.mock.timers.tick(2000);
  assert.deepEqual(reads, []);
  assert.equal(store.live("1").getSnapshot()?.text, "a".repeat(500));
  assert.equal(store.live("2").getSnapshot()?.text, "b".repeat(500));
  for (let i = 0; i < 150; i++) {
    event(2, "text", "c");
    store.dispatch("thread://messages", { thread_id: 2 });
  }
  t.mock.timers.tick(2000);
  await tick();
  assert.deepEqual(reads.sort(), ["detail/2", "home"]);
  store.refresh();
  assert.equal(reads.filter((r) => r === "changes/1").length, 1);
});

test("an approval bypasses paused frames and pending message timers", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { store, reads, watch, event, frames } = fixture();
  watch("home");
  watch("detail", "1");
  watch("detail", "2");
  await tick();
  reads.length = 0;
  event(2, "text", "waiting");
  store.dispatch("thread://messages", { thread_id: 2 });
  event(2, "approval");
  assert.deepEqual(reads.sort(), ["detail/2", "home"]);
  assert.equal(frames.length, 1);
  await tick();
  t.mock.timers.tick(2000);
  assert.equal(reads.length, 2);
});

function delayed() {
  const answers: { thread: string; resolve: (data: Data) => void; reject: (e: Error) => void }[] = [];
  const store = new QueryStore((_, { thread }) => new Promise<Data>((resolve, reject) =>
    answers.push({ thread, resolve, reject })));
  return { answers, store, detail: (thread: string) => store.query("detail", { thread }) };
}

test("one flight per complete key, one trailing read, obsolete responses cannot publish", async () => {
  const { store, answers, detail } = delayed();
  const a = detail("1"), b = detail("2");
  const seen: unknown[] = [];
  a.subscribe(() => seen.push(a.getSnapshot()?.data));
  detail("1").subscribe(listen);
  b.subscribe(listen);
  for (let i = 0; i < 50; i++) store.refresh(["detail"], "1");
  assert.equal(answers.length, 2);
  answers[1].resolve(snapshot("2", "other"));
  answers[0].resolve(snapshot("1", "obsolete"));
  await tick();
  assert.equal(answers.length, 3);
  assert.deepEqual(seen, []);
  assert.equal(answers[2].thread, "1");
  answers[2].resolve(snapshot("1", "latest"));
  await tick();
  assert.deepEqual(seen, [snapshot("1", "latest")]);
  assert.deepEqual(b.getSnapshot()?.data, snapshot("2", "other"));
  assert.equal(answers.length, 3);
});

test("A to B to A has A on the first render, even with B pending, then reconciles", async () => {
  const { answers, detail } = delayed();
  const leave = detail("1").subscribe(listen);
  answers[0].resolve(snapshot("1", "warm"));
  await tick();
  leave();
  const away = detail("2").subscribe(listen);
  assert.equal(detail("2").getSnapshot(), undefined);
  away();
  const back = detail("1");
  assert.deepEqual(back.getSnapshot()?.data, snapshot("1", "warm"));
  back.subscribe(listen);
  assert.equal(answers.length, 3);
  answers[2].resolve(snapshot("1", "updated"));
  answers[1].resolve(snapshot("2", "late"));
  await tick();
  assert.deepEqual(back.getSnapshot()?.data, snapshot("1", "updated"));
});

test("sync fences a detached read, and reconnect cannot show a previous session's detail", async () => {
  const { store, answers, detail } = delayed();
  const query = detail("1");
  const off = query.subscribe(listen);
  answers[0].resolve(snapshot("1", "warm"));
  await tick();
  query.refresh();
  off();
  store.dispatch("threads://synced");
  query.subscribe(listen);
  answers[1].resolve(snapshot("1", "before sync"));
  await tick();
  assert.equal(query.getSnapshot(), undefined);
  assert.equal(answers.length, 3);
  answers[2].resolve(snapshot("1", "synced"));
  await tick();
  assert.deepEqual(query.getSnapshot()?.data, snapshot("1", "synced"));
  store.dispatch("offline");
  assert.equal(query.getSnapshot(), undefined);
  store.dispatch("online");
  answers[3].resolve(snapshot("1", "reconnected"));
  await tick();
  assert.deepEqual(query.getSnapshot()?.data, snapshot("1", "reconnected"));
  store.dispatch("account://changed", { signed_in: false });
  assert.equal(query.getSnapshot(), undefined);
});

test("archive and delete prevent an outstanding read from repopulating the cache, even on immediate reopen", async () => {
  for (const topic of ["thread://archived", "thread://deleted"]) {
    const { store, answers, detail } = delayed();
    const a = detail("1");
    const off = a.subscribe(listen);
    store.dispatch(topic, { thread_id: 1 });
    off();
    store.dispatch("thread://archived", { thread_id: 1, archived: false });
    a.subscribe(listen);
    answers[0].resolve(snapshot("1", "obsolete"));
    await tick();
    assert.equal(a.getSnapshot(), undefined);
    assert.equal(answers.length, 2);
    answers[1].resolve(snapshot("1", "restored"));
    await tick();
    assert.deepEqual(a.getSnapshot()?.data, snapshot("1", "restored"));
  }
});

test("the delete RPC has no bridge event and evicts only on success", async () => {
  let deleted = false;
  Object.assign(globalThis, {
    matchMedia: () => ({ matches: false }),
    window: { nova: { call: async (method: string) => method === "thread_delete" ? deleted : snapshot("1", "stored") } },
  });
  const { queries, rpc } = await import("../src/api");
  const a = queries.query("detail", { thread: "1" });
  const leave = a.subscribe(listen);
  await tick();
  leave();
  assert.equal(await rpc("thread_delete", { thread_id: 1 }), false);
  assert.ok(a.getSnapshot());
  deleted = true;
  assert.equal(await rpc("thread_delete", { thread_id: 1 }), true);
  assert.equal(a.getSnapshot(), undefined);
});

test("a step overtakes a slow progress timer and approval does not wait for either", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { store, watch, event, reads } = fixture();
  watch("detail", "1");
  watch("home");
  await tick();
  reads.length = 0;
  event(1, "text", "hello");
  store.dispatch("thread://messages", { thread_id: 1 });
  event(1, "step");
  t.mock.timers.tick(100);
  assert.deepEqual(reads, ["detail/1"]);
  await tick();
  event(1, "approval");
  assert.deepEqual(reads, ["detail/1", "detail/1", "home"]);
});

test("a delayed Stop before the first delta cannot finish the next turn", async () => {
  const { store, answers, detail } = delayed();
  detail("1").subscribe(listen);
  store.live("1").subscribe(listen);
  const stop = store.turn("1");
  store.dispatch("thread://event", { thread_id: 1, event: { type: "exit" } });
  store.dispatch("thread://event", { thread_id: 1, event: { type: "text", delta: "new" } });
  assert.equal(store.finish("1", stop), false);
  store.flush();
  answers[0].resolve(snapshot("1", "old"));
  await tick();
  answers[1].resolve(snapshot("1", "old"));
  await tick();
  assert.equal(store.live("1").getSnapshot()?.text, "new");
});

test("a final read flushes the last frame, survives errors and cannot clear a newer turn", async () => {
  const { answers, store, detail } = delayed();
  detail("1").subscribe(listen);
  const live = store.live("1");
  live.subscribe(listen);
  const event = (type: string, delta?: string) => store.dispatch("thread://event", { thread_id: 1, event: { type, delta } });
  event("text", "first");
  event("done");
  assert.equal(live.getSnapshot()?.text, "first");
  answers[0].resolve(snapshot("1", "before"));
  await tick();
  assert.equal(live.getSnapshot()?.text, "first");
  const stopped = store.turn("1");
  event("text", "next");
  store.flush();
  answers[1].resolve(snapshot("1", "first"));
  await tick();
  assert.equal(store.finish("1", stopped), false);
  assert.equal(live.getSnapshot()?.text, "next");
  assert.equal(answers.length, 2);
  event("exit");
  answers[2].reject(new Error("disconnected"));
  await tick();
  assert.equal(live.getSnapshot()?.text, "next");
  store.refresh();
  answers[3].resolve({ detail: { thread_id: "1", turn_started_at_ms: 100 } });
  await tick();
  assert.equal(live.getSnapshot()?.text, "next");
  store.refresh();
  answers[4].resolve(snapshot("1", "next"));
  await tick();
  assert.equal(live.getSnapshot(), undefined);
  event("text", "stopped");
  store.finish("1", store.turn("1"));
  assert.equal(live.getSnapshot()?.text, "stopped");
  answers[5].resolve(snapshot("1", "stopped"));
  await tick();
  assert.equal(live.getSnapshot(), undefined);
});

test("LRU bounds include UTF-8 bytes, keep the active detail and isolate guest and workspace", async () => {
  const store = new QueryStore(async (_, { thread }) => snapshot(thread, thread === "big" ? "界".repeat(200) : "hi"),
    500, 2);
  const query = (thread: string, workspace = "a", session = "host") => store.query("detail", { thread }, { workspace, session });
  const visit = async (id: string) => {
    const off = query(id).subscribe(listen);
    await tick();
    assert.ok(query(id).getSnapshot()?.data);
    off();
  };
  await visit("1");
  await visit("2");
  await visit("1");
  await visit("3");
  assert.equal(query("2").getSnapshot(), undefined);
  assert.ok(query("1").getSnapshot());
  assert.equal(query("1", "b").getSnapshot(), undefined);
  assert.equal(query("1", "a", "member").getSnapshot(), undefined);
  await visit("big");
  assert.equal(query("big").getSnapshot(), undefined);
  assert.ok(query("1").getSnapshot());
  store.dispatch("thread://archived", { thread_id: 1, archived: true });
  assert.equal(query("1").getSnapshot(), undefined);
  assert.ok(query("3").getSnapshot());
  store.dispatch("threads://synced", {});
  assert.equal(query("3").getSnapshot(), undefined);
  await visit("4");
  store.dispatch("offline", {});
  assert.equal(query("4").getSnapshot(), undefined);
});

test("steps, settlement, accounts, devices and usage reach just their subscribers", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { store, watch, reads, event } = fixture();
  for (const m of ["home", "machines", "remote_jobs", "usage", "models"]) watch(m);
  for (const m of ["detail", "changes", "branch", "access"]) watch(m, "1");
  watch("session.changes", "2");
  watch("detail", "2");
  await tick();
  reads.length = 0;
  const check = async (...expected: string[]) => {
    t.mock.timers.tick(2000);
    await tick();
    assert.deepEqual(reads.splice(0).sort(), expected.sort());
  };
  event(2, "step");
  await check("detail/2", "session.changes/2");
  store.dispatch("thread://settlement", { thread_id: 1 });
  await check("home", "detail/1", "usage", "changes/1", "branch/1");
  store.dispatch("usage://limits", {});
  await check("usage");
  // The usage bars belong to the selected provider account too.
  store.dispatch("accounts://changed", {});
  await check("models", "access/1", "usage");
  store.dispatch("devices://changed", {});
  await check("machines", "remote_jobs");
  store.dispatch("thread://renamed", { thread_id: 2 });
  await check("home");
  // An agent settles a thread (harness `thread settle`): its row moves to Settled and its open view reads again.
  store.dispatch("thread://settled", { thread_id: 1, settled: true });
  await check("home", "detail/1");
});

test("a linked computer's question arriving, answered or withdrawn reloads Home at once", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { store, watch, reads } = fixture();
  for (const m of ["home", "machines"]) watch(m);
  watch("detail", "1");
  await tick();
  reads.length = 0;
  // Control: another peers event leaves Home alone.
  store.dispatch("peers://status", {});
  t.mock.timers.tick(2000);
  await tick();
  assert.ok(!reads.includes("home"), reads.join());
  reads.length = 0;
  store.dispatch("peers://device_question", { chat_id: "dev-1", run: "r1" });
  await tick();
  assert.deepEqual(reads.splice(0), ["home"], "no timer: an approval is urgent");
  t.mock.timers.tick(2000);
  await tick();
  assert.deepEqual(reads.splice(0).sort(), ["machines"]);
});

test("slow approval reads publish during continuous background writes, with one trailing read", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { store, answers } = delayed();
  const home = store.query("home");
  home.subscribe(listen);
  answers[0].resolve({ pending: [] });
  await tick();
  store.dispatch("thread://event", { thread_id: 1, event: { type: "approval" } });
  assert.equal(answers.length, 2);
  for (let i = 0; i < 220; ++i) {
    store.dispatch("thread://event", { thread_id: 2, event: { type: "text", delta: "x" } });
    store.dispatch("thread://messages", { thread_id: 2 });
    t.mock.timers.tick(10);
  }
  assert.equal(answers.length, 2);
  answers[1].resolve({ pending: [1] });
  await tick();
  assert.deepEqual(home.getSnapshot()?.data, { pending: [1] });
  assert.equal(answers.length, 3);
  answers[2].resolve({ pending: [1], updated: true });
  await tick();
  t.mock.timers.tick(2000);
  assert.equal(answers.length, 3);
  assert.equal(home.getSnapshot()?.data.updated, true);
});

test("background writes cannot postpone an approval queued behind an older home read", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { store, answers } = delayed();
  const home = store.query("home");
  home.subscribe(listen);
  store.dispatch("thread://event", { thread_id: 1, event: { type: "approval" } });
  store.dispatch("thread://messages", { thread_id: 2 });
  answers[0].resolve({ pending: [] });
  await tick();
  assert.equal(answers.length, 2);
  store.dispatch("thread://messages", { thread_id: 2 });
  answers[1].resolve({ pending: [1] });
  await tick();
  assert.deepEqual(home.getSnapshot()?.data, { pending: [1] });
  t.mock.timers.tick(100);
  assert.equal(answers.length, 3);
});

test("deleting a parent fences cached, visible and in-flight descendants before SQLite reuses IDs", async () => {
  const { store, answers, detail } = delayed();
  const cached = detail("2"), visible = detail("3"), pending = detail("4");
  const leave = cached.subscribe(listen);
  visible.subscribe(listen);
  const detach = pending.subscribe(listen);
  answers[0].resolve(snapshot("2", "cached child"));
  answers[1].resolve(snapshot("3", "visible child"));
  await tick();
  cached.refresh();
  leave();
  detach();
  visible.refresh();
  store.dispatch("thread://deleted", { thread_id: 1 });
  assert.equal(cached.getSnapshot(), undefined);
  assert.equal(visible.getSnapshot(), undefined);
  cached.subscribe(listen);
  pending.subscribe(listen);
  assert.equal(answers.length, 5);
  for (const old of answers.slice(2)) old.resolve(snapshot(old.thread, "deleted"));
  await tick();
  assert.equal(answers.length, 8);
  for (const next of answers.slice(5)) {
    assert.equal(detail(next.thread).getSnapshot(), undefined);
    next.resolve(snapshot(next.thread, "new thread"));
  }
  await tick();
  for (const id of ["2", "3", "4"]) assert.deepEqual(detail(id).getSnapshot()?.data, snapshot(id, "new thread"));
});

test("recursive deletion drops child text, queued frames and outstanding Stop handles", () => {
  const { store, event, frames } = fixture();
  const child = store.live("2");
  child.subscribe(listen);
  event(2, "text", "old");
  frames.shift()!();
  assert.equal(child.getSnapshot()?.text, "old");
  const stop = store.turn("2");
  event(2, "text", " pending");
  event(3, "text", "nested");
  store.dispatch("thread://deleted", { thread_id: 1 });
  assert.equal(child.getSnapshot(), undefined);
  frames.shift()!();
  assert.equal(child.getSnapshot(), undefined);
  assert.equal(store.live("3").getSnapshot(), undefined);
  event(2, "text", "new");
  assert.equal(store.finish("2", stop), false);
  frames.shift()!();
  assert.equal(child.getSnapshot()?.text, "new");
});

test("a room report after done retires on its idle snapshot, even before the next frame", async () => {
  for (const queued of [false, true]) {
    const { store, answers, detail } = delayed();
    const live = store.live("1");
    live.subscribe(listen);
    detail("1").subscribe(listen);
    const prompt = { id: 1, role: "user", kind: "text", body: "report" };
    const report = { id: 2, role: "assistant", kind: "text", body: "ready" };
    const idle = { detail: { thread_id: "1", turn_started_at_ms: null }, messages: [prompt, report] };
    answers[0].resolve({ ...idle, messages: [prompt] });
    await tick();
    const send = (event: Data) => store.dispatch("thread://event", { thread_id: 1, author: "Writer", event });
    send({ type: "done" });
    send({ type: "text", delta: "ready" });
    if (!queued) {
      store.flush();
      assert.equal(live.getSnapshot()?.text, "ready");
    }
    answers[1].resolve(idle);
    await tick();
    store.flush();
    assert.equal(live.getSnapshot(), undefined);
  }
});

test("a peer posting after a background room report cannot leave Stop stuck on reopen", async () => {
  for (const author of ["Writer", "Reviewer"]) {
    const { store, answers, detail } = delayed();
    const send = (event: Data) => store.dispatch("thread://event", { thread_id: 2, author: "Writer", event });
    send({ type: "done" });
    send({ type: "text", delta: "ready" });
    store.flush();
    store.dispatch("thread://messages", { thread_id: 2 });
    assert.equal(answers.length, 0);
    const live = store.live("2");
    live.subscribe(listen);
    detail("2").subscribe(listen);
    assert.equal(live.getSnapshot()?.text, "ready");
    const report = { id: 2, role: "assistant", kind: "text", author, body: "ready" };
    const peer = { id: 3, role: "user", kind: "text", author: "Peer", body: "thanks" };
    answers[0].resolve({ detail: { thread_id: "2", turn_started_at_ms: null }, messages: [report, peer] });
    await tick();
    if (author === "Writer") assert.equal(live.getSnapshot(), undefined);
    else assert.equal(live.getSnapshot()?.text, "ready", "another Pilot's identical reply is not this report");
  }
});

test("a coding reply cannot match the previous turn across a newer prompt on first read", async () => {
  const { store, answers, detail } = delayed();
  const live = store.live("1");
  live.subscribe(listen);
  store.dispatch("thread://event", { thread_id: 1, event: { type: "text", delta: "ready" } });
  store.finish("1");
  detail("1").subscribe(listen);
  const previous = { id: 2, role: "agent", kind: "text", body: "ready" };
  const prompt = { id: 3, role: "user", kind: "text", body: "again" };
  answers[0].resolve({ detail: { thread_id: "1", turn_started_at_ms: null }, messages: [previous, prompt] });
  await tick();
  assert.equal(live.getSnapshot()?.text, "ready");
});

test("a later room report may follow the saved reply, but an active turn must keep streaming", async () => {
  const { store, answers, detail } = delayed();
  const live = store.live("1");
  live.subscribe(listen);
  detail("1").subscribe(listen);
  answers[0].resolve(snapshot("1", "earlier"));
  await tick();
  store.dispatch("thread://event", { thread_id: 1, event: { type: "exit" } });
  store.dispatch("thread://event", { thread_id: 1, author: "Writer", event: { type: "text", delta: "ready" } });
  store.flush();
  const messages = [
    { id: 2, role: "assistant", kind: "text", body: "ready" },
    { id: 3, role: "assistant", kind: "text", body: "reviewed" },
  ];
  answers[1].resolve({ detail: { thread_id: "1", turn_started_at_ms: 123 }, messages });
  await tick();
  assert.equal(live.getSnapshot()?.text, "ready");
  store.refresh();
  answers[2].resolve({ detail: { thread_id: "1", turn_started_at_ms: null }, messages });
  await tick();
  assert.equal(live.getSnapshot(), undefined);
});

test("the terminal read may already contain a room report before its text event", async () => {
  const { store, answers, detail } = delayed();
  const live = store.live("1");
  live.subscribe(listen);
  detail("1").subscribe(listen);
  answers[0].resolve(snapshot("1", "before"));
  await tick();
  const send = (event: Data) => store.dispatch("thread://event", { thread_id: 1, author: "Writer", event });
  send({ type: "done" });
  const saved = {
    detail: { thread_id: "1", turn_started_at_ms: null },
    messages: [{ id: 2, role: "assistant", kind: "text", author: "Writer", body: "ready" }],
  };
  answers[1].resolve(saved);
  await tick();
  send({ type: "text", delta: "ready" });
  store.flush();
  store.refresh();
  answers[2].resolve(saved);
  await tick();
  assert.equal(live.getSnapshot(), undefined);
});

test("a previous terminal read cannot clear identical opening words of a new coding turn", async () => {
  const { store, answers, detail } = delayed();
  const live = store.live("1");
  live.subscribe(listen);
  detail("1").subscribe(listen);
  answers[0].resolve(snapshot("1", "before"));
  await tick();
  const send = (event: Data) => store.dispatch("thread://event", { thread_id: 1, event });
  send({ type: "text", delta: "ready" });
  send({ type: "done" });
  send({ type: "text", delta: "ready" });
  answers[1].resolve({
    detail: { thread_id: "1", turn_started_at_ms: null },
    messages: [{ id: 2, role: "agent", kind: "text", body: "ready" }],
  });
  await tick();
  store.flush();
  assert.equal(live.getSnapshot()?.text, "ready");
});

test("Connect logout discards the old Home flight and allows fresh local reads", async () => {
  const { store, answers } = delayed();
  const home = store.query("home");
  const seen: unknown[] = [];
  home.subscribe(() => seen.push(home.getSnapshot()?.data));
  const status = { bound: false, machine: null, pending: [], online_count: 0 };
  store.observeConnectStatus({ ...status, signed_in: true, person: { id: "alice", email: "", created_at: 0 } });
  store.observeConnectStatus({ ...status, signed_in: false, person: null });
  home.refresh();
  answers[0].resolve({ pending: [{ item: { id: "old", thread_id: 7 } }], projects: ["private"] });
  await tick();
  assert.deepEqual(seen, [undefined]);
  assert.equal(answers.length, 2);
  const local = { pending: [], projects: ["local"] };
  answers[1].resolve(local);
  await tick();
  assert.deepEqual(home.getSnapshot(), { data: local });
  home.refresh();
  answers[2].resolve({ ...local, projects: ["updated"] });
  await tick();
  assert.deepEqual(home.getSnapshot()?.data.projects, ["updated"]);
});

test("a resolved approval leaves Home immediately even if refresh fails, without losing other drafts", async () => {
  const { store, answers } = delayed();
  const home = store.query("home");
  const seen: unknown[] = [];
  home.subscribe(() => seen.push(home.getSnapshot()?.data.pending));
  const closed = { item: { id: "ask", thread_id: 7 } };
  const others = [{ item: { id: "ask", thread_id: 8 } }, { item: { id: "next", thread_id: 7 } }];
  const pending = [closed, ...others];
  answers[0].resolve({ pending });
  await tick();
  home.refresh();
  store.dispatch("thread://event", { thread_id: 7, event: { type: "approval_resolved", id: "ask", decision: "deny" } });
  assert.deepEqual(seen.at(-1), others);
  answers[1].resolve({ pending });
  await tick();
  answers[2].reject(Error("Home unavailable"));
  await tick();
  assert.deepEqual(home.getSnapshot(), { data: { pending: others }, error: "Home unavailable" });
  assert.equal(home.getSnapshot()?.data.pending[1], others[1]);
});

test("a stale Home read cannot restore permissions across disconnect or sign-out", async () => {
  for (const topic of ["offline", "account://changed"]) {
    const { store, answers } = delayed();
    const home = store.query("home");
    home.subscribe(listen);
    const pending = [{ item: { id: "ask", thread_id: 7 } }];
    answers[0].resolve({ pending });
    await tick();
    assert.deepEqual(home.getSnapshot()?.data.pending, pending);
    home.refresh();
    store.dispatch(topic, { signed_in: false });
    assert.equal(home.getSnapshot(), undefined);
    answers[1].resolve({ pending });
    await tick();
    assert.equal(home.getSnapshot(), undefined);
    // Unlike a disconnected bridge, a signed-out bridge serves local Home before sign-in.
    if (topic === "account://changed") {
      assert.equal(answers.length, 3);
      answers[2].reject(Error("Local unavailable"));
      await tick();
      assert.deepEqual(home.getSnapshot(), { error: "Local unavailable" });
    } else assert.equal(answers.length, 2);
    store.dispatch(topic === "offline" ? "online" : "account://changed", { signed_in: true });
    answers[topic === "offline" ? 2 : 3].reject(Error("Unavailable"));
    await tick();
    assert.equal(home.getSnapshot()?.error, "Unavailable");
    assert.equal(home.getSnapshot()?.data, undefined);
  }
});

test("sign-out suspends detail reads until sign-in, across remount and reconnect", async () => {
  const { store, answers, detail } = delayed();
  const a = detail("1");
  const off = a.subscribe(listen);
  answers[0].resolve(snapshot("1", "private"));
  await tick();
  store.dispatch("account://changed", { signed_in: false });
  assert.equal(a.getSnapshot(), undefined);
  assert.equal(answers.length, 1);
  off();
  a.subscribe(listen);
  detail("2").subscribe(listen);
  store.dispatch("offline");
  store.dispatch("online");
  store.dispatch("account://changed", {});
  store.refresh();
  assert.equal(answers.length, 1);
  store.dispatch("connect://status", { signed_in: true, person: { id: "next" } });
  assert.equal(answers.length, 3);
  for (const answer of answers.slice(1)) answer.resolve(snapshot(answer.thread, "current"));
  await tick();
  assert.deepEqual(a.getSnapshot()?.data, snapshot("1", "current"));
});

test("delayed detail responses cannot cross sign-out or a change of person", async () => {
  const { store, answers, detail } = delayed();
  const a = detail("1");
  a.subscribe(listen);
  store.dispatch("connect://status", { signed_in: false });
  answers[0].resolve(snapshot("1", "old"));
  await tick();
  assert.equal(a.getSnapshot(), undefined);
  assert.equal(answers.length, 1);
  const signIn = (id: string) => store.dispatch("account://changed", { signed_in: true, person: { id } });
  signIn("one");
  store.dispatch("account://changed", { signed_in: false });
  signIn("two");
  answers[1].resolve(snapshot("1", "one"));
  await tick();
  assert.equal(a.getSnapshot(), undefined);
  answers[2].resolve(snapshot("1", "two"));
  await tick();
  assert.deepEqual(a.getSnapshot()?.data, snapshot("1", "two"));
  signIn("two");
  assert.equal(answers.length, 3);
  signIn("three");
  assert.equal(a.getSnapshot(), undefined);
  assert.equal(answers.length, 4);
});

test("a rename refreshes artifact titles, and a child result refreshes only its parent's files", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const reads: string[] = [];
  const store = new QueryStore(async (method, { thread }) => {
    reads.push(method + (thread ? "/" + thread : ""));
    return { detail: { thread_id: thread, subagents: thread === "1" ? [{ id: "2" }] : [] } };
  });
  store.query("artifacts").subscribe(listen);
  for (const thread of ["1", "3"]) for (const method of ["detail", "changes", "read", "session.files.read"])
    store.query(method, { thread }).subscribe(listen);
  await tick();
  reads.length = 0;
  store.dispatch("thread://renamed", { thread_id: 2 });
  t.mock.timers.tick(100);
  await tick();
  assert.deepEqual(reads.splice(0), ["artifacts"]);
  for (const [topic, payload] of [
    ["thread://settlement", { thread_id: 2 }],
    ["thread://report", { thread_id: 4, parent: 1 }],
    ["thread://settlement", { thread_id: 5, parent: 1 }],
  ] as const) {
    store.dispatch(topic, payload);
    t.mock.timers.tick(100);
    await tick();
    assert.deepEqual(reads.splice(0).sort(), ["changes/1", "detail/1", "read/1", "session.files.read/1"]);
  }
});

test("speaker metadata follows eviction and stays bounded even for unopened threads", async () => {
  const store = new QueryStore(async (_, { thread }) => snapshot(thread, "reply"), 500, 2);
  const speak = (thread_id: number) => {
    store.dispatch("thread://event", { thread_id, author: "Speaker " + thread_id, event: { type: "text", delta: "reply" } });
    store.finish(String(thread_id));
  };
  for (const thread of ["1", "2", "3"]) {
    const leave = store.query("detail", { thread }).subscribe(listen);
    await tick();
    if (thread === "1") speak(1);
    leave();
  }
  assert.equal(store.speakers["1"], undefined);
  for (let i = 4; i <= 20; ++i) speak(i);
  assert.equal(store.speakers["20"], "Speaker 20");
  assert.ok(Object.keys(store.speakers).length <= 2);
  store.dispatch("threads://synced");
  assert.deepEqual(store.speakers, {});
});

test("idle snapshots of a preceding or incomplete turn cannot clear unpersisted live text", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const { store, answers, detail } = delayed();
  const live = store.live("1");
  live.subscribe(listen);
  detail("1").subscribe(listen);
  const row = (id: number, role: string, body: string) => ({ id, role, kind: "text", body });
  const previous = [row(1, "user", "first"), row(2, "agent", "same text")];
  const idle = (messages: Data[]) => ({ detail: { thread_id: "1", turn_started_at_ms: null }, messages });
  answers[0].resolve(idle(previous));
  await tick();
  store.dispatch("thread://event", { thread_id: 1, event: { type: "text", delta: "same text" } });
  store.finish("1");
  answers[1].resolve(idle(previous));
  await tick();
  assert.equal(live.getSnapshot()?.text, "same text");
  const partial = [...previous, row(3, "user", "same text"), row(4, "agent", "same ")];
  store.dispatch("thread://messages", { thread_id: 1 });
  t.mock.timers.tick(100);
  answers[2].resolve(idle(partial));
  await tick();
  assert.equal(live.getSnapshot()?.text, "same text");
  store.dispatch("thread://messages", { thread_id: 1 });
  t.mock.timers.tick(100);
  answers[3].resolve(idle([...partial, row(5, "agent", JSON.stringify({ type: "text", delta: "text" }))]));
  await tick();
  assert.equal(live.getSnapshot(), undefined);
});

// Steering stops the running turn and starts the next at once. The stopped turn's finished reply used to stay as the
// live words until the thread went idle, so the new turn showed the old reply again before it had said anything.
test("a steered turn does not show the stopped turn's finished reply as its own", async () => {
  const { store, answers, detail } = delayed();
  const live = store.live("1");
  live.subscribe(listen);
  detail("1").subscribe(listen);
  const row = (id: number, role: string, body: string, kind = "text") => ({ id, role, kind, body });
  store.dispatch("thread://event", { thread_id: 1, event: { type: "text", delta: "Yes, my loop waited" } });
  store.flush();
  store.dispatch("thread://event", { thread_id: 1, event: { type: "exit" } });
  const stored = [row(1, "user", "why"), row(2, "agent", "Yes, my loop waited"), row(3, "agent", "{}", "exit")];
  const steered = [...stored, row(4, "user", "not merged, i mean green"), row(5, "agent", "{}", "step")];
  // The turn's end supersedes the first read, so the answer that counts is the second.
  answers[0].resolve(snapshot("1", "obsolete"));
  await tick();
  answers[1].resolve({ detail: { thread_id: "1", turn_started_at_ms: 123 }, messages: steered });
  await tick();
  assert.equal(live.getSnapshot(), undefined);
});

test("an online computer whose first project read races pairing gets one more read while open", async (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const reads: string[] = [];
  const store = new QueryStore(async (_, { key }) => {
    reads.push(key);
    if (key === "ready" || (key === "joining" && reads.filter(k => k === key).length > 1))
      return { projects: [{ name: key }] };
    throw Error("That computer did not answer. It may be off or offline.");
  });
  const watch = (key: string, command = "projects_list") => {
    const q = store.query("env_call", { key, command, args: {} });
    return { q, close: q.subscribe(listen) };
  };
  const { q } = watch("joining");
  watch("ready");
  watch("offline");
  const leaving = watch("leaving");
  watch("other", "thread_messages");
  await tick();
  leaving.close();
  assert.deepEqual(reads, ["joining", "ready", "offline", "leaving", "other"]);
  t.mock.timers.tick(1000);
  await tick();
  assert.deepEqual(q.getSnapshot()?.data, { projects: [{ name: "joining" }] });
  t.mock.timers.tick(60_000);
  await tick();
  assert.deepEqual(reads.slice(5), ["joining", "offline"]);
});

test("a watched command reaches the stream before storage, completes once and clears at the next turn", () => {
  const { store } = fixture();
  const view = store.live("42");
  const off = view.subscribe(listen);
  const send = (event: Data) => store.dispatch("thread://event", { thread_id: 42, watched: true, event });
  const command = { type: "step", id: "one", kind: "term", target: "cargo test", status: "running" };
  send(command);
  assert.equal(JSON.parse(view.getSnapshot()!.steps![0].body).target, "cargo test");
  send({ type: "text", delta: "Checking" });
  store.flush();
  send({ ...command, status: "done" });
  assert.equal(view.getSnapshot()!.steps!.length, 1);
  assert.equal(JSON.parse(view.getSnapshot()!.steps![0].body).status, "done");
  send({ type: "done" });
  send({ type: "text", delta: "Another turn" });
  store.flush();
  assert.equal(view.getSnapshot()!.steps, undefined);
  off();
});

test("a visible swarm coalesces child steps without reading sibling transcripts or reacting to text", async () => {
  const reads: string[] = [];
  const store = new QueryStore(async (method, params) => {
    reads.push(method + "/" + (params.thread ?? params.thread_id));
    return method === "thread_sessions" ? [{ id: 2 }, { id: 3 }] : snapshot(params.thread, "");
  });
  const lead = store.query("detail", { thread: "1" }).subscribe(listen);
  const swarm = store.query("thread_sessions", { thread_id: 1 }).subscribe(listen);
  await tick();
  reads.length = 0;
  const step = (thread_id: number, type = "step") => store.dispatch("thread://event", { thread_id, event: { type } });
  step(9);
  step(2, "text");
  await new Promise(resolve => setTimeout(resolve, 160));
  assert.deepEqual(reads, []);
  step(2);
  step(3);
  step(2, "approval");
  await new Promise(resolve => setTimeout(resolve, 160));
  assert.deepEqual(reads.sort(), ["detail/1", "thread_sessions/1"]);
  swarm();
  step(2);
  await new Promise(resolve => setTimeout(resolve, 160));
  assert.equal(reads.length, 2);
  lead();
});

test("only an inspected child survives an archive by the lead or idle sweep", async () => {
  for (const source of ["sweep", "mcp", "menu"]) {
    const store = new QueryStore(async (_, { thread }) => thread === "1"
      ? { detail: { thread_id: thread, subagents: [{ id: "2", done: true }] } }
      : snapshot(thread, "Finished"));
    const detail = (thread: string) => store.query("detail", { thread });
    const child = detail("2"), other = detail("3");
    for (const query of [detail("1"), child, other]) query.subscribe(listen);
    await tick();
    for (const thread_id of [2, 3]) store.dispatch("thread://archived", { thread_id, archived: true, source });
    assert.equal(child.getSnapshot()?.data?.messages[0].body, source === "menu" ? undefined : "Finished", source);
    assert.equal(other.getSnapshot(), undefined);
  }
});
