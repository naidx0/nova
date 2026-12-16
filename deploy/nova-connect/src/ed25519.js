// Ed25519 the way the Rust side checks it (ed25519-dalek `verify_strict` and `KeyId::from_hex`): lowercase hex
// only, the key and the signature's R must be real points of large order, S must be canonical, and then WebCrypto
// checks the signature itself. WebCrypto alone accepts small-order keys, whose signatures anyone can forge.

const P = 2n ** 255n - 19n;
const L = 2n ** 252n + 27742317777372353535851937790883648493n;
const D = mod(-121665n * inv(121666n));
const SQRT_M1 = pow(2n, (P - 1n) / 4n);

function mod(a) {
  const r = a % P;
  return r < 0n ? r + P : r;
}

function pow(b, e) {
  let r = 1n;
  b = mod(b);
  while (e > 0n) {
    if (e & 1n) r = mod(r * b);
    b = mod(b * b);
    e >>= 1n;
  }
  return r;
}

function inv(a) {
  return pow(a, P - 2n);
}

function le(bytes) {
  let n = 0n;
  for (let i = bytes.length - 1; i >= 0; i--) n = (n << 8n) | BigInt(bytes[i]);
  return n;
}

// RFC 8032 5.1.3: the point a 32-byte encoding names, or null.
function decompress(bytes) {
  if (bytes.length !== 32) return null;
  const sign = bytes[31] >> 7;
  const y = le(bytes) & ((1n << 255n) - 1n);
  if (y >= P) return null;
  const u = mod(y * y - 1n);
  const v = mod(D * y * y + 1n);
  let x = mod(u * pow(v, 3n) * pow(u * pow(v, 7n), (P - 5n) / 8n));
  const vx2 = mod(v * x * x);
  if (vx2 === mod(-u)) x = mod(x * SQRT_M1);
  else if (vx2 !== u) return null;
  if (x === 0n && sign === 1) return null;
  if (Number(x & 1n) !== sign) x = P - x;
  return [x, y];
}

function add([x1, y1], [x2, y2]) {
  const t = mod(D * x1 * x2 * y1 * y2);
  return [mod((x1 * y2 + y1 * x2) * inv(1n + t)), mod((y1 * y2 + x1 * x2) * inv(1n - t))];
}

function smallOrder(pt) {
  let q = pt;
  for (let i = 0; i < 3; i++) q = add(q, q);
  return q[0] === 0n && q[1] === 1n;
}

export function hex(bytes) {
  return [...bytes].map((b) => b.toString(16).padStart(2, "0")).join("");
}

// Lowercase hex to bytes; null for odd length, uppercase or any other character.
export function unhex(s) {
  if (typeof s !== "string" || s.length % 2 !== 0 || !/^[0-9a-f]*$/.test(s)) return null;
  const out = new Uint8Array(s.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(s.slice(i * 2, i * 2 + 2), 16);
  return out;
}

// `KeyId::from_hex`: 64 lowercase hex characters naming a usable point that is not of small order.
export function keyFromHex(s) {
  const b = unhex(s);
  if (!b || b.length !== 32) return null;
  const pt = decompress(b);
  return pt && !smallOrder(pt) ? b : null;
}

// `verify_strict` over raw bytes: key 32 bytes, signature 64 bytes.
export async function verify(key, msg, sig) {
  if (!keyFromHex(hex(key)) || sig.length !== 64) return false;
  const r = decompress(sig.subarray(0, 32));
  if (!r || smallOrder(r) || le(sig.subarray(32)) >= L) return false;
  try {
    const k = await crypto.subtle.importKey("raw", key, { name: "Ed25519" }, false, ["verify"]);
    return await crypto.subtle.verify({ name: "Ed25519" }, k, sig, msg);
  } catch {
    return false;
  }
}

export async function sha256Hex(...parts) {
  const enc = new TextEncoder();
  const chunks = parts.map((p) => (typeof p === "string" ? enc.encode(p) : p));
  const all = new Uint8Array(chunks.reduce((n, c) => n + c.length, 0));
  let at = 0;
  for (const c of chunks) {
    all.set(c, at);
    at += c.length;
  }
  return hex(new Uint8Array(await crypto.subtle.digest("SHA-256", all)));
}

export function randomHex(n) {
  return hex(crypto.getRandomValues(new Uint8Array(n)));
}
