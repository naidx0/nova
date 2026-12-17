// Nova Connect on Cloudflare: the account registry (seq-idd) and the relay (seq-relay) in one Worker.
//
//   GET  /         a page with one button, Open in Nova, that hands the app sequence://connect/<host> (src/landing.js)
//   GET  /add      where an Add a device link opens: its script hands the app sequence://connect/<host>#<invite>
//   GET  /health   {"ok":true,"service":"nova-connect","auth":[...]}: the sign-ins set up, of "github" and "google"
//   /v1/...        the registry's HTTP calls, backed by D1 (src/idd.js)
//   WebSocket      any upgrade, on any path, joins the relay: one Durable Object holds every room (src/relay.js)
import { authMethods, handle } from "./idd.js";
import { addDevice, landing } from "./landing.js";

export { RelayRoom } from "./relay.js";

export default {
  async fetch(req, env) {
    if (req.headers.get("upgrade")?.toLowerCase() === "websocket") {
      return env.RELAY_ROOM.get(env.RELAY_ROOM.idFromName("relay")).fetch(req);
    }
    const url = new URL(req.url);
    const { pathname } = url;
    if (pathname === "/" && req.method === "GET") return landing(url);
    if (pathname === "/add" && req.method === "GET") return addDevice(url);
    if (pathname === "/health" && req.method === "GET") {
      return Response.json({ ok: true, service: "nova-connect", auth: authMethods(env) });
    }
    if (pathname.startsWith("/v1/")) return handle(req, env);
    return Response.json({ error: "no such call" }, { status: 404 });
  },
};
