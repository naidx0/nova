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
  store.finish("1", stop);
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
  store.finish("1", stopped);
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
  store.dispatch("accounts://changed", {});
  await check("models", "access/1");
  store.dispatch("devices://changed", {});
  await check("machines", "remote_jobs");
  store.dispatch("thread://renamed", { thread_id: 2 });
  await check("home");
});
