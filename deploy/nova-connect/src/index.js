// Nova Connect on Cloudflare: the account registry (seq-idd) and the relay (seq-relay) in one Worker.
//
//   GET  /health   {"ok":true,"service":"nova-connect"}
//   /v1/...        the registry's HTTP calls, backed by D1 (src/idd.js)
//   WebSocket      any upgrade, on any path, joins the relay: one Durable Object holds every room (src/relay.js)
import { handle } from "./idd.js";

export { RelayRoom } from "./relay.js";

export default {
  async fetch(req, env) {
    if (req.headers.get("upgrade")?.toLowerCase() === "websocket") {
      return env.RELAY_ROOM.get(env.RELAY_ROOM.idFromName("relay")).fetch(req);
    }
    const { pathname } = new URL(req.url);
    if (pathname === "/health" && req.method === "GET") {
      return Response.json({ ok: true, service: "nova-connect" });
    }
    if (pathname.startsWith("/v1/")) return handle(req, env);
    return Response.json({ error: "no such call" }, { status: 404 });
  },
};
