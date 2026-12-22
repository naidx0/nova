// Windows onto other computers (computers.cjs, connection.cjs): each owns its connection, and what they turn off.
import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const require = createRequire(import.meta.url);
const { connection } = require("../connection.cjs");
const { computers } = require("../computers.cjs");
const tick = (ms = 0) => new Promise((r) => setTimeout(r, ms));

/** The loopback socket of one computer's link: what the window sent, and the host's words. */
class Socket extends EventEmitter {
  readyState = 1;
  bufferedAmount = 0;
  sent: any[] = [];
  resume() {}
  send(text: string) { this.sent.push(JSON.parse(text)); }
  say(msg: unknown) { this.emit("message", Buffer.from(JSON.stringify(msg))); }
  link(at: string, why?: string) { this.say({ link: { at, why } }); }
  terminate() { this.readyState = 3; this.emit("close"); }
}
class Win extends EventEmitter {
  heard: any[] = [];
  shown = 0;
  gone = false;
  webContents = Object.assign(new EventEmitter(), { send: (channel: string, event: any) => void this.heard.push([channel, event]) });
  isDestroyed() { return this.gone; }
  isMinimized() { return false; }
  show() { this.shown++; }
  focus() { this.shown++; }
  destroy() { if (!this.gone) { this.gone = true; this.emit("closed"); } }
}
function world() {
  const sockets: Record<string, Socket[]> = {};
  const wins: Win[] = [];
  const all = computers({
    dial: async (key: string) => {
      const s = new Socket();
      (sockets[key] ??= []).push(s);
      return s;
    },
    list: async () => [{ key: "b", name: "Birch" }, { key: "c", name: "Cedar" }],
    frame: () => { const w = new Win(); wins.push(w); return w; },
    load: async () => {},
    connection,
    notifier: () => ({ clear() {}, show: (n: any) => n }),
  });
  /** A native call from `win`, as main.cjs `handle` passes it on. */
  const ask = async (win: Win, name: string, ...args: unknown[]) =>
    all.there[name](all.of(win.webContents), async (...a: unknown[]) => ["here", ...a], ...args);
  return { all, sockets, wins, ask };
}
const topics = (w: Win) => w.heard.map(([, e]) => e.topic);

test("two windows with the same call numbers and thread ids each get their own computer's answer", async () => {
  const { all, sockets, wins, ask } = world();
  await all.open("b");
  await all.open("c");
  const [b, c] = [sockets.b[0], sockets.c[0]];
  b.link("online");
  c.link("online");
  const asked = wins.map((w) => ask(w, "rpc", "detail", { thread: "7" }));
  await tick();
  assert.deepEqual([b.sent, c.sent].map((s) => [s.length, s[0].id, s[0].params.thread]), [[1, 1, "7"], [1, 1, "7"]]);
  c.say({ id: 1, result: "Cedar's 7" });
  b.say({ id: 1, result: "Birch's 7" });
  assert.deepEqual(await Promise.all(asked), ["Birch's 7", "Cedar's 7"]);
  b.say({ method: "event", params: { topic: "thread://done", payload: { thread_id: 7 } } });
  assert.deepEqual([topics(wins[0]), topics(wins[1])], [["thread://done"], []]);
  assert.equal(all.of({}), undefined, "no other page is one of these windows");
});

test("a call that waits when the link drops fails once and is never sent again", async () => {
  const { all, sockets, wins, ask } = world();
  await all.open("b");
  const early = ask(wins[0], "rpc", "home");
  await tick();
  const s = sockets.b[0];
  assert.equal(s.sent.length, 0, "the first calls wait for the link");
  s.link("online");
  await tick();
  assert.deepEqual(s.sent.map((m) => m.method), ["home"]);
  s.say({ id: 1, result: "threads" });
  assert.equal(await early, "threads");
  assert.deepEqual(topics(wins[0]), [], "a window that never was offline reads nothing twice");

  const send = ask(wins[0], "rpc", "send", { text: "once" });
  await tick();
  s.link("away", "It slept.");
  await assert.rejects(send, /Check the thread before you send it again/);
  await assert.rejects(ask(wins[0], "rpc", "send", { text: "while away" }), /Birch is not connected right now/);
  s.link("away", "It still sleeps.");
  s.link("online");
  s.say({ id: 2, result: "a late answer" });
  await tick();
  assert.deepEqual(s.sent.map((m) => m.method), ["home", "send"]);
  assert.deepEqual(topics(wins[0]), ["offline", "offline", "online"]);
});

test("a computer that says no ends the window's calls, and Open tries again", async () => {
  const { all, sockets, wins, ask } = world();
  await all.open("b");
  const waits = ask(wins[0], "rpc", "home");
  await tick();
  sockets.b[0].link("refused", "Make a new link there.");
  sockets.b[0].terminate();
  await assert.rejects(waits, /Make a new link there/);
  assert.equal(wins[0].heard.at(-1)[1].payload.why, "Make a new link there.");
  await all.open("b");
  assert.ok(wins[0].gone && wins.length === 2, "a new window in place of the refused one");
  await all.open("b");
  assert.equal(wins.length, 2, "an open one comes forward");
  await assert.rejects(all.open("x"), /not in your list/);
  all.close();
  assert.ok(wins[1].gone && sockets.b[1].readyState === 3, "closing the window ends its connection");
});

test("a pasted picture goes to the other computer in parts", async () => {
  const { all, sockets, wins, ask } = world();
  await all.open("b");
  const s = sockets.b[0];
  s.link("online");
  const bytes = new Uint8Array(1_200_000).map((_, i) => i % 251);
  const saved = ask(wins[0], "saveImage", bytes);
  for (let i = 0; i < 3; i++) {
    await tick();
    assert.equal(s.sent.length, i + 1, "one part at a time");
    s.say({ id: i + 1, result: i < 2 ? "it.part" : "/there/it.png" });
  }
  assert.equal(await saved, "/there/it.png");
  const parts = s.sent.map((m) => m.params);
  assert.deepEqual(parts.map((p) => [p.name, p.at, p.done]), [[undefined, 0, false], ["it.part", 524288, false], ["it.part", 1048576, true]]);
  assert.deepEqual(Buffer.concat(parts.map((p) => Buffer.from(p.data, "base64"))), Buffer.from(bytes));
});

test("what belongs to the computer in front of the person is off, in words", async () => {
  const { all, wins, ask } = world();
  await all.open("b");
  const [w] = wins;
  for (const [name, ...args] of [
    ["folder", true], ["openFile", {}], ["showFile", {}], ["outputAction", {}, "open"], ["openHtml", "<p>"],
    ["previewDocument", new Uint8Array(1), "a.pdf"], ["preview", { html: "<p>" }], ["teachControl"], ["googleSignin", "app"],
    ["openExternal", "http://localhost:5173/"], ["openExternal", "http://localhost.:5173/"],
    ["openExternal", "http://[::ffff:127.0.0.1]/"], ["openExternal", "http://127.0.0.1:80/"],
  ] as [string, ...unknown[]][])
    await assert.rejects(ask(w, name, ...args), (e: Error) => /\bBirch\b/.test(e.message) && !/\{name\}/.test(e.message), name);
  // A page's address says so in the pane itself.
  await ask(w, "preview", { url: "http://localhost:5173/" });
  assert.deepEqual([w.heard[0][1].topic, /only on Birch itself/.test(w.heard[0][1].description)], ["preview.failed", true]);
  await ask(w, "preview", null);
  assert.deepEqual(await ask(w, "openExternal", "https://example.test/a"), ["here", "https://example.test/a"]);
  assert.deepEqual(await ask(w, "clipboardImage"), ["here"]);
  assert.equal((await ask(w, "notify", { title: "Agent finished" })).title, "Birch: Agent finished");
  await assert.rejects(ask(w, "rpc", "host.stop"), /Unexpected method/);
});

test("every native call says what it does in such a window, or is refused", () => {
  const main = readFileSync(new URL("../main.cjs", import.meta.url), "utf8");
  const named = [...main.matchAll(/\n    handle\("(\w+)"/g)].map((m) => m[1]);
  assert.ok(named.length > 15 && named.includes("rpc"), "control: the scan finds them");
  const { all } = world();
  // The app's own update and the list of computers belong to this computer's window.
  assert.deepEqual(named.filter((n) => !(n in all.there)), ["openComputer", "update"]);
  assert.match(main, /if \(!does\) throw Error\("This works only in this computer's own window\."\);/);
});
