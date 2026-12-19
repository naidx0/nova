import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
import type { ConnectInvite } from "../src/api";

// Stylesheets and images are the bundler's: here each is an empty module.
register(
  "data:text/javascript," +
    encodeURIComponent(
      'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; return next(url, context); }',
    ),
);
const g = globalThis as any;
g.window = g;
g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
// The bridge's side of every call: api.ts binds `call` once, so a test answers by setting `bridge`.
let bridge: (method: string, params: any) => Promise<unknown> = async () => null;
g.nova = {
  call: (method: string, params: any) => bridge(method, params),
  listen: () => () => {}, folder: async () => undefined, preview: async () => {},
};

const add = await import("../src/add_device");
const { connect } = await import("../src/api");

const NOW = 1_700_000_000_000;
const LINK = "https://home-connect.example.workers.dev/add#q4Lw-Vb8_xN2cT0aRk7mJe";
const KEY = "ab".repeat(32);
const invite = { state: "waiting", host: "home-connect.example.workers.dev", key: null, name: null,
  expires_at_ms: NOW + 10 * 60 * 1000, link: LINK } satisfies ConnectInvite & { link: string };
const noop = () => {};

function view(v: Parameters<typeof add.AddDeviceView>[0]["view"], more: Partial<Parameters<typeof add.AddDeviceView>[0]> = {}) {
  return { view: v, now: NOW, busy: false, error: "", copied: false, close: noop, copy: noop, allow: noop,
    notMine: noop, restart: noop, ...more };
}

/** The buttons of a rendered element tree, by their text. */
function buttons(node: any, out: Record<string, any> = {}): Record<string, any> {
  if (!node || typeof node !== "object") return out;
  if (Array.isArray(node)) {
    node.forEach((n) => buttons(n, out));
    return out;
  }
  if (node.type === "button") {
    const text = [node.props.children].flat().filter((c: unknown) => typeof c === "string").join("");
    if (text) out[text] = node.props;
  }
  buttons(node.props?.children, out);
  return out;
}

test("Add a device is a labelled modal dialog", () => {
  const html = renderToStaticMarkup(add.AddDeviceView(view({ step: "starting" })));
  assert.match(html, /role="dialog"/);
  assert.match(html, /aria-modal="true"/);
  assert.match(html, /aria-label="Add a device"/);
  assert.match(html, /<h2>Add a device<\/h2>/);
});

test("waiting shows the link as a QR code on its tile, Copy link, the time left and Type code instead", () => {
  const html = renderToStaticMarkup(add.AddDeviceView(view({ step: "waiting", invite })));
  const svg = html.match(/<svg[^>]*class="qrTile"[^>]*>/)?.[0] ?? "";
  assert.match(svg, /role="img"/);
  // A 67-character link is a version 5 code: 37 modules and the quiet zone, five pixels each.
  assert.match(svg, /viewBox="0 0 45 45"/);
  assert.match(svg, /style="--qr-size:225px"/);
  assert.match(html, /<path d="M4 4h7v1h-7z[^"]*" fill="currentColor"/);
  assert.match(html, />Copy link</);
  assert.match(html, />Ends in 10 minutes</);
  assert.match(html, />Type code instead</);
  assert.doesNotMatch(html, /Allow/);
  const copied = renderToStaticMarkup(add.AddDeviceView(view({ step: "waiting", invite }, { copied: true })));
  assert.match(copied, />Copied</);
});

// Nova has no phone client: the new device is another computer, so the link it opens leads, and the same link as a QR
// code waits folded under it for a computer with a camera.
test("waiting leads with opening the link on the new computer, Copy link first, the QR code folded under it", () => {
  const html = renderToStaticMarkup(add.AddDeviceView(view({ step: "waiting", invite })));
  assert.match(html, /<p>Open this link on the new computer, signed in to this account\.<\/p>/);
  assert.doesNotMatch(html, /scan this code/i);
  assert.ok(html.indexOf(">Copy link<") < html.indexOf("qrTile"), "the link before the code");
  assert.match(html, /<details class="inviteQr"><summary>Show as QR code<\/summary><svg[^>]*class="qrTile"/);
  assert.equal(html.match(/class="sq solid"/g)?.length, 1, "one primary: Copy link");
});

test("a link too long for a QR code still offers Copy link and Type code instead", () => {
  const long = { ...invite, link: "https://" + "connect-".repeat(26) + "example.dev/add#q4Lw-Vb8_xN2cT0aRk7mJe" };
  assert.ok(long.link.length > 213);
  const html = renderToStaticMarkup(add.AddDeviceView(view({ step: "waiting", invite: long })));
  assert.doesNotMatch(html, /<svg[^>]*qrTile/);
  assert.match(html, /too long for a QR code/);
  assert.match(html, />Copy link</);
  assert.match(html, />Type code instead</);
});

test("a computer that proved the link is asked about by name, with Allow and Not mine", () => {
  let allowed = 0;
  let refused = 0;
  const props = view({ step: "asking", invite, key: KEY, name: "Studio" }, {
    allow: () => allowed++, notMine: () => refused++,
  });
  const html = renderToStaticMarkup(add.AddDeviceView(props));
  assert.match(html, /<h2>Allow Studio\?<\/h2>/);
  assert.doesNotMatch(html, /qrTile/);
  const found = buttons(add.AddDeviceView(props));
  found["Allow"].onClick();
  found["Not mine"].onClick();
  assert.deepEqual([allowed, refused], [1, 1]);
  const busy = buttons(add.AddDeviceView({ ...props, busy: true }));
  assert.equal(busy["Allowing…"].disabled, true);
  assert.equal(busy["Not mine"].disabled, true);
});

test("only this invite's own events move the window", () => {
  const waiting = { step: "waiting", invite } as const;
  const ev = (state: ConnectInvite["state"], more: Partial<ConnectInvite> = {}): ConnectInvite =>
    ({ state, host: invite.host, key: null, name: null, expires_at_ms: invite.expires_at_ms, ...more });
  assert.deepEqual(add.onInvite(waiting, ev("pending_allow", { key: KEY, name: "Studio" })),
    { step: "asking", invite, key: KEY, name: "Studio" });
  assert.deepEqual(add.onInvite(waiting, ev("expired")), { step: "ended", why: "expired" });
  // Another invite's event (an earlier round), and a proof event with no computer named, change nothing.
  assert.equal(add.onInvite(waiting, ev("pending_allow", { key: KEY, name: "Studio", expires_at_ms: 1 })), waiting);
  assert.equal(add.onInvite(waiting, ev("pending_allow")), waiting);
  const done = { step: "done", name: "Studio" } as const;
  assert.equal(add.onInvite(done, ev("expired")), done);
});

test("the time left counts down in whole minutes", () => {
  assert.equal(add.endsIn(NOW + 600_000, NOW), "Ends in 10 minutes");
  assert.equal(add.endsIn(NOW + 540_001, NOW), "Ends in 10 minutes");
  assert.equal(add.endsIn(NOW + 60_000, NOW), "Ends in 1 minute");
  assert.equal(add.endsIn(NOW + 1, NOW), "Ends in 1 minute");
  assert.equal(add.endsIn(NOW, NOW), "Ended");
});

test("Escape closes the window before anything under it hears the key", () => {
  let closed = 0;
  let busy = false;
  const calls: string[] = [];
  const key = (k: string) => ({ key: k, preventDefault: () => calls.push("default"),
    stopImmediatePropagation: () => calls.push("stop") }) as unknown as KeyboardEvent;
  const on = add.escapeKey(() => closed++, () => busy);
  on(key("Enter"));
  assert.equal(closed, 0);
  on(key("Escape"));
  assert.equal(closed, 1);
  assert.deepEqual(calls, ["default", "stop"]);
  // While Allow is on its way the window stays, and the key still reaches nothing under it.
  busy = true;
  on(key("Escape"));
  assert.equal(closed, 1);
  assert.deepEqual(calls, ["default", "stop", "default", "stop"]);
  // It listens in the capture phase, so it hears the key first.
  const source = readFileSync(new URL("../src/add_device.tsx", import.meta.url), "utf8");
  assert.match(source, /addEventListener\("keydown", key, true\)/);
});

test("only a code still on show is cancelled when the window closes or makes a new one", () => {
  assert.equal(add.live({ step: "waiting", invite }), true);
  assert.equal(add.live({ step: "asking", invite, key: KEY, name: "Studio" }), true);
  for (const v of [{ step: "starting" }, { step: "done", name: "Studio" }, { step: "ended", why: "expired" },
    { step: "ended", why: "refused" }, { step: "ended", why: "failed" }] as const)
    assert.equal(add.live(v), false, JSON.stringify(v));
  const source = readFileSync(new URL("../src/add_device.tsx", import.meta.url), "utf8");
  assert.match(source, /if \(live\(shown\.current\)\) void connect\.invite_cancel\(\)/);
});

test("an ended code offers a new one, and says why it ended", () => {
  for (const [why, words] of [["expired", /ended/], ["refused", /Nothing was added/], ["failed", /no longer works/]] as const) {
    const html = renderToStaticMarkup(add.AddDeviceView(view({ step: "ended", why })));
    assert.match(html, words);
    assert.match(html, />New code</);
  }
  const done = renderToStaticMarkup(add.AddDeviceView(view({ step: "done", name: "Studio" })));
  assert.match(done, /Studio is in your account now/);
  // And what that unlocked, on the computer that said Allow.
  assert.match(done, /Its threads appear in your sidebar\. New threads can run there\./);
});

test("the invite calls reach the bridge as their contract names them", async () => {
  const calls: [string, any][] = [];
  bridge = async (method, params) => {
    calls.push([method, params]);
    return method === "connect.invite_start" ? invite : null;
  };
  assert.equal((await connect.invite_start()).link, LINK);
  await connect.invite_allow(KEY);
  await connect.invite_join(LINK);
  await connect.invite_cancel();
  assert.deepEqual(calls, [
    ["connect.invite_start", undefined],
    ["connect.invite_allow", { key: KEY }],
    ["connect.invite_join", { link: LINK }],
    ["connect.invite_cancel", undefined],
  ]);
});

test("a computer waiting to be admitted can paste the link from its other computer", () => {
  const html = renderToStaticMarkup(<add.JoinDevice />);
  assert.match(html, /<input[^>]*name="link"/);
  assert.match(html, /aria-label="Link from Add a device on your other computer"/);
  assert.match(html, /<button[^>]*disabled=""[^>]*>Join<\/button>/);
});

test("no middle dots in the window or its sources", () => {
  const dot = String.fromCharCode(0xb7);
  for (const file of ["../src/add_device.tsx", "../src/qr.ts"])
    assert.ok(!readFileSync(new URL(file, import.meta.url), "utf8").includes(dot), file);
  for (const v of [{ step: "waiting", invite }, { step: "asking", invite, key: KEY, name: "Studio" }] as const)
    assert.ok(!renderToStaticMarkup(add.AddDeviceView(view(v))).includes(dot));
});
