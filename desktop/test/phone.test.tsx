import assert from "node:assert/strict";
import { register } from "node:module";
import { test } from "node:test";
import { renderToStaticMarkup } from "react-dom/server";
import type { KnownComputers, PhoneStatus } from "../src/api";
import { encode } from "../src/qr";

// The pages import stylesheets and images, which only the bundler reads: here each is an empty module.
register("data:text/javascript," + encodeURIComponent(
  'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; return next(url, context); }'));
const g = globalThis as any;
g.window = g;
g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
g.nova = { platform: "win32", call: async () => null, listen: () => () => {} };
const { PhoneView, ComputersView, introductions } = await import("../src/phone");
const noop = () => {};
// product-copy: begin
const product = "Nova";
// product-copy: end
const NOW = Date.UTC(2026, 11, 21);
const draw = (status?: Partial<PhoneStatus>) => renderToStaticMarkup(<PhoneView now={NOW} busy={false} copied={false}
  connect={noop} copy={noop} turn={noop} forget={noop}
  status={status && { on: true, listening: true, error: null, devices: [], code: null, ...status }} />);
const link = "https://studio.example.github.io/a/#" + "a".repeat(64) + "." + "b".repeat(32) + ".use1-1.relay.n0.iroh.link";

test("the card names the access and compares six digits before Allow", () => {
  for (const role of ["phone", "computer"] as const) {
    const html = draw({pending:[{ key:"k", name:"Pocket", role, digits:"007654", until_ms:NOW+1000 }]});
    assert.match(html,/Pocket wants to connect/);
    assert.match(html,/007 654/);
    assert.match(html,/Not mine/);
    assert.match(html,/>Allow</);
    assert.match(html,role === "phone" ? /No files/ : /each other/);
  }
});
test("an introduction names its source once and lists what Remove would take with it", () => {
  const parent = { key: "b", name: "Birch", role: "computer" as const, online: true, added_ms: NOW, seen_ms: NOW };
  const devices = [parent, { ...parent, key: "c", name: "Cedar", by: "b", chain: ["b"] }];
  const shown = new Set<string>();
  assert.deepEqual(introductions(devices, shown), ["Cedar was added by Birch."]);
  assert.deepEqual(introductions(devices, shown), []);
  const html = draw({ devices });
  assert.match(html, /Added by Birch/);
  assert.match(html, /Also removes Cedar/);
});
test("the longest link a computer makes fits a code a camera can read", () => {
  assert.ok(encode(link).version <= 10);
});
test("an open code is drawn with its time left, and an ended one is not", () => {
  const open = draw({ code: { link, until_ms: NOW + 9.5 * 60_000 } });
  assert.match(open, /QR code of the link/);
  assert.match(open, /Ends in 10 minutes/);
  assert.doesNotMatch(open, /Add a device/);
  const ended = draw({ code: { link, until_ms: NOW } });
  assert.doesNotMatch(ended, /QR code/);
  assert.match(ended, /Add a device/);
});
test("access that was never turned on offers one action and no list", () => {
  const html = draw({ on: false });
  assert.match(html, /Add a device/);
  assert.doesNotMatch(html, /Phone and computer access|Can open this computer/);
});
test("a paired device can still be removed with access off", () => {
  const html = draw({ on: false, devices: [{ key: "k", name: "iPhone", role: "phone", added_ms: NOW, seen_ms: NOW, online: false }] });
  assert.match(html, /aria-label="Remove iPhone"/);
  assert.match(html, /Off: no device can connect/);
});

// Changed on purpose: a phone and a computer use the same link, so there is one button and one code for both.
test("one link serves a phone and a computer, and the card says what each gets", () => {
  const before = draw({ on: false });
  assert.equal(before.match(/Add a device/g)?.length, 1);
  assert.match(before, /your phone, any browser or another computer of your own/);
  const made = draw({ code: { link, until_ms: NOW + 9.5 * 60_000 } });
  assert.match(made, /QR code of the link/);
  assert.match(made, /paste the link/);
  assert.match(made, /Works once\. Ends in 10 minutes/);
  const asks = draw({ pending: [{ key: "k", name: "Birch", role: "computer", digits: "123456", until_ms: NOW + 1000 }] });
  assert.match(asks, /files, terminals and settings\. Only allow your own computer/);
  const listed = draw({ devices: [{ key: "k", name: "Birch", role: "computer", added_ms: NOW, seen_ms: NOW, online: true }] });
  assert.match(listed, /Full control\. Connected now/);
});
test("known computers say whether they answer, and offer Open and Remove", () => {
  const list = (over: Partial<KnownComputers["computers"][number]>) => renderToStaticMarkup(<ComputersView busy={false}
    add={async () => true} open={noop} rename={noop} forget={noop}
    known={{ version: "0.4.1", computers: [{ key: "k", name: "Birch", added_ms: NOW, online: true, version: "0.4.1", ...over }] }} />);
  assert.match(list({}), /<p>Online<\/p>/);
  assert.match(list({ online: null }), /Looking for it/);
  assert.match(list({ online: false }), /Not answering/);
  assert.match(list({ version: "0.4.0" }), new RegExp(`Online with ${product} 0\\.4\\.0, this one is 0\\.4\\.1`));
  for (const act of ["Open Birch", "Remove Birch"]) assert.match(list({}), new RegExp(`aria-label="${act}"`));
});

test("a removal names every computer still waiting for it", () => {
  assert.match(draw({untold:["Laptop"]}),/Laptop has not been told yet/);
});

test("both approval cards explain the shared list before a decision", () => {
  const laptop = {key:"l",name:"Laptop",role:"computer" as const,added_ms:1,seen_ms:1,online:false};
  const pocket = {...laptop,key:"p",name:"Pocket",role:"phone" as const};
  for (const role of ["phone","computer"] as const) {
    const card=(devices: PhoneStatus["devices"])=>draw({devices,pending:[{key:"k",name:"Device",role,digits:"123456",until_ms:NOW+10000}]}).split(">Allow<")[0];
    assert.match(card([laptop,pocket]),/Allow also.*<b>Laptop<\/b>/);
    assert.doesNotMatch(card([pocket]),/Allow also/,"a phone is no computer to share");
    assert.doesNotMatch(card([{...laptop,key:"k"}]),/Allow also/,"itself is no other");
  }
  const joining = {key:"x",name:"Desk",digits:"000000",confirmed:false};
  const digits=(names: string[])=>renderToStaticMarkup(<ComputersView known={{computers:names.map(name=>({key:name,name,added_ms:1,online:true,version:""})),version:"",joining}} busy={false} add={async()=>true} open={noop} rename={noop} forget={noop}/>);
  assert.match(digits([]),/other computers\s+on Desk.*list\..*Digits match/);
  assert.match(digits(["Cedar"]),/with yours: <b>Cedar<\/b>.*Digits match/);
});
