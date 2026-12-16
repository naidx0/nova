// Strict Ed25519: what `verify_strict` and `KeyId::from_hex` refuse, the Worker refuses too.
import { test } from "node:test";
import assert from "node:assert/strict";
import { keyFromHex, unhex, verify } from "../src/ed25519.js";
import { edKey } from "./fakes.mjs";

const msg = new TextEncoder().encode("seq-relay/v1/auth\nroom\nnonce");
const IDENTITY = "01" + "00".repeat(31);

test("a real key verifies its own signature and nothing else", async () => {
  const a = edKey(7);
  const sig = unhex(a.sign(msg));
  assert.ok(keyFromHex(a.pub));
  assert.equal(await verify(unhex(a.pub), msg, sig), true);
  assert.equal(await verify(unhex(a.pub), new TextEncoder().encode("other"), sig), false);
  assert.equal(await verify(unhex(edKey(8).pub), msg, sig), false);
});

test("small-order keys are not keys, though WebCrypto alone accepts a forged signature for one", async () => {
  // R = the identity point, S = 0: valid for the identity key over any message under plain verification.
  const forged = new Uint8Array(64);
  forged[0] = 1;
  const k = await crypto.subtle.importKey("raw", unhex(IDENTITY), { name: "Ed25519" }, false, ["verify"]);
  assert.equal(await crypto.subtle.verify({ name: "Ed25519" }, k, forged, msg), true, "the gap this module closes");
  assert.equal(await verify(unhex(IDENTITY), msg, forged), false);
  for (const weak of [
    IDENTITY, // order 1
    "ec" + "ff".repeat(30) + "7f", // y = -1, order 2
    "00".repeat(32), // y = 0, order 4
    "00".repeat(31) + "80", // y = 0 with the sign bit, order 4
  ]) {
    assert.equal(keyFromHex(weak), null, weak);
  }
});

test("a signature whose R is small order or whose S is not reduced is refused", async () => {
  const a = edKey(7);
  const sig = unhex(a.sign(msg));
  const smallR = sig.slice();
  smallR.set(unhex(IDENTITY), 0);
  assert.equal(await verify(unhex(a.pub), msg, smallR), false);
  // S + L encodes the same scalar; only the reduced one is canonical.
  const L = 2n ** 252n + 27742317777372353535851937790883648493n;
  let s = 0n;
  for (let i = 63; i >= 32; i--) s = (s << 8n) | BigInt(sig[i]);
  s += L;
  const big = sig.slice();
  for (let i = 32; i < 64; i++, s >>= 8n) big[i] = Number(s & 0xffn);
  assert.equal(await verify(unhex(a.pub), msg, big), false);
});

test("only 64 lowercase hex characters name a key", () => {
  const a = edKey(7);
  assert.equal(keyFromHex(a.pub.toUpperCase()), null);
  assert.equal(keyFromHex(a.pub.slice(2)), null);
  assert.equal(keyFromHex(a.pub + "00"), null);
  assert.equal(keyFromHex("zz".repeat(32)), null);
  assert.equal(keyFromHex(5), null);
});
