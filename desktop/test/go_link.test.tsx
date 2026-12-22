import assert from "node:assert/strict";
import { test } from "node:test";
import { connectionMessage, mergedHomes, AWAY, DROPPED, Link, type Wire } from "../go/link";
import { extended, joined } from "../go/history";
import { codeIn, deviceName, forget, introduce, saved, remember, slot, use } from "../go/store";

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

test("merged phone rows route equal ids and pending questions to their own computer", () => {
  const home = (title: string) => ({
    workbench: {threads:[{id:"1",title},{id:"2",title:"old copy",copy:true}]},
    pending:[{item:{thread_id:1}}],
  }) as any;
  const local=home("first");
  const other=home("second");
  const result=mergedHomes(local,[{host:"other",name:"Studio",home:other}]);
  assert.deepEqual(result.home.workbench.threads.map(t=>t.id),["1","other:1"]);
  assert.deepEqual(result.home.pending.map(p=>String(p.item.thread_id)),["1","other:1"]);
  assert.deepEqual(result.owners.get("other:1"),{host:"other",name:"Studio",id:"1"});
  assert.equal(result.owners.has("1"),false);
  assert.equal(other.pending[0].item.thread_id,1);
});

test("a phone tells a lost network from an unreachable relay and a sleeping computer", () => {
  assert.equal(connectionMessage({kind:"offline"}),"This phone is offline.");
  assert.equal(connectionMessage({kind:"relay"}),"The relay between your devices cannot be reached.");
  assert.equal(connectionMessage({kind:"silent",name:"Studio",time:"2:14 pm"}),"Studio has not answered since 2:14 pm. It may be asleep.");
  assert.equal(connectionMessage({kind:"paste"}),"Paste the link from the computer instead.");
});

test("a waiting phone sends nothing until the final welcome", async () => {
  const sent: string[] = [];
  let allow!: () => void;
  const decision = new Promise<void>(ok => allow = ok);
  const link = new Link(async () => ({
    welcome: JSON.stringify({host:"Desk", waiting:true}), digits: "002345",
    finish: async () => { await decision; return JSON.stringify({host:"Desk"}); },
    send: async text => { sent.push(text); }, next: () => new Promise(() => {}), close: async () => {},
  }));
  void link.run();
  await tick();
  try {
    assert.equal(link.state.at,"waiting");
    assert.equal(link.state.digits,"002345");
    assert.equal(sent.length,0);
    allow();
    await tick();
    assert.equal(link.getState().at,"online");
  } finally { link.end(); }
});
test("a cancelled link tells the computer before the page goes, and connects no more", async () => {
  const did: string[] = [];
  const link = new Link(async () => ({
    welcome: JSON.stringify({host:"Desk", waiting:true}), digits: "002345",
    finish: () => new Promise(() => {}), send: async () => {}, next: () => new Promise(() => {}),
    close: async () => void did.push("close"), cancel: async () => { await tick(5); did.push("cancel"); },
  }), undefined, true);
  void link.run();
  await tick();
  assert.equal(link.state.at,"waiting");
  await link.cancel();
  assert.deepEqual(did,["cancel"]);
});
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

test("a computer with no room for another phone is tried again until there is some", async () => {
  const { link, dials } = computer("refused: Too many phones are connected to this computer right now.");
  const read = link.call("home");
  void link.run();
  await tick(20);
  assert.equal(link.state.at, "online");
  dials[0].answer(dials[0].sent[0].id, "threads");
  assert.equal(await read, "threads");
  link.end();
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
  assert.equal(codeIn(" https://phone.example/go/#ab.cd.relay.example \n"), "ab.cd.relay.example");
  assert.equal(codeIn("ab.cd.relay.example"), "ab.cd.relay.example");
  assert.equal(deviceName("Mozilla/5.0 (iPhone; CPU iPhone OS 19_0 like Mac OS X)", 5), "iPhone");
  assert.equal(deviceName("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)", 5), "iPad");
  assert.equal(deviceName("Mozilla/5.0 (Windows NT 10.0; Win64; x64)", 0), "Browser on Windows");
});

test("a phone that woke on a dead link connects again even when the old read never returns", async () => {
  const { link, dials } = computer();
  void link.run();
  await tick();
  const read = link.call("usage");
  dials[0].wire.close = () => Promise.reject(new Error("borrowed"));
  await link.check();
  await tick(50);
  assert.equal(dials.length, 2);
  assert.equal(link.state.at, "online");
  dials[1].answer(dials[1].sent.find((c) => c.method === "usage")!.id, 7);
  assert.equal(await read, 7);
  // The dead one speaking up late changes nothing.
  dials[0].say(undefined);
  await tick();
  assert.equal(link.state.at, "online");
  link.end();
});

test("a write the link could not carry ends that link: the send fails and what was being read is asked again", async () => {
  const { link, dials } = computer();
  void link.run();
  await tick();
  const read = link.call("usage");
  await tick();
  dials[0].wire.send = () => Promise.reject(new Error("connection lost"));
  await assert.rejects(link.call("send", { text: "Go" }), { message: DROPPED });
  await tick(50);
  assert.deepEqual(dials[1].sent.map((c) => c.method), ["usage"]);
  dials[1].answer(dials[1].sent[0].id, 7);
  assert.equal(await read, 7);
  link.end();
});

test("a message too long to send fails alone", async () => {
  const { link, dials } = computer();
  void link.run();
  await tick();
  dials[0].wire.send = () => Promise.reject(new Error("That message is too long to send."));
  await assert.rejects(link.call("send", { text: "Go" }), /too long/);
  assert.equal(link.state.at, "online");
  link.end();
});

test("a screen that asks the moment the link is back is asked for once", async () => {
  const { link, dials } = computer("Your computer did not answer.");
  void link.call("home").catch(() => {});
  let asked = false;
  link.subscribe(() => {
    if (link.state.at !== "online" || asked) return;
    asked = true;
    void link.call("usage").catch(() => {});
  });
  void link.run();
  await tick(50);
  assert.deepEqual(dials[0].sent.map((c) => c.method).sort(), ["home", "usage"]);
  link.end();
});

test("a read that waited through a dropped link is asked for once in all, and a finished one again", async () => {
  const { QueryStore } = await import("../src/queries");
  const { link, dials } = computer();
  const store = new QueryStore(link.call);
  link.listen(({ topic }) => topic === "online" && store.reconnected());
  void link.run();
  await tick();
  const usage = store.query("usage");
  usage.subscribe(() => {});
  await tick();
  dials[0].answer(dials[0].sent.find((c) => c.method === "usage")!.id, 1);
  await tick(10);
  const models = store.query("models");
  models.subscribe(() => {});
  await tick();
  store.dispatch("thread://event", { thread_id: 4, event: { type: "text", delta: "half a rep" } });
  store.flush();
  assert.equal(store.live("4").getSnapshot()?.text, "half a rep");
  dials[0].say(undefined);
  await tick(50);
  assert.deepEqual(dials[1].sent.map((c) => c.method).sort(), ["models", "usage"]);
  assert.equal(store.live("4").getSnapshot(), undefined, "half a reply never joins the next one");
  dials[1].answer(dials[1].sent.find((c) => c.method === "models")!.id, 2);
  await tick(50);
  assert.equal(models.getSnapshot()?.data, 2);
  assert.equal(dials[1].sent.length, 2);
  link.end();
});

test("earlier pages stay on screen while the newest is read again, and a gap starts over", () => {
  const page = (from: number, to: number, earlier: boolean) =>
    ({ messages: Array.from({ length: to - from + 1 }, (_, i) => ({ id: from + i })), earlier });
  const ids = (p: { messages: { id?: unknown }[] }) => [p.messages[0].id, p.messages.at(-1)!.id, p.messages.length];
  const newest = joined(undefined, page(61, 120, true));
  const more = extended(newest, page(1, 60, false), 61);
  assert.deepEqual([ids(more), more.earlier], [[1, 120, 120], false]);
  const next = joined(more, page(64, 123, true));
  assert.deepEqual([ids(next), next.earlier], [[1, 123, 123], false]);
  const away = joined(next, page(400, 459, true));
  assert.deepEqual([ids(away), away.earlier], [[400, 459, 60], true]);
  assert.deepEqual(ids(joined(next, page(1, 20, false))), [1, 20, 20]);
  // An earlier page asked for before the gap does not land after it, where it would hide what is between.
  assert.equal(extended(away, page(1, 60, false), 61), away);
});

test("a draft belongs to the computer it was written for and goes when that computer is forgotten", () => {
  const box = () => {
    const kept: Record<string, string> = {};
    const hide = (value: unknown) => ({ value, enumerable: false });
    return Object.defineProperties(kept, {
      getItem: hide((k: string) => kept[k] ?? null),
      setItem: hide((k: string, v: string) => void (kept[k] = v)),
      removeItem: hide((k: string) => void delete kept[k]),
    }) as unknown as Storage;
  };
  Object.defineProperty(globalThis, "localStorage", { value: box(), configurable: true });
  Object.defineProperty(globalThis, "sessionStorage", { value: box(), configurable: true });
  const [one, two] = ["a".repeat(64), "b".repeat(64)];
  for (const host of [one, two]) remember({ host, relay: null, name: "" });
  use(one);
  sessionStorage.setItem(slot("draft-4"), "for one");
  use(two);
  assert.equal(sessionStorage.getItem(slot("draft-4")), null);
  sessionStorage.setItem(slot("draft-4"), "for two");
  remember({host:one, name:"Original",relay:null});
  introduce({host:one, name:"Other",relay:null});
  assert.equal(saved().computers.find(c=>c.host===one)?.name,"Original");
  forget(one);
  assert.deepEqual(Object.values({ ...sessionStorage }), ["for two"]);
  // Another computer still lists it. Only the person brings it back.
  assert.equal(introduce({host:one,name:"Other",relay:null}),undefined);
  assert.equal(saved().computers.some(c=>c.host===one),false);
  remember({host:one,name:"Original",relay:null});
  assert.equal(introduce({host:one,name:"Other",relay:null})?.name,"Original");
});

test("a patch reads as numbered lines, each in the file it belongs to", async () => {
  const g = globalThis as any;
  g.window = g;
  g.matchMedia ??= () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
  g.nova = { call: async () => null, listen: () => () => {} };
  const { lines, sum } = await import("../go/changes");
  assert.deepEqual(lines("@@ -4,3 +4,3 @@ .header\n one\n-two\n+2\n three\n\\ No newline at end of file\n"), [
    { kind: "hunk", text: ".header" },
    { kind: "same", at: 4, text: "one" },
    { kind: "del", at: 5, text: "two" },
    { kind: "add", at: 5, text: "2" },
    { kind: "same", at: 6, text: "three" },
    { kind: "note", text: "No newline at end of file" },
  ]);
  assert.deepEqual(sum([{ name: "a", add: 2, del: null }, { name: "b", add: 1, del: 4 }]), [3, 4]);
});

test("a thread keeps its place in the sky, inside it, and only a live one moves", async () => {
  const { placeOf } = await import("../go/sky");
  for (let i = 0; i < 200; i++) {
    const at = placeOf({ id: String(i), title: "", state: "Idle" }, i, 130);
    assert.ok(at.x >= 5 && at.x <= 125 && at.y >= 3 && at.y <= 55);
  }
  const still = { id: "7", title: "", state: "Done" as const };
  assert.deepEqual(placeOf(still, 0, 130), placeOf(still, 60, 130));
  const busy = { ...still, state: "Working" as const };
  assert.notDeepEqual(placeOf(busy, 0, 130), placeOf(busy, 3, 130));
});

test("an immediate welcome waits for the phone to confirm the displayed digits", async () => {
  let accepted = 0;
  const sent: string[] = [];
  const link = new Link(async () => ({
    welcome: JSON.stringify({host:"Desk", waiting:true}), digits:"007654",
    finish: async () => JSON.stringify({host:"Desk"}),
    send: async text => { sent.push(text); }, next: () => new Promise(() => {}), close: async () => {},
  }), () => accepted++, true);
  void link.run();
  void link.call("home");
  await tick();
  try {
    assert.equal(accepted,0);
    assert.equal(link.state.digits,"007654");
    assert.equal(sent.length,0);
    link.state.confirm!();
    await tick();
    assert.equal(accepted,1);
    assert.equal(sent.length,1);
  } finally { link.end(); }
});
