// A tiny static server for the reference app: index.html and the library itself, no dependencies.
import http from "node:http";
import fs from "node:fs";

const port = Number(process.env.PORT) || 4391;
const files = { "/": ["index.html", "text/html; charset=utf-8"], "/roman.js": ["roman.js", "text/javascript; charset=utf-8"] };

http.createServer((req, res) => {
  const hit = files[new URL(req.url, "http://x").pathname];
  if (!hit) { res.writeHead(404).end("not found"); return; }
  res.writeHead(200, { "content-type": hit[1] }).end(fs.readFileSync(new URL(hit[0], import.meta.url)));
}).listen(port, () => console.log(`roman app on http://localhost:${port}`));
