// Google Identity Services runs in the system browser. The registered web origin
// is fixed, but the page and its one-use callback belong only to this sign-in.
const { createServer } = require("node:http");
const { randomBytes } = require("node:crypto");

exports.googleLogin = function googleLogin(client, open, port = 47831) {
  if (!/^[\w.-]+\.apps\.googleusercontent\.com$/.test(client))
    throw Error("Invalid Google client ID");
  const path = "/" + randomBytes(32).toString("hex");
  const nonce = randomBytes(24).toString("base64");
  let resolve, reject;
  const promise = new Promise((yes, no) => { resolve = yes; reject = no; });
  let origin, used = false;
  const server = createServer((req, res) => {
    const deny = () => res.writeHead(403).end();
    res.setHeader("Cache-Control", "no-store");
    res.setHeader("Referrer-Policy", "same-origin");
    if (used || req.url !== path || "http://" + req.headers.host !== origin) return deny();
    if (req.method === "GET") {
      res.setHeader("Content-Type", "text/html; charset=utf-8");
      res.setHeader("Content-Security-Policy",
        "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; " +
        "script-src 'nonce-" + nonce + "' https://accounts.google.com/gsi/; " +
        "style-src https://accounts.google.com/gsi/ 'unsafe-inline'; " +
        "frame-src https://accounts.google.com/gsi/; connect-src 'self' https://accounts.google.com/gsi/");
      return res.end(`<!doctype html><title>Nova Connect</title><h1>Nova Connect</h1>
        <div id="signin">Sign in with Google to link this computer.</div>
        <script src="https://accounts.google.com/gsi/client"></script>
        <script nonce="${nonce}">
        const target = document.getElementById("signin");
        google.accounts.id.initialize({client_id: "${client}", callback: async ({credential}) => {
          target.textContent = "Return to Nova to check your sign-in.";
          await fetch(location.pathname, {method: "POST", body: credential});
        }});
        google.accounts.id.renderButton(target, {type: "standard"});
        </script>`);
    }
    if (req.method !== "POST" || req.headers.origin !== origin ||
        !/^text\/plain\b/.test(req.headers["content-type"] || "") ||
        !(Number(req.headers["content-length"]) <= 16384)) return deny();
    let body = "";
    req.setEncoding("utf8");
    req.on("data", (chunk) => { body += chunk; });
    req.on("end", () => {
      if (used || !body) return deny();
      used = true;
      res.writeHead(200, { Connection: "close" }).end();
      resolve(body);
    });
  });
  const cancel = () => reject(Error("Google sign-in cancelled"));
  const timer = setTimeout(() => reject(Error("Google sign-in expired")), 300000);
  server.on("error", reject);
  server.listen(port, "127.0.0.1", () => {
    origin = "http://127.0.0.1:" + server.address().port;
    Promise.resolve(open(origin + path)).catch(reject);
  });
  return { cancel, result: promise.finally(() => {
    used = true;
    clearTimeout(timer);
    server.close();
    server.closeIdleConnections();
  }) };
};
