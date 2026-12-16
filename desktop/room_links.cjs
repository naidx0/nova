// Keep the newest link of each kind in memory until the main frame has subscribed, including during cold launch.
const join = (arg) => (/^sequence:\/\/join\/[0-9a-z]{4}(?:-?[0-9a-z]{4}){3}\/?$/i.test(arg) ? arg : undefined);

// sequence://connect/<host>[:port][#fragment]: a Nova Connect Worker's page hands the app its own host. Only a host:
// no userinfo, path, query or IPv6 literal, and a fragment only as one plain token (kept for the app to read).
const label = "[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?";
const CONNECT = new RegExp(`^sequence://connect/((?:${label}\\.)*${label})(?::(\\d{1,5}))?/?(?:#([A-Za-z0-9_-]{1,512}))?$`, "i");
const connect = (arg) => {
  const m = typeof arg === "string" && arg.length <= 1024 && CONNECT.exec(arg);
  if (!m || m[1].length > 253 || (m[2] && !(+m[2] > 0 && +m[2] < 65536))) return undefined;
  const link = { host: m[1].toLowerCase() + (m[2] ? ":" + +m[2] : "") };
  if (m[3]) link.fragment = m[3];
  return link;
};

function inbox(argv, wake, parse) {
  let pending = argv.map(parse).find(Boolean);
  return {
    open(url) {
      const link = parse(url);
      if (!link) return;
      pending = link;
      wake();
    },
    take() {
      const link = pending;
      pending = undefined;
      return link;
    },
  };
}

// The address to save for a connect link's host, once its /health says it is a Nova Connect Worker: https, or http only
// for this computer itself (a local `wrangler dev`). Throws the reason to show otherwise.
async function checkConnect(host, fetch, timeoutMs = 10_000) {
  // From the renderer: anything but a string would read as a host named "undefined" or "8787".
  if (typeof host !== "string") throw Error("That is not a Nova Connect address");
  const link = connect(`sequence://connect/${host}`);
  if (!link || link.fragment) throw Error("That is not a Nova Connect address");
  const name = link.host.replace(/:\d+$/, "");
  const url = (name === "localhost" || name === "127.0.0.1" ? "http://" : "https://") + link.host;
  let res;
  try {
    res = await fetch(url + "/health", { redirect: "error", signal: AbortSignal.timeout(timeoutMs) });
  } catch {
    throw Error(`Nova could not reach ${link.host}. Check that it finished deploying and try again.`);
  }
  // It answered, so it was reached: a body that is not JSON is some other site.
  const health = res.ok ? await res.json().catch(() => null) : null;
  if (health?.ok !== true || health?.service !== "nova-connect") throw Error(`${link.host} is not a Nova Connect`);
  return url;
}

exports.checkConnect = checkConnect;
exports.inbox = (argv, wake) => inbox(argv, wake, join);
exports.connectInbox = (argv, wake) => inbox(argv, wake, connect);
exports.parseConnect = connect;
