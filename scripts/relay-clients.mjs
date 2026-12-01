// Connects N authenticated clients to a seq-relay room, optionally forwards traffic, then idles until killed.
// Usage: node relay-clients.mjs ws://127.0.0.1:PORT N FRAMES BYTES
import { generateKeyPairSync, sign } from "node:crypto";

const [url, n = "2", frames = "0", bytes = "4096"] = process.argv.slice(2);
const room = "5eb63bbbe01eeed093cb22bb8f5acdc3";

function hexOf(buf) {
  return Buffer.from(buf).toString("hex");
}

function join(i) {
  return new Promise((resolve, reject) => {
    const { publicKey, privateKey } = generateKeyPairSync("ed25519");
    const key = hexOf(Buffer.from(publicKey.export({ format: "jwk" }).x, "base64url"));
    const ws = new WebSocket(url);
    let ready = false;
    ws.onmessage = (ev) => {
      const m = JSON.parse(ev.data);
      if (m.t === "challenge") {
        const msg = Buffer.from(`seq-relay/v1/auth\n${room}\n${m.nonce}`);
        const sig = hexOf(sign(null, msg, privateKey));
        ws.send(JSON.stringify({ t: "hello", room, key, sig }));
      } else if (m.t === "ready" && !ready) {
        ready = true;
        resolve({ ws, key });
      } else if (m.t === "error") {
        reject(new Error(m.code));
      }
    };
    ws.onerror = (e) => reject(e);
  });
}

const clients = [];
for (let i = 0; i < Number(n); i++) clients.push(await join(i));
console.log(`joined ${clients.length}`);
if (Number(frames) > 0 && clients.length >= 2) {
  const [a, b] = clients;
  let got = 0;
  const done = new Promise((r) => {
    b.ws.onmessage = (ev) => {
      if (JSON.parse(ev.data).t === "recv" && ++got === Number(frames)) r();
    };
  });
  const data = "x".repeat(Number(bytes));
  for (let i = 0; i < Number(frames); i++) {
    a.ws.send(JSON.stringify({ t: "send", to: b.key, data }));
    if (i % 100 === 99) await new Promise((r) => setTimeout(r, 600));
  }
  await done;
  console.log(`forwarded ${got}`);
}
console.log("idle");
setInterval(() => {}, 1 << 30);
