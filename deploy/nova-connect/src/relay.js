// The relay: `seq-relay` (crates/seq-relay) as one Durable Object with hibernating WebSockets. Same protocol, same
// limits, same error codes. The room is named only in the hello, after the upgrade, so one object holds every room,
// as the one seq-relay process does. It parses only its own frames and never the envelopes it forwards; the one
// thing it keeps is the blind mailbox: sealed envelopes for an offline key, capped and expiring, paid out on that
// key's next join.
//
//   relay  -> client  {"t":"challenge","nonce":"<32 hex>","proto":"seq-relay/1"}
//   client -> relay   {"t":"hello","room":"<32..64 hex>","key":"<64 hex>","sig":"<128 hex>"}
//   relay  -> client  {"t":"ready","peers":["<key>", ...]}             or {"t":"error","code":"auth"}
//   client -> relay   {"t":"send","to":"<key>","data":"<envelope>"}  (no "to": everyone else in the room)
//   relay  -> client  {"t":"recv","from":"<key>","data":"<envelope>"}
//   relay  -> client  {"t":"peer","key":"<key>","up":true|false}
//   client -> relay   {"t":"ping"}                                    (keeps an idle connection open)
import { randomHex, unhex, verify } from "./ed25519.js";

export const PROTO = "seq-relay/1";
// One sealed envelope (a 1 MiB envelope, sealed and base64 encoded: about 1.33 MiB) plus the JSON around it.
export const MAX_FRAME = 1536 * 1024;
const AUTH_DOMAIN = "seq-relay/v1/auth\n";

// `Config::default()` in crates/seq-relay/src/server.rs.
export const LIMITS = {
  maxRooms: 1024,
  maxPeersPerRoom: 64,
  maxConnections: 4096,
  framesPerSec: 200,
  // Bytes a connection may send per second, with a burst of twice that (at least a full frame). seq-relay has no byte
  // rate; here it keeps what one sender can make the isolate copy out far below its 128 MB.
  bytesPerSec: 4 * 1024 * 1024,
  helloTimeoutMs: 10_000,
  idleTimeoutMs: 120_000,
  mailboxPerKey: 64,
  mailboxPerRoom: 2048,
  // Bytes as well as envelopes, which seq-relay keeps in process memory: here a payout must fit in an isolate's
  // 128 MB, and the boxes in the object's storage.
  mailboxBytesPerKey: 8 * 1024 * 1024,
  mailboxBytesPerRoom: 64 * 1024 * 1024,
  mailTtlMs: 7 * 24 * 3600 * 1000,
};
// One payout batch: at most this many envelopes and bytes (always at least one envelope), then the rest a short
// alarm later, so a join never hands workerd a whole box in one turn.
const PAYOUT_PAGE = 16;
const PAYOUT_BYTES = 1024 * 1024;
const PAYOUT_GAP_MS = 100;

export function validRoom(room) {
  return typeof room === "string" && room.length >= 32 && room.length <= 64 && room.length % 2 === 0 && /^[0-9a-f]*$/.test(room);
}

export async function verifyHello(room, key, sig, nonce) {
  const k = unhex(key);
  const s = unhex(sig);
  if (!k || k.length !== 32 || !s || s.length !== 64 || !validRoom(room)) return false;
  return verify(k, new TextEncoder().encode(`${AUTH_DOMAIN}${room}\n${nonce}`), s);
}

const frame = (m) => JSON.stringify(m);

function utf8Length(s) {
  let n = s.length;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c >= 0x80) n += c < 0x800 || (c >= 0xd800 && c <= 0xdfff) ? 1 : 2;
  }
  return n;
}

export class RelayRoom {
  constructor(ctx, env) {
    this.ctx = ctx;
    this.env = env;
    this.now = () => Date.now();
    this.sql = ctx.storage.sql;
    this.sql.exec(
      "CREATE TABLE IF NOT EXISTS mail (id INTEGER PRIMARY KEY AUTOINCREMENT, room TEXT NOT NULL, key TEXT NOT NULL, sender TEXT NOT NULL, data TEXT NOT NULL, bytes INTEGER NOT NULL, at INTEGER NOT NULL)",
    );
    this.sql.exec("CREATE INDEX IF NOT EXISTS mail_box ON mail (room, key, id)");
    this.sql.exec("CREATE INDEX IF NOT EXISTS mail_at ON mail (at)");
    // room -> key -> socket, rebuilt from the sockets' attachments each time the object wakes.
    this.rooms = new Map();
    // Token buckets live in memory: a woken object starts every socket at a full burst.
    this.buckets = new WeakMap();
    for (const ws of ctx.getWebSockets()) {
      const a = ws.deserializeAttachment();
      if (a?.key) this.members(a.room).set(a.key, ws);
    }
  }

  members(room) {
    let r = this.rooms.get(room);
    if (!r) this.rooms.set(room, (r = new Map()));
    return r;
  }

  async fetch(req) {
    if (req.headers.get("upgrade")?.toLowerCase() !== "websocket") {
      return new Response(JSON.stringify({ error: "a relay speaks WebSocket" }), {
        status: 426,
        headers: { "content-type": "application/json" },
      });
    }
    if (this.full()) return new Response(null, { status: 503 });
    const [client, server] = Object.values(new WebSocketPair());
    await this.accept(server);
    return new Response(null, { status: 101, webSocket: client });
  }

  full() {
    return this.ctx.getWebSockets().length >= LIMITS.maxConnections;
  }

  // Take a new socket and challenge it.
  async accept(ws) {
    this.ctx.acceptWebSocket(ws);
    const nonce = randomHex(16);
    const at = this.now();
    ws.serializeAttachment({ nonce, conn: randomHex(8), since: at, last: at });
    ws.send(frame({ t: "challenge", nonce, proto: PROTO }));
    await this.arm(at + LIMITS.helloTimeoutMs + 1000);
  }

  async webSocketMessage(ws, msg) {
    const size = typeof msg === "string" ? utf8Length(msg) : msg.byteLength;
    if (size > MAX_FRAME) return this.drop(ws, 1009, "frame too big");
    const a = ws.deserializeAttachment();
    if (!a) return;
    if (!a.key) return this.hello(ws, a, msg);
    const at = this.now();
    ws.serializeAttachment({ ...a, last: at });
    if (typeof msg !== "string") return;
    if (!this.take(ws, at, size)) return; // over the rate: dropped (the sender's session resends what matters)
    let m;
    try {
      m = JSON.parse(msg);
    } catch {
      return;
    }
    if (m?.t === "send" && typeof m.data === "string" && (m.to == null || typeof m.to === "string")) {
      this.forward(a.room, a.key, m.to ?? null, m.data);
    }
  }

  async hello(ws, a, msg) {
    // The deadline holds on arrival too: the alarm only sweeps sockets that stay silent.
    if (this.now() - a.since > LIMITS.helloTimeoutMs) return this.refuse(ws, "hello");
    let m = null;
    try {
      m = typeof msg === "string" ? JSON.parse(msg) : null;
    } catch {}
    if (m?.t !== "hello" || typeof m.room !== "string" || typeof m.key !== "string" || typeof m.sig !== "string") {
      return this.refuse(ws, "hello");
    }
    if (!(await verifyHello(m.room, m.key, m.sig, a.nonce))) return this.refuse(ws, "auth");
    const room = this.rooms.get(m.room);
    if (!room && this.rooms.size >= LIMITS.maxRooms) return this.refuse(ws, "too_many_rooms");
    if (room && !room.has(m.key) && room.size >= LIMITS.maxPeersPerRoom) return this.refuse(ws, "room_full");
    const members = this.members(m.room);
    const peers = [...members.keys()].filter((k) => k !== m.key);
    const up = frame({ t: "peer", key: m.key, up: true });
    for (const [k, p] of members) if (k !== m.key) send(p, up);
    // A newer connection for the same key replaces the older one, which closes without a "down".
    const old = members.get(m.key);
    members.set(m.key, ws);
    if (old && old !== ws) close(old, 1000, "replaced");
    send(ws, frame({ t: "ready", peers }));
    // The mailbox pays out first, in the order it was filled: one batch now, the rest on short alarms.
    const owed = this.payOut(ws, m.room, m.key);
    ws.serializeAttachment({ ...a, room: m.room, key: m.key, last: this.now(), owed });
    if (owed) await this.arm(this.now() + PAYOUT_GAP_MS);
  }

  // Send one batch of what `key` is owed within the shared turn `budget`; true while more is left.
  payOut(ws, room, key, budget = { count: PAYOUT_PAGE, bytes: PAYOUT_BYTES, any: false }) {
    if (budget.count <= 0) return true;
    const cutoff = this.now() - LIMITS.mailTtlMs;
    const page = this.sql
      .exec("SELECT id, sender, data, bytes, at FROM mail WHERE room = ? AND key = ? ORDER BY id LIMIT ?", room, key, budget.count)
      .toArray();
    let last = null;
    for (const r of page) {
      if (r.at >= cutoff) {
        if (budget.any && r.bytes > budget.bytes) break;
        if (!send(ws, frame({ t: "recv", from: r.sender, data: r.data }))) break;
        budget.count -= 1;
        budget.bytes -= r.bytes;
        budget.any = true;
      }
      last = r.id;
    }
    if (last !== null) this.sql.exec("DELETE FROM mail WHERE room = ? AND key = ? AND id <= ?", room, key, last);
    return this.sql.exec("SELECT COUNT(*) AS n FROM mail WHERE room = ? AND key = ?", room, key).one().n > 0;
  }

  forward(room, from, to, data) {
    const members = this.rooms.get(room);
    if (!members) return;
    const msg = frame({ t: "recv", from, data });
    if (to === null) {
      for (const [k, p] of members) if (k !== from) send(p, msg);
      return;
    }
    const peer = members.get(to);
    if (peer) return void send(peer, msg);
    // Offline: the blind mailbox holds the sealed envelope until the key's next join.
    const at = this.now();
    this.sql.exec("DELETE FROM mail WHERE room = ? AND at < ?", room, at - LIMITS.mailTtlMs);
    const bytes = utf8Length(data);
    const held = (where, ...args) =>
      this.sql.exec(`SELECT COUNT(*) AS n, COALESCE(SUM(bytes), 0) AS b FROM mail WHERE ${where}`, ...args).one();
    const inRoom = held("room = ?", room);
    const forKey = held("room = ? AND key = ?", room, to);
    if (
      inRoom.n >= LIMITS.mailboxPerRoom ||
      forKey.n >= LIMITS.mailboxPerKey ||
      inRoom.b + bytes > LIMITS.mailboxBytesPerRoom ||
      forKey.b + bytes > LIMITS.mailboxBytesPerKey
    ) {
      const sender = members.get(from);
      if (sender) send(sender, frame({ t: "error", code: "mailbox_full" }));
      return;
    }
    this.sql.exec(
      "INSERT INTO mail (room, key, sender, data, bytes, at) VALUES (?, ?, ?, ?, ?, ?)",
      room,
      to,
      from,
      data,
      bytes,
      at,
    );
  }

  // The sender's budget: framesPerSec frames and bytesPerSec bytes a second, each with a burst of twice that.
  take(ws, at, bytes) {
    const frames = LIMITS.framesPerSec;
    const rate = LIMITS.bytesPerSec;
    const burst = Math.max(rate * 2, MAX_FRAME);
    let b = this.buckets.get(ws);
    if (!b) this.buckets.set(ws, (b = { frames: frames * 2, bytes: burst, at }));
    const dt = (at - b.at) / 1000;
    b.frames = Math.min(frames * 2, b.frames + dt * frames);
    b.bytes = Math.min(burst, b.bytes + dt * rate);
    b.at = at;
    if (b.frames < 1 || b.bytes < bytes) return false;
    b.frames -= 1;
    b.bytes -= bytes;
    return true;
  }

  refuse(ws, code) {
    send(ws, frame({ t: "error", code }));
    this.drop(ws, 1008, code);
  }

  // Take a socket out of its room (telling the others it went) and close it.
  drop(ws, code, reason) {
    this.leave(ws);
    close(ws, code, reason);
  }

  leave(ws) {
    const a = ws.deserializeAttachment();
    if (!a?.key) return;
    const members = this.rooms.get(a.room);
    if (!members) return;
    if (members.get(a.key)?.deserializeAttachment()?.conn === a.conn) {
      members.delete(a.key);
      const down = frame({ t: "peer", key: a.key, up: false });
      for (const p of members.values()) send(p, down);
    }
    if (members.size === 0) this.rooms.delete(a.room);
  }

  async webSocketClose(ws, code) {
    this.leave(ws);
    close(ws, code === 1005 || code === 1006 ? 1000 : code, "");
  }

  async webSocketError(ws) {
    this.leave(ws);
  }

  // Pay out the next batch to sockets still owed mail, close sockets past their hello or idle time, expire mail, and
  // wake again at the next deadline only, so an object whose sockets all ping in time sleeps between pings.
  async alarm() {
    const at = this.now();
    let next = Infinity;
    let soon = false;
    const budget = { count: PAYOUT_PAGE, bytes: PAYOUT_BYTES, any: false };
    for (const ws of this.ctx.getWebSockets()) {
      const a = ws.deserializeAttachment();
      if (!a) continue;
      const deadline = a.key ? a.last + LIMITS.idleTimeoutMs : a.since + LIMITS.helloTimeoutMs;
      if (at > deadline) {
        if (a.key) this.drop(ws, 1000, "idle");
        else this.refuse(ws, "hello");
        continue;
      }
      next = Math.min(next, deadline);
      if (a.owed) {
        const owed = this.rooms.get(a.room)?.get(a.key) === ws && this.payOut(ws, a.room, a.key, budget);
        ws.serializeAttachment({ ...a, owed });
        soon ||= owed;
      }
    }
    this.sql.exec("DELETE FROM mail WHERE at < ?", at - LIMITS.mailTtlMs);
    const oldest = this.sql.exec("SELECT MIN(at) AS at FROM mail").one().at;
    if (oldest !== null) next = Math.min(next, oldest + LIMITS.mailTtlMs);
    if (soon) await this.ctx.storage.setAlarm(Math.min(next + 1000, at + PAYOUT_GAP_MS));
    else if (next !== Infinity) await this.ctx.storage.setAlarm(next + 1000);
  }

  async arm(when) {
    const set = await this.ctx.storage.getAlarm();
    if (set === null || set > when) await this.ctx.storage.setAlarm(when);
  }
}

function send(ws, text) {
  try {
    ws.send(text);
    return true;
  } catch {
    return false;
  }
}

function close(ws, code, reason) {
  try {
    ws.serializeAttachment(null);
    ws.close(code, reason);
  } catch {}
}
