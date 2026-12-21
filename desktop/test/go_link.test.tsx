import assert from "node:assert/strict";
import { test } from "node:test";
import { AWAY, DROPPED, Link, type Wire } from "../go/link";
import { codeIn, deviceName } from "../go/store";

const tick = (ms = 0) => new Promise<void>((done) => setTimeout(done, ms));
// A computer that answers when the test says so. Each dial takes the next of `ends`, or fails with its text.
function computer(...ends: string[]) {
  const dials: ReturnType<typeof open>[] = [];
  function open() {
    const sent: { id: number; method: string; params: any }[] = [];
    let give: ((v?: string) => void) | undefined;
    const queue: (string | undefined)[] = [];
    const say = (v?: string) => give ? (give(v), (give = undefined)) : void queue.push(v);
    const wire: Wire = {
      welcome: JSON.stringify({ host: "Desk PC" }),
      send: async (text) => void sent.push(JSON.parse(text)),
      next: () => queue.length ? Promise.resolve(queue.shift()) : new Promise((next) => (give = next)),
      close: async () => say(undefined),
    };
    return { wire, sent, say, answer: (id: number, result: unknown) => say(JSON.stringify({ jsonrpc: "2.0", id, result })) };
  }
  const link = new Link(async () => {
    const why = ends.shift();
    if (why) throw new Error(why);
    const d = open();
    dials.push(d);
    return d.wire;
  });
  return { link, dials };
}

test("a phone hears an event by its own topic and payload", async () => {
  const { link, dials } = computer();
  const heard: unknown[] = [];
  link.listen((m) => heard.push(m));
  void link.run();
  await tick();
  dials[0].say(JSON.stringify({ jsonrpc: "2.0", method: "event", params: { topic: "thread://event", payload: { thread_id: 4 } } }));
  await tick();
  assert.deepEqual(heard, [{ topic: "online" }, { topic: "thread://event", payload: { thread_id: 4 } }]);
  assert.equal(link.state.name, "Desk PC");
  link.end();
});

test("a read outlives a dropped link and is asked again; a send fails at once and is never sent twice", async () => {
  const { link, dials } = computer();
  void link.run();
  await tick();
  link.watch(["4"]);
  const read = link.call("detail", { thread: "4" });
  const send = link.call("send", { text: "Go" });
  await tick();
  assert.deepEqual(dials[0].sent.map((c) => c.method), ["watch_threads", "detail", "send"]);
  dials[0].say(undefined);
  await assert.rejects(send, { message: DROPPED });
  await tick(20);
  assert.deepEqual(dials[1].sent.map((c) => c.method).sort(), ["detail", "watch_threads"]);
  dials[1].answer(dials[1].sent.find((c) => c.method === "detail")!.id, { ok: 1 });
  assert.deepEqual(await read, { ok: 1 });
  link.end();
});

test("away from the computer a send says so instead of waiting, and a read waits for it", async () => {
  const { link, dials } = computer("Your computer did not answer.");
  const read = link.call("home");
  void link.run();
  await tick();
  await assert.rejects(link.call("send", { text: "Go" }), { message: AWAY });
  await tick(20);
  dials[0].answer(dials[0].sent[0].id, "threads");
  assert.equal(await read, "threads");
  link.end();
});

test("a computer that says no is not asked again, and its reason is kept", async () => {
  const { link, dials } = computer("refused: Scan a new code.");
  const read = link.call("home");
  const failed = assert.rejects(read, { message: "Scan a new code." });
  await link.run();
  await failed;
  assert.equal(link.state.at, "refused");
  assert.equal(link.state.why, "Scan a new code.");
  await assert.rejects(link.call("usage"), { message: "Scan a new code." });
  assert.equal(dials.length, 0);
});

test("the same large read runs at most once a second; other reads and other threads do not wait", async () => {
  const { link, dials } = computer();
  void link.run();
  await tick();
  void link.call("detail", { thread: "4" }).catch(() => {});
  void link.call("detail", { thread: "4" }).catch(() => {});
  void link.call("detail", { thread: "5" }).catch(() => {});
  void link.call("usage").catch(() => {});
  await tick(50);
  assert.deepEqual(dials[0].sent.map((c) => c.method + (c.params.thread ?? "")), ["detail4", "detail5", "usage"]);
  await tick(1000);
  assert.equal(dials[0].sent.length, 4);
  link.end();
});

test("a code is read out of a link, and a device names itself", () => {
  assert.equal(codeIn(" https://naidx0.github.io/nova/#ab.cd.relay.example \n"), "ab.cd.relay.example");
  assert.equal(codeIn("ab.cd.relay.example"), "ab.cd.relay.example");
  assert.equal(deviceName("Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X)", 5), "iPhone");
  assert.equal(deviceName("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", 5), "iPad");
  assert.equal(deviceName("Mozilla/5.0 (Windows NT 10.0; Win64; x64)", 0), "Browser on Windows");
});
