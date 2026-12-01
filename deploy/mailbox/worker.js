// Private to naidx0/codeforge. Before any public copy (a Deploy to Cloudflare template repo), review it for secrets
// and account IDs.
// The mailbox: protocol seq-mailbox/1 (README.md). It keeps sealed envelopes for an owner key until that key's
// computer picks them up. One SQLite-backed Durable Object per owner (Mailbox) and one that knows who claimed this
// Worker (Root). It never reads, logs or needs a message's contents.
import { DurableObject } from "cloudflare:workers";

const PROTO = "seq-mailbox/1";
const KEY = /^[0-9a-f]{64}$/;
const SIG = /^[0-9a-f]{128}$/;
const ID = /^[0-9a-f]{32,64}$/;
const BASE64 = /^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/;
const MAX_KEYS = 1024;
const MAX_OWNERS = 256;
const MAX_LIST_BODY = 256 * 1024;
const TOMBSTONE_MS = 20 * 60 * 1000;
const AUTH_MS = 30 * 1000;
const BATCH_ITEMS = 64;
const BATCH_DATA = 768 * 1024;

const DEFAULTS = {
  TTL_MS: 30 * 24 * 3600 * 1000,
  MAX_ITEMS: 1024,
  MAX_BYTES: 64 * 1024 * 1024,
  MAX_PER_SENDER: 256,
  MAX_ITEM_BYTES: 1114112,
  DROPS_PER_MIN: 120,
  AT_SKEW_MS: 10 * 60 * 1000,
};

// A positive integer from a variable, or the default when it is missing or not one.
function limit(env, name) {
  const n = Number(env[name]);
  return Number.isSafeInteger(n) && n > 0 ? n : DEFAULTS[name];
}

// OWNER pins the claimer. Set but malformed, nobody may claim: better than letting the first stranger in.
function pinnedOwner(env) {
  if (env.OWNER === undefined || env.OWNER === "") return null;
  const k = String(env.OWNER).trim().toLowerCase();
  return KEY.test(k) ? k : "invalid";
}

const json = (status, body) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const fail = (status, error) => ({ status, body: { error } });

const utf8 = (s) => new TextEncoder().encode(s);
const fromHex = (h) => Uint8Array.from(h.match(/../g), (b) => parseInt(b, 16));
const toHex = (buf) => [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, "0")).join("");

async function verify(keyHex, sigHex, text) {
  try {
    const key = await crypto.subtle.importKey("raw", fromHex(keyHex), { name: "Ed25519" }, false, ["verify"]);
    return await crypto.subtle.verify({ name: "Ed25519" }, key, fromHex(sigHex), utf8(text));
  } catch {
    return false; // not a valid point
  }
}

function decodeBase64(s) {
  const bin = atob(s);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

function parseJson(text) {
  try {
    const v = JSON.parse(text);
    return v && typeof v === "object" && !Array.isArray(v) ? v : null;
  } catch {
    return null;
  }
}

const isKeyList = (a, max) => Array.isArray(a) && a.length <= max && a.every((k) => typeof k === "string" && KEY.test(k));

// Reads a body up to `max` bytes; null when it is longer.
async function readBody(req, max) {
  if (Number(req.headers.get("content-length") || 0) > max) return null;
  const buf = await req.arrayBuffer();
  return buf.byteLength > max ? null : new TextDecoder().decode(buf);
}

export default {
  async fetch(req, env) {
    const url = new URL(req.url);
    if (url.pathname === "/") {
      return req.method === "GET" ? json(200, { proto: PROTO }) : json(405, { error: "method_not_allowed" });
    }
    const m = url.pathname.match(/^\/m\/([0-9a-f]{64})\/(allow|drop|ws)$/);
    if (!m) return json(404, { error: "not_found" });
    const [, owner, route] = m;
    const box = env.MAILBOX.get(env.MAILBOX.idFromName(owner));

    if (route === "ws") {
      if (req.method !== "GET") return json(405, { error: "method_not_allowed" });
      if (req.headers.get("upgrade")?.toLowerCase() !== "websocket") return json(426, { error: "upgrade_required" });
      return box.fetch(req);
    }

    if (route === "drop") {
      if (req.method !== "POST") return json(405, { error: "method_not_allowed" });
      // Room for the largest item as base64 plus the other fields; anything longer cannot be a valid drop.
      const max = Math.ceil(limit(env, "MAX_ITEM_BYTES") / 3) * 4 + 4096;
      const body = await readBody(req, max);
      if (body === null) return json(413, { error: "too_large" });
      const r = await box.drop(owner, body);
      return json(r.status, r.body);
    }

    if (req.method !== "PUT") return json(405, { error: "method_not_allowed" });
    const r = await putList(env, box, owner, await readBody(req, MAX_LIST_BODY));
    return json(r.status, r.body);
  },
};

async function putList(env, box, owner, body) {
  const msg = body === null ? null : parseJson(body);
  if (!msg || typeof msg.list !== "string" || typeof msg.sig !== "string" || !SIG.test(msg.sig)) {
    return fail(400, "bad_request");
  }
  if (!(await verify(owner, msg.sig, `seq-mailbox/v1/allow\n${msg.list}`))) return fail(403, "bad_sig");
  const list = parseJson(msg.list);
  if (
    !list ||
    list.v !== 1 ||
    list.owner !== owner ||
    !Number.isSafeInteger(list.ver) ||
    list.ver < 0 ||
    !Number.isSafeInteger(list.at) ||
    !isKeyList(list.keys, MAX_KEYS) ||
    !isKeyList(list.owners, MAX_OWNERS)
  ) {
    return fail(400, "bad_request");
  }
  const root = env.ROOT.get(env.ROOT.idFromName("root"));
  const claimer = await root.admit(owner);
  if (!claimer) return fail(403, "not_owner");
  const r = await box.putList(owner, list.ver, [...new Set(list.keys)]);
  if (r.status === 200 && claimer === owner) await root.setOwners(owner, list.ver, [...new Set(list.owners)]);
  return r;
}

// Who claimed this Worker, and the other keys the claimer lets keep a mailbox here.
export class Root extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.sql.exec(
      "CREATE TABLE IF NOT EXISTS claim (k INTEGER PRIMARY KEY CHECK (k = 1), owner TEXT NOT NULL, " +
        "ver INTEGER NOT NULL, owners TEXT NOT NULL)",
    );
  }

  // The claimer when `owner` may store a list (claiming the Worker if nobody has), else null.
  admit(owner) {
    const row = this.sql.exec("SELECT owner, owners FROM claim").toArray()[0];
    const pinned = pinnedOwner(this.env);
    if (pinned === "invalid") return null;
    const claimer = pinned ?? row?.owner ?? owner;
    if (!row && !pinned) this.sql.exec("INSERT INTO claim (k, owner, ver, owners) VALUES (1, ?, -1, '[]')", owner);
    if (owner === claimer) return claimer;
    // Owners only count when they were set by this claimer (OWNER may have changed since).
    return row?.owner === claimer && JSON.parse(row.owners).includes(owner) ? claimer : null;
  }

  setOwners(owner, ver, owners) {
    const row = this.sql.exec("SELECT owner, ver FROM claim").toArray()[0];
    // Two lists in flight from the claimer: the newer one wins.
    if (row && row.owner === owner && row.ver >= ver) return;
    this.sql.exec(
      "INSERT OR REPLACE INTO claim (k, owner, ver, owners) VALUES (1, ?, ?, ?)",
      owner,
      ver,
      JSON.stringify(owners),
    );
  }

  // A wiped mailbox starts its list versions over; the claim and its owners stay until the claimer's next list.
  wiped(owner) {
    this.sql.exec("UPDATE claim SET ver = -1 WHERE owner = ?", owner);
  }
}

// One owner's list, kept envelopes, tombstones of taken ids, and WebSockets.
export class Mailbox extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    // Tables exist only once a list is stored, so a drop to a random key leaves no storage behind.
    this.open = this.sql.exec("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'list'").toArray().length > 0;
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair('{"t":"ping"}', '{"t":"pong"}'));
  }

  createTables() {
    this.sql.exec(`
      CREATE TABLE IF NOT EXISTS list (k INTEGER PRIMARY KEY CHECK (k = 1), owner TEXT NOT NULL, ver INTEGER NOT NULL);
      CREATE TABLE IF NOT EXISTS allowed (key TEXT PRIMARY KEY);
      CREATE TABLE IF NOT EXISTS items (seq INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE,
        sender TEXT NOT NULL, at INTEGER NOT NULL, data TEXT NOT NULL, size INTEGER NOT NULL, stored INTEGER NOT NULL);
      CREATE INDEX IF NOT EXISTS items_sender ON items (sender);
      CREATE INDEX IF NOT EXISTS items_stored ON items (stored);
      CREATE TABLE IF NOT EXISTS taken (id TEXT PRIMARY KEY, t INTEGER NOT NULL);
      CREATE TABLE IF NOT EXISTS hits (sender TEXT NOT NULL, t INTEGER NOT NULL);
      CREATE INDEX IF NOT EXISTS hits_sender ON hits (sender, t);
    `);
    this.open = true;
  }

  owner() {
    return this.sql.exec("SELECT owner FROM list").toArray()[0]?.owner ?? null;
  }

  // Deletes what is past its time (expiry by the Worker's stored time, never the sender's `at`) and closes
  // connections that did not authenticate in time.
  sweep() {
    const now = Date.now();
    if (this.open) {
      this.sql.exec("DELETE FROM items WHERE stored <= ?", now - limit(this.env, "TTL_MS"));
      this.sql.exec("DELETE FROM taken WHERE t <= ?", now - TOMBSTONE_MS);
      this.sql.exec("DELETE FROM hits WHERE t <= ?", now - 60_000);
    }
    for (const ws of this.ctx.getWebSockets()) {
      const a = ws.deserializeAttachment();
      if (a && !a.authed && now - a.t > AUTH_MS) refuse(ws);
    }
  }

  // One alarm: when the oldest kept item expires.
  async rearm() {
    const oldest = this.open ? this.sql.exec("SELECT MIN(stored) AS s FROM items").one().s : null;
    if (oldest === null) return this.ctx.storage.deleteAlarm();
    const when = oldest + limit(this.env, "TTL_MS");
    if ((await this.ctx.storage.getAlarm()) !== when) await this.ctx.storage.setAlarm(when);
  }

  async alarm() {
    this.sweep();
    await this.rearm();
  }

  async putList(owner, ver, keys) {
    this.sweep();
    const stored = this.open ? this.sql.exec("SELECT ver FROM list").toArray()[0] : undefined;
    if (stored && ver <= stored.ver) return fail(409, "stale");
    if (!this.open) this.createTables();
    this.ctx.storage.transactionSync(() => {
      this.sql.exec("INSERT OR REPLACE INTO list (k, owner, ver) VALUES (1, ?, ?)", owner, ver);
      this.sql.exec("DELETE FROM allowed");
      for (const k of keys) this.sql.exec("INSERT INTO allowed (key) VALUES (?)", k);
    });
    return { status: 200, body: { ver } };
  }

  async drop(owner, text) {
    this.sweep();
    if (!this.open || this.owner() !== owner) return fail(404, "no_mailbox");
    const d = parseJson(text);
    if (
      !d ||
      typeof d.from !== "string" ||
      !KEY.test(d.from) ||
      typeof d.id !== "string" ||
      !ID.test(d.id) ||
      !Number.isSafeInteger(d.at) ||
      d.at < 0 ||
      typeof d.data !== "string" ||
      d.data === "" ||
      !BASE64.test(d.data) ||
      typeof d.sig !== "string" ||
      !SIG.test(d.sig)
    ) {
      return fail(400, "bad_request");
    }
    if (this.sql.exec("SELECT 1 FROM allowed WHERE key = ?", d.from).toArray().length === 0) {
      return fail(403, "not_allowed");
    }
    const bytes = decodeBase64(d.data);
    const sha = toHex(await crypto.subtle.digest("SHA-256", bytes));
    if (!(await verify(d.from, d.sig, `seq-mailbox/v1/drop\n${owner}\n${d.id}\n${d.at}\n${sha}`))) {
      return fail(403, "bad_sig");
    }
    const now = Date.now();
    if (Math.abs(d.at - now) > limit(this.env, "AT_SKEW_MS")) return fail(400, "bad_time");
    if (bytes.length > limit(this.env, "MAX_ITEM_BYTES")) return fail(413, "too_large");
    // The awaits above let other events run, so the list may have been wiped meanwhile.
    if (!this.open) return fail(404, "no_mailbox");
    const seen =
      this.sql.exec("SELECT 1 FROM items WHERE id = ?", d.id).toArray().length > 0 ||
      this.sql.exec("SELECT 1 FROM taken WHERE id = ?", d.id).toArray().length > 0;
    if (seen) return { status: 200, body: { kept: true } };
    const hits = this.sql.exec("SELECT COUNT(*) AS n FROM hits WHERE sender = ?", d.from).one().n;
    if (hits >= limit(this.env, "DROPS_PER_MIN")) return fail(429, "slow_down");
    this.sql.exec("INSERT INTO hits (sender, t) VALUES (?, ?)", d.from, now);
    const box = this.sql.exec("SELECT COUNT(*) AS n, COALESCE(SUM(size), 0) AS bytes FROM items").one();
    const mine = this.sql.exec("SELECT COUNT(*) AS n FROM items WHERE sender = ?", d.from).one().n;
    if (
      box.n >= limit(this.env, "MAX_ITEMS") ||
      box.bytes + bytes.length > limit(this.env, "MAX_BYTES") ||
      mine >= limit(this.env, "MAX_PER_SENDER")
    ) {
      return fail(429, "full");
    }
    this.sql.exec(
      "INSERT INTO items (id, sender, at, data, size, stored) VALUES (?, ?, ?, ?, ?, ?)",
      d.id,
      d.from,
      d.at,
      d.data,
      bytes.length,
      now,
    );
    // Pushed before any await, so a pickup that authenticates meanwhile gets it once, in its backlog or here.
    const mail = JSON.stringify({ t: "mail", items: [{ id: d.id, from: d.from, at: d.at, data: d.data }] });
    for (const ws of this.ctx.getWebSockets()) {
      if (ws.deserializeAttachment()?.authed) ws.send(mail);
    }
    await this.rearm();
    return { status: 200, body: { kept: true } };
  }

  async fetch() {
    this.sweep();
    const owner = this.open ? this.owner() : null;
    if (!owner) return json(404, { error: "no_mailbox" });
    const [client, server] = Object.values(new WebSocketPair());
    this.ctx.acceptWebSocket(server);
    const nonce = toHex(crypto.getRandomValues(new Uint8Array(16)));
    server.serializeAttachment({ owner, nonce, t: Date.now(), used: false, authed: false });
    server.send(JSON.stringify({ t: "challenge", nonce, proto: PROTO }));
    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws, raw) {
    this.sweep();
    const a = ws.deserializeAttachment();
    const msg = typeof raw === "string" ? parseJson(raw) : null;
    if (!a) return refuse(ws);
    if (!this.open || this.owner() !== a.owner) return close(ws, 1000, "wiped");

    if (!a.authed) {
      // A nonce is good for one answer, so it is spent before the await.
      if (msg?.t !== "auth" || a.used || Date.now() - a.t > AUTH_MS || typeof msg.sig !== "string" || !SIG.test(msg.sig)) {
        return refuse(ws);
      }
      ws.serializeAttachment({ ...a, used: true });
      if (!(await verify(a.owner, msg.sig, `seq-mailbox/v1/pickup\n${a.owner}\n${a.nonce}`)) || !this.open) {
        return refuse(ws);
      }
      ws.serializeAttachment({ ...a, used: true, authed: true });
      ws.send(JSON.stringify({ t: "ready" }));
      this.sendBacklog(ws);
      return;
    }

    if (msg?.t === "ack") {
      if (!Array.isArray(msg.ids) || msg.ids.length > 4096 || !msg.ids.every((id) => typeof id === "string" && ID.test(id))) {
        return;
      }
      const now = Date.now();
      this.ctx.storage.transactionSync(() => {
        for (const id of msg.ids) {
          this.sql.exec("DELETE FROM items WHERE id = ?", id);
          this.sql.exec("INSERT OR REPLACE INTO taken (id, t) VALUES (?, ?)", id, now);
        }
      });
      await this.rearm();
    } else if (msg?.t === "wipe") {
      await this.ctx.storage.deleteAlarm();
      await this.ctx.storage.deleteAll();
      this.open = false;
      for (const s of this.ctx.getWebSockets()) close(s, 1000, "wiped");
      await this.env.ROOT.get(this.env.ROOT.idFromName("root")).wiped(a.owner);
    } else if (msg?.t === "auth") {
      refuse(ws); // this nonce was answered already
    }
    // Anything else is ignored, so a newer client can talk to this Worker.
  }

  // Everything kept, oldest first, in messages of at most BATCH_ITEMS items or BATCH_DATA bytes of data.
  sendBacklog(ws) {
    let batch = [];
    let size = 0;
    let after = 0;
    const flush = () => {
      if (batch.length) ws.send(JSON.stringify({ t: "mail", items: batch }));
      batch = [];
      size = 0;
    };
    for (;;) {
      const rows = this.sql
        .exec("SELECT seq, id, sender, at, data FROM items WHERE seq > ? ORDER BY seq LIMIT ?", after, BATCH_ITEMS)
        .toArray();
      if (rows.length === 0) break;
      for (const r of rows) {
        if (batch.length === BATCH_ITEMS || (batch.length > 0 && size + r.data.length > BATCH_DATA)) flush();
        batch.push({ id: r.id, from: r.sender, at: r.at, data: r.data });
        size += r.data.length;
        after = r.seq;
      }
    }
    flush();
  }

  webSocketClose(ws, code) {
    close(ws, code === 1005 || code === 1006 ? 1000 : code, "");
  }

  webSocketError(ws) {
    close(ws, 1011, "error");
  }
}

function refuse(ws) {
  try {
    ws.send(JSON.stringify({ t: "error", code: "auth" }));
  } catch {}
  close(ws, 1008, "auth");
}

function close(ws, code, reason) {
  try {
    ws.close(code, reason);
  } catch {} // closed already
}
