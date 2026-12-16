// The relay Durable Object against the seq-relay protocol, on fake sockets and node:sqlite storage.
import { test } from "node:test";
import assert from "node:assert/strict";
import { LIMITS, MAX_FRAME, PROTO, RelayRoom } from "../src/relay.js";
import { FakeSocket, FakeState, edKey } from "./fakes.mjs";

const ROOM = "0f".repeat(16);
const A = edKey(1);
const B = edKey(2);
const C = edKey(3);

function relay(state = new FakeState()) {
  const r = new RelayRoom(state, {});
  let clock = 1_800_000_000_000;
  r.now = () => clock;
  r.tick = (ms) => (clock += ms);
  r.state = state;
  return r;
}

async function connect(r) {
  const ws = new FakeSocket();
  await r.accept(ws);
  const [challenge] = ws.take();
  return { ws, challenge };
}

// Connect and join `room` as `key`; returns the socket and its ready frame.
async function join(r, key, room = ROOM) {
  const { ws, challenge } = await connect(r);
  const sig = key.sign(`seq-relay/v1/auth\n${room}\n${challenge.nonce}`);
  await r.webSocketMessage(ws, JSON.stringify({ t: "hello", room, key: key.pub, sig }));
  return { ws, ready: ws.take() };
}

const send = (r, ws, m) => r.webSocketMessage(ws, JSON.stringify(m));

test("a connection is challenged with a fresh nonce and the protocol name", async () => {
  const r = relay();
  const one = await connect(r);
  const two = await connect(r);
  assert.equal(one.challenge.t, "challenge");
  assert.equal(one.challenge.proto, PROTO);
  assert.match(one.challenge.nonce, /^[0-9a-f]{32}$/);
  assert.notEqual(one.challenge.nonce, two.challenge.nonce);
});

test("joining lists the peers already there and tells them who came", async () => {
  const r = relay();
  const a = await join(r, A);
  assert.deepEqual(a.ready, [{ t: "ready", peers: [] }]);
  const b = await join(r, B);
  assert.deepEqual(b.ready, [{ t: "ready", peers: [A.pub] }]);
  assert.deepEqual(a.ws.take(), [{ t: "peer", key: B.pub, up: true }]);
});

test("a send without `to` reaches everyone else in the room, byte for byte, and never another room", async () => {
  const r = relay();
  const a = await join(r, A);
  const b = await join(r, B);
  const c = await join(r, C);
  const other = await join(r, edKey(9), "1f".repeat(16));
  a.ws.take();
  b.ws.take();
  const data = "c2VhbGVké\u{1f512}";
  await send(r, a.ws, { t: "send", data });
  assert.deepEqual(b.ws.take(), [{ t: "recv", from: A.pub, data }]);
  assert.deepEqual(c.ws.take(), [{ t: "recv", from: A.pub, data }]);
  assert.deepEqual(a.ws.take(), [], "not echoed to the sender");
  assert.deepEqual(other.ws.take(), [], "another room hears nothing");
});

test("a send to one key reaches only that key", async () => {
  const r = relay();
  const a = await join(r, A);
  const b = await join(r, B);
  const c = await join(r, C);
  a.ws.take();
  b.ws.take();
  await send(r, c.ws, { t: "send", to: A.pub, data: "x" });
  assert.deepEqual(a.ws.take(), [{ t: "recv", from: C.pub, data: "x" }]);
  assert.deepEqual(b.ws.take(), []);
});

test("binary frames, pings and frames that are not the protocol are ignored once joined", async () => {
  const r = relay();
  const a = await join(r, A);
  const b = await join(r, B);
  a.ws.take();
  await r.webSocketMessage(a.ws, new Uint8Array([1, 2, 3]).buffer);
  await send(r, a.ws, { t: "ping" });
  await r.webSocketMessage(a.ws, "not json");
  await send(r, a.ws, { t: "send", data: 5 });
  assert.deepEqual(b.ws.take(), []);
  assert.equal(a.ws.closed, null);
});

test("a hello that does not check is refused: wrong nonce, wrong room, bad key, weak key, not a hello", async () => {
  const r = relay();
  const cases = [
    (n) => ({ t: "hello", room: ROOM, key: A.pub, sig: A.sign(`seq-relay/v1/auth\n${ROOM}\nreplayed`) }),
    (n) => ({ t: "hello", room: ROOM, key: A.pub, sig: A.sign(`seq-relay/v1/auth\n${"1f".repeat(16)}\n${n}`) }),
    (n) => ({ t: "hello", room: ROOM, key: B.pub, sig: A.sign(`seq-relay/v1/auth\n${ROOM}\n${n}`) }),
    (n) => ({ t: "hello", room: ROOM.toUpperCase(), key: A.pub, sig: A.sign(`seq-relay/v1/auth\n${ROOM.toUpperCase()}\n${n}`) }),
    // The identity point: a small-order key whose signatures anyone can forge.
    () => ({ t: "hello", room: ROOM, key: "01" + "00".repeat(31), sig: "01" + "00".repeat(63) }),
  ];
  for (const make of cases) {
    const { ws, challenge } = await connect(r);
    await send(r, ws, make(challenge.nonce));
    assert.deepEqual(ws.take(), [{ t: "error", code: "auth" }]);
    assert.ok(ws.closed);
  }
  for (const first of [JSON.stringify({ t: "ping" }), "{", new Uint8Array(4).buffer]) {
    const { ws } = await connect(r);
    await r.webSocketMessage(ws, first);
    assert.deepEqual(ws.take(), [{ t: "error", code: "hello" }]);
    assert.ok(ws.closed);
  }
  assert.equal(r.rooms.size, 0);
});

test("a full room and too many rooms are refused with their codes", async (t) => {
  const { maxPeersPerRoom, maxRooms } = LIMITS;
  t.after(() => Object.assign(LIMITS, { maxPeersPerRoom, maxRooms }));
  Object.assign(LIMITS, { maxPeersPerRoom: 2, maxRooms: 1 });
  const r = relay();
  await join(r, A);
  await join(r, B);
  const c = await join(r, C);
  assert.deepEqual(c.ready, [{ t: "error", code: "room_full" }]);
  assert.ok(c.ws.closed);
  const again = await join(r, A);
  assert.equal(again.ready.at(-1).t, "ready", "the same key may rejoin a full room");
  const elsewhere = await join(r, C, "2f".repeat(16));
  assert.deepEqual(elsewhere.ready, [{ t: "error", code: "too_many_rooms" }]);
});

test("the connection cap answers 503 before any socket is made", async (t) => {
  const { maxConnections } = LIMITS;
  t.after(() => (LIMITS.maxConnections = maxConnections));
  LIMITS.maxConnections = 1;
  const r = relay();
  assert.equal(r.full(), false);
  await connect(r);
  assert.equal(r.full(), true);
});

test("a frame over the cap closes the connection and the room hears it go", async () => {
  const r = relay();
  const a = await join(r, A);
  const b = await join(r, B);
  a.ws.take();
  await r.webSocketMessage(b.ws, JSON.stringify({ t: "send", data: "x".repeat(MAX_FRAME) }));
  assert.equal(b.ws.closed.code, 1009);
  assert.deepEqual(a.ws.take(), [{ t: "peer", key: B.pub, up: false }]);
  const ok = "y".repeat(MAX_FRAME - 64);
  const c = await join(r, C);
  a.ws.take();
  await send(r, c.ws, { t: "send", data: ok });
  assert.equal(a.ws.take()[0].data.length, ok.length, "a frame under the cap goes through");
});

test("closing leaves the room, tells the others and empties the room table", async () => {
  const r = relay();
  const a = await join(r, A);
  const b = await join(r, B);
  a.ws.take();
  await r.webSocketClose(b.ws, 1000, "", true);
  assert.deepEqual(a.ws.take(), [{ t: "peer", key: B.pub, up: false }]);
  await r.webSocketClose(a.ws, 1006, "", false);
  assert.equal(r.rooms.size, 0);
});

test("a newer connection for a key replaces the older one, which leaves no down behind", async () => {
  const r = relay();
  const a = await join(r, A);
  const b1 = await join(r, B);
  a.ws.take();
  const b2 = await join(r, B);
  assert.deepEqual(b2.ready, [{ t: "ready", peers: [A.pub] }]);
  assert.equal(b1.ws.closed.reason, "replaced");
  await r.webSocketClose(b1.ws, 1000, "", true);
  assert.deepEqual(a.ws.take(), [{ t: "peer", key: B.pub, up: true }], "an up again, and no down for the old socket");
  await send(r, a.ws, { t: "send", to: B.pub, data: "z" });
  assert.deepEqual(b2.ws.take(), [{ t: "recv", from: A.pub, data: "z" }]);
});

test("mail for an offline key waits in the blind mailbox and pays out after ready, in order", async () => {
  const r = relay();
  const a = await join(r, A);
  await send(r, a.ws, { t: "send", to: B.pub, data: "one" });
  await send(r, a.ws, { t: "send", to: B.pub, data: "two" });
  const b = await join(r, B);
  assert.deepEqual(b.ready, [
    { t: "ready", peers: [A.pub] },
    { t: "recv", from: A.pub, data: "one" },
    { t: "recv", from: A.pub, data: "two" },
  ]);
  await r.webSocketClose(b.ws, 1000, "", true);
  const again = await join(r, B);
  assert.deepEqual(again.ready, [{ t: "ready", peers: [A.pub] }], "paid out once");
});

test("the mailbox is capped per key and expires after its time", async (t) => {
  const { mailboxPerKey } = LIMITS;
  t.after(() => (LIMITS.mailboxPerKey = mailboxPerKey));
  LIMITS.mailboxPerKey = 2;
  const r = relay();
  const a = await join(r, A);
  for (const data of ["1", "2", "3"]) await send(r, a.ws, { t: "send", to: B.pub, data });
  assert.deepEqual(a.ws.take(), [{ t: "error", code: "mailbox_full" }]);
  r.tick(LIMITS.mailTtlMs + 1);
  await send(r, a.ws, { t: "send", to: C.pub, data: "fresh" });
  const b = await join(r, B);
  assert.deepEqual(b.ready, [{ t: "ready", peers: [A.pub] }], "expired mail is not paid out");
  const c = await join(r, C);
  assert.equal(c.ready.at(-1).data, "fresh");
});

test("a sender over the frame rate loses the excess", async () => {
  const r = relay();
  const a = await join(r, A);
  const b = await join(r, B);
  a.ws.take();
  for (let i = 0; i < LIMITS.framesPerSec * 2 + 10; i++) await send(r, b.ws, { t: "send", data: String(i) });
  assert.equal(a.ws.take().length, LIMITS.framesPerSec * 2);
  r.tick(1000);
  await send(r, b.ws, { t: "send", data: "later" });
  assert.equal(a.ws.take().length, 1, "the budget refills");
});

test("after hibernation a new object rebuilds the rooms from the sockets and keeps forwarding", async () => {
  const state = new FakeState();
  const r = relay(state);
  const a = await join(r, A);
  const b = await join(r, B);
  a.ws.take();
  const woken = relay(state);
  await send(woken, b.ws, { t: "send", data: "after" });
  assert.deepEqual(a.ws.take(), [{ t: "recv", from: B.pub, data: "after" }]);
  await woken.webSocketClose(a.ws, 1000, "", true);
  assert.deepEqual(b.ws.take(), [{ t: "peer", key: A.pub, up: false }]);
});

test("the alarm closes a socket that never said hello and one that went idle", async () => {
  const r = relay();
  const a = await join(r, A);
  const b = await join(r, B);
  a.ws.take();
  const { ws: silent } = await connect(r);
  assert.ok(r.state.alarm !== null, "a new socket arms the alarm");
  r.tick(LIMITS.helloTimeoutMs + 1);
  await send(r, a.ws, { t: "ping" });
  await r.alarm();
  assert.deepEqual(silent.take(), [{ t: "error", code: "hello" }]);
  assert.ok(silent.closed);
  assert.equal(b.ws.closed, null);
  r.tick(LIMITS.idleTimeoutMs - LIMITS.helloTimeoutMs);
  await r.alarm();
  assert.equal(b.ws.closed.reason, "idle");
  assert.equal(a.ws.closed, null, "a socket that pinged stays");
  assert.deepEqual(a.ws.take(), [{ t: "peer", key: B.pub, up: false }]);
  assert.equal(r.state.alarm, r.now() - (LIMITS.idleTimeoutMs - LIMITS.helloTimeoutMs) + LIMITS.idleTimeoutMs + 1000);
});

test("a request that is not a WebSocket upgrade is told so", async () => {
  const r = relay();
  const res = await r.fetch(new Request("https://relay.test/"));
  assert.equal(res.status, 426);
});

// ---- review regressions ----

test("a hello that arrives after its deadline is refused at once, without waiting for the alarm", async () => {
  const r = relay();
  const { ws, challenge } = await connect(r);
  r.tick(10_500);
  await send(r, ws, { t: "hello", room: ROOM, key: A.pub, sig: A.sign(`seq-relay/v1/auth\n${ROOM}\n${challenge.nonce}`) });
  assert.deepEqual(ws.take(), [{ t: "error", code: "hello" }]);
  assert.ok(ws.closed);
  assert.equal(r.rooms.size, 0);
});

test("the mailbox is capped in bytes per key and per room, not only in envelopes", async (t) => {
  const { mailboxBytesPerKey, mailboxBytesPerRoom } = LIMITS;
  t.after(() => Object.assign(LIMITS, { mailboxBytesPerKey, mailboxBytesPerRoom }));
  Object.assign(LIMITS, { mailboxBytesPerKey: 1000, mailboxBytesPerRoom: 1500 });
  const r = relay();
  const a = await join(r, A);
  await send(r, a.ws, { t: "send", to: B.pub, data: "x".repeat(600) });
  await send(r, a.ws, { t: "send", to: B.pub, data: "y".repeat(600) });
  assert.deepEqual(a.ws.take(), [{ t: "error", code: "mailbox_full" }], "over the key's bytes");
  await send(r, a.ws, { t: "send", to: C.pub, data: "z".repeat(600) });
  await send(r, a.ws, { t: "send", to: C.pub, data: "w".repeat(400) });
  assert.deepEqual(a.ws.take(), [{ t: "error", code: "mailbox_full" }], "over the room's bytes");
  const b = await join(r, B);
  assert.deepEqual(b.ready.slice(1).map((f) => f.data.length), [600]);
});

// The payout is paced: one batch (16 envelopes, 1 MiB) in the join's own turn, then one batch per short alarm, so a
// join never hands workerd a key's whole box at once. (This replaces a test that took the whole box in the join's
// turn: that payout is what the review bounded.)
test("the mailbox pays out one bounded batch per turn: on join, then on short alarms, in order", async () => {
  const state = new FakeState();
  const exec = state.storage.sql.exec;
  let widest = 0;
  state.storage.sql.exec = (sql, ...args) => {
    const c = exec(sql, ...args);
    if (/SELECT .*data/.test(sql)) widest = Math.max(widest, c.toArray().length);
    return c;
  };
  const r = relay(state);
  const a = await join(r, A);
  const big = (i) => String(i).padEnd(100 * 1024, ".");
  for (let i = 0; i < 64; i++) await send(r, a.ws, { t: "send", to: B.pub, data: big(i) });
  const b = await join(r, B);
  const turns = [b.ready.slice(1)];
  assert.ok(state.alarm <= r.now() + 100, "more is owed, so the alarm comes back soon");
  while (turns.at(-1).length > 0) {
    r.tick(100);
    await r.alarm();
    turns.push(b.ws.take());
  }
  const sizes = turns.map((t) => t.reduce((n, f) => n + f.data.length, 0));
  assert.ok(sizes.every((n) => n <= 1024 * 1024), `a turn sent ${Math.max(...sizes)} bytes`);
  assert.ok(turns[0].length > 0 && turns.length > 3, "paid out over several turns");
  assert.deepEqual(turns.flat().map((f) => f.data), Array.from({ length: 64 }, (_, i) => big(i)));
  assert.ok(widest <= 16, `read ${widest} rows at once`);
  assert.equal(b.ws.deserializeAttachment().owed, false);
});

test("a sender over its byte budget loses the excess, though under the frame rate", async () => {
  const r = relay();
  const a = await join(r, A);
  const b = await join(r, B);
  a.ws.take();
  const data = "x".repeat(1400 * 1024);
  for (let i = 0; i < 6; i++) await send(r, b.ws, { t: "send", data });
  assert.equal(a.ws.take().length, 5, "a burst of 8 MiB, then dropped");
  r.tick(1000);
  await send(r, b.ws, { t: "send", data });
  assert.equal(a.ws.take().length, 1, "4 MiB a second refills");
  assert.equal(b.ws.closed, null, "dropped, not closed, as seq-relay drops over-rate frames");
});

test("a failed send stops payout and retains undelivered mail for reconnect", async () => {
  const state = new FakeState();
  const r = relay(state);
  const a = await join(r, A);
  const msg = (i) => `m${i}`;
  for (let i = 0; i < 48; i++) await send(r, a.ws, { t: "send", to: B.pub, data: msg(i) });
  const b1 = await join(r, B);
  const got = b1.ready.slice(1).map((f) => f.data);
  assert.equal(got.length, 16);
  // Fail the second batch on the 4th frame.
  let left = 3;
  const rawSend = b1.ws.send.bind(b1.ws);
  b1.ws.send = (text) => {
    if (left-- <= 0) throw new Error("socket closed");
    rawSend(text);
  };
  r.tick(100);
  await r.alarm();
  got.push(...b1.ws.take().map((f) => f.data));
  assert.equal(got.length, 19);
  // Reconnect delivers the remaining 29 messages in order with zero loss.
  const b2 = await join(r, B);
  got.push(...b2.ready.slice(1).map((f) => f.data));
  while (b2.ws.deserializeAttachment().owed) {
    r.tick(100);
    await r.alarm();
    got.push(...b2.ws.take().map((f) => f.data));
  }
  assert.deepEqual(got, Array.from({ length: 48 }, (_, i) => msg(i)));
});

test("two owed peers share one alarm turn's 16-envelope and 1 MiB payout budget", async () => {
  const state = new FakeState();
  const r = relay(state);
  const a = await join(r, A);
  for (let i = 0; i < 24; i++) {
    await send(r, a.ws, { t: "send", to: B.pub, data: `b${i}` });
    await send(r, a.ws, { t: "send", to: C.pub, data: `c${i}` });
  }
  const b = await join(r, B);
  const c = await join(r, C);
  b.ws.take();
  c.ws.take();
  r.tick(100);
  await r.alarm();
  const batchB = b.ws.take().length;
  const batchC = c.ws.take().length;
  assert.ok(batchB + batchC <= 16, `alarm sent ${batchB + batchC} envelopes across two peers`);
  assert.equal(batchB + batchC, 16);
});
