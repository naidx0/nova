// The hosted member relay: the same two routes as `seqd member-relay` (crates/core/src/memberrelay.rs), on Cloudflare
// Workers with one SQLite-backed Durable Object per box. It stores opaque JSON, has no accounts and reads no bodies.
//
//   POST /box/<box>  queue a JSON body (204). 413 over 256 KB, 400 if not JSON, 429 if the box is full or too busy.
//   GET  /box/<box>  take everything queued for the box and for its post address (200, a JSON array). A `pbx_` post
//                    address is never read (404): a card gives out only that, so a friend can post but not take.
//
// postAddress must match `memberrelay::post_address` in Rust byte for byte.
import { DurableObject } from "cloudflare:workers";

const MAX_BODY = 256 * 1024;
const MAX_QUEUE = 512;
const TTL_MS = 14 * 24 * 3600 * 1000;
// Per box, per minute. A person polls about once a minute; an invite is a few posts.
const POSTS_PER_MIN = 30;
const GETS_PER_MIN = 60;

const reply = (status, body) =>
  new Response(body === undefined ? null : JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });

export default {
  async fetch(req, env) {
    const m = new URL(req.url).pathname.match(/^\/box\/([A-Za-z0-9_-]{16,128})$/);
    if (!m) return reply(404, { error: "no such path" });
    if (req.method !== "GET" && req.method !== "POST") return reply(405, { error: "GET or POST" });
    if (req.method === "POST" && Number(req.headers.get("content-length") || 0) > MAX_BODY) {
      return reply(413, { error: "too large" });
    }
    if (req.method === "POST") return env.BOX.get(env.BOX.idFromName(m[1])).fetch(req);
    if (m[1].startsWith("pbx_")) return reply(404, { error: "a post address cannot be read" });
    // The holder's secret takes what was posted to its post address, and what an older card posted to the secret.
    const taken = [];
    for (const name of [m[1], await postAddress(m[1])]) {
      const r = await env.BOX.get(env.BOX.idFromName(name)).fetch(req.url, { method: "GET" });
      if (r.status !== 200) return r;
      taken.push(...(await r.json()));
    }
    return new Response(JSON.stringify(taken), { status: 200, headers: { "content-type": "application/json" } });
  },
};

async function postAddress(secret) {
  const h = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(`seq-member-relay-post\0${secret}`));
  const hex = [...new Uint8Array(h)].map((b) => b.toString(16).padStart(2, "0")).join("");
  return `pbx_${hex.slice(0, 40)}`;
}

export class Box extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.sql.exec(
      "CREATE TABLE IF NOT EXISTS msg (id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, body TEXT NOT NULL)",
    );
    this.posts = [];
    this.gets = [];
  }

  // True when this call is over `limit` in the last minute; otherwise records it.
  busy(log, limit) {
    const now = Date.now();
    while (log.length && now - log[0] > 60_000) log.shift();
    if (log.length >= limit) return true;
    log.push(now);
    return false;
  }

  async fetch(req) {
    const cutoff = Date.now() - TTL_MS;
    this.sql.exec("DELETE FROM msg WHERE at < ?", cutoff);
    if (req.method === "GET") {
      if (this.busy(this.gets, GETS_PER_MIN)) return reply(429, { error: "slow down" });
      const rows = this.sql.exec("SELECT body FROM msg ORDER BY id").toArray();
      this.sql.exec("DELETE FROM msg");
      return new Response(`[${rows.map((r) => r.body).join(",")}]`, {
        status: 200,
        headers: { "content-type": "application/json" },
      });
    }
    if (this.busy(this.posts, POSTS_PER_MIN)) return reply(429, { error: "slow down" });
    const body = await req.text();
    if (new TextEncoder().encode(body).length > MAX_BODY) return reply(413, { error: "too large" });
    try {
      JSON.parse(body);
    } catch {
      return reply(400, { error: "not json" });
    }
    const n = this.sql.exec("SELECT COUNT(*) AS n FROM msg").one().n;
    if (n >= MAX_QUEUE) return reply(429, { error: "box full" });
    this.sql.exec("INSERT INTO msg (at, body) VALUES (?, ?)", Date.now(), body);
    // Free the storage of a box nobody collects from once its oldest message has expired.
    if ((await this.ctx.storage.getAlarm()) === null) await this.ctx.storage.setAlarm(Date.now() + TTL_MS + 60_000);
    return reply(204);
  }

  async alarm() {
    this.sql.exec("DELETE FROM msg WHERE at < ?", Date.now() - TTL_MS);
    const oldest = this.sql.exec("SELECT MIN(at) AS at FROM msg").one().at;
    if (oldest === null) await this.ctx.storage.deleteAll();
    else await this.ctx.storage.setAlarm(oldest + TTL_MS + 60_000);
  }
}
