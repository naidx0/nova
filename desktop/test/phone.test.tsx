import assert from "node:assert/strict";
import { register } from "node:module";
import { test } from "node:test";
import { renderToStaticMarkup } from "react-dom/server";
import type { PhoneStatus } from "../src/api";
import { encode } from "../src/qr";

// The pages import stylesheets and images, which only the bundler reads: here each is an empty module.
register("data:text/javascript," + encodeURIComponent(
  'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; return next(url, context); }'));
const g = globalThis as any;
g.window = g;
g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
g.nova = { platform: "win32", call: async () => null, listen: () => () => {} };
const { PhoneView } = await import("../src/phone");
const noop = () => {};
const NOW = Date.UTC(2026, 11, 21);
const draw = (status?: Partial<PhoneStatus>) => renderToStaticMarkup(<PhoneView now={NOW} busy={false} copied={false}
  connect={noop} copy={noop} turn={noop} forget={noop}
  status={status && { on: true, listening: true, error: null, devices: [], code: null, ...status }} />);
const link = "https://studio.example.github.io/a/#" + "a".repeat(64) + "." + "b".repeat(32) + ".use1-1.relay.n0.iroh.link";

test("the longest link a computer makes fits a code a camera can read", () => {
  assert.ok(encode(link).version <= 10);
});
test("an open code is drawn with its time left, and an ended one is not", () => {
  const open = draw({ code: { link, until_ms: NOW + 9.5 * 60_000 } });
  assert.match(open, /QR code of the link/);
  assert.match(open, /Ends in 10 minutes/);
  assert.doesNotMatch(open, /Connect a phone/);
  const ended = draw({ code: { link, until_ms: NOW } });
  assert.doesNotMatch(ended, /QR code/);
  assert.match(ended, /Connect a phone/);
});
test("access that was never turned on offers one action and no list", () => {
  const html = draw({ on: false });
  assert.match(html, /Connect a phone/);
  assert.doesNotMatch(html, /Phone access/);
});
test("a paired device can still be removed with access off", () => {
  const html = draw({ on: false, devices: [{ key: "k", name: "iPhone", added_ms: NOW, seen_ms: NOW, online: false }] });
  assert.match(html, /aria-label="Remove iPhone"/);
  assert.match(html, /Off: no device can connect/);
});
