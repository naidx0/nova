// Two signed clients in one seq-relay room (the handshake of scripts/relay-clients.mjs): the time both take to join,
// then `n` sequential ping-pongs A -> B -> A, each round trip in ms. Sequential stays far under the relay's 200 frames/s.
import { generateKeyPairSync, sign } from "node:crypto";

const ROOM = "5eb63bbbe01eeed093cb22bb8f5acdc3";
const hex = (b) => Buffer.from(b).toString("hex");

function join(url) {
  return new Promise((resolve, reject) => {
    const { publicKey, privateKey } = generateKeyPairSync("ed25519");
    const key = hex(Buffer.from(publicKey.export({ format: "jwk" }).x, "base64url"));
    const ws = new WebSocket(url);
    ws.onmessage = (ev) => {
      const m = JSON.parse(ev.data);
      if (m.t === "challenge") {
        const sig = hex(sign(null, Buffer.from(`seq-relay/v1/auth\n${ROOM}\n${m.nonce}`), privateKey));
        ws.send(JSON.stringify({ t: "hello", room: ROOM, key, sig }));
      } else if (m.t === "ready") resolve({ ws, key });
      else if (m.t === "error") reject(new Error(m.code));
    };
    ws.onerror = () => reject(new Error(`cannot reach ${url}`));
  });
}

export async function relayRoundTrips(url, n) {
  const t0 = performance.now();
  const [a, b] = await Promise.all([join(url), join(url)]);
  const join_ms = performance.now() - t0;
  b.ws.onmessage = (ev) => {
    const m = JSON.parse(ev.data);
    if (m.t === "recv") b.ws.send(JSON.stringify({ t: "send", to: a.key, data: m.data }));
  };
  const rtt = [];
  for (let i = 0; i < n; i++) {
    const t = performance.now();
    await new Promise((res, rej) => {
      const timer = setTimeout(() => rej(new Error(`no pong for ping ${i}`)), 5000);
      a.ws.onmessage = (ev) => {
        const m = JSON.parse(ev.data);
        if (m.t === "recv" && m.data === `ping${i}`) (clearTimeout(timer), res());
      };
      a.ws.send(JSON.stringify({ t: "send", to: b.key, data: `ping${i}` }));
    });
    rtt.push(performance.now() - t);
  }
  a.ws.close();
  b.ws.close();
  return { join_ms, rtt };
}
