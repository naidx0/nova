import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import { createRequire, register } from "node:module";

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
// The bridge's side of every call, recorded: api.ts binds `call` once, so a test answers by setting `bridge`.
let bridge: (method: string, params: any) => Promise<unknown> = async () => null;
const calls: [string, unknown][] = [];
g.nova = {
  call: (method: string, params: any) => {
    calls.push([method, params]);
    return bridge(method, params);
  },
  // What the bridge says on its own (`peers://redeemed` and the rest) reaches whoever listens now.
  listen: (fn: (event: { topic: string; payload: unknown }) => void) => {
    listeners.add(fn);
    return () => listeners.delete(fn);
  },
  folder: async () => undefined, preview: async () => {},
};
const listeners = new Set<(event: { topic: string; payload: unknown }) => void>();

const pages = await import("../src/pages");
const { queries } = await import("../src/api");

const NUMBER = "1a2b 3c4d 5e6f 7a8b 9c0d 1e2f";
const LINK = "sequence://join/ABCD-EFGH";
// Ada's computer Birch made the code: the card is the person's, the target the computer's.
const offer = {
  maker: { key: "ab".repeat(32), name: "Ada", fingerprint: "ab12 cd34" }, kind: "invitation",
  target: { into: "device", name: "Birch" }, expires_at: 1, auto_accept: false, pair_number: NUMBER,
};
const tick = () => new Promise<void>((done) => setImmediate(done));

/** The first element under `node` whose props pass `match`. */
function find(node: any, match: (props: any) => boolean): any {
  if (!node || typeof node !== "object") return undefined;
  if (Array.isArray(node)) {
    for (const child of node) {
      const hit = find(child, match);
      if (hit) return hit;
    }
    return undefined;
  }
  if (node.props && match(node.props)) return node;
  return find(node.props?.children, match);
}
/** A button by its words (an icon beside them is left out). */
const named = (text: string) => (props: any) =>
  props.onClick !== undefined && [props.children].flat().filter((c: unknown) => typeof c === "string").join("") === text;

function handlers() {
  const said: string[] = [];
  const on = new Proxy({}, { get: (_, name: string) => (...args: unknown[]) => said.push([name, ...args].join(" ")) });
  return { on: on as Parameters<typeof pages.PairingView>[0]["on"], said };
}
const idle = { pair: undefined, waiting: [], confirm: [], code: "", offer: undefined, joining: false, busy: false, error: "" };

test("Check only previews a pasted code and Link asks with it: devices_link, trimmed, submit false then true", async () => {
  const seen: unknown[] = [];
  bridge = async (method, params) => {
    seen.push([method, params]);
    return params.submit ? { reply: "pending" } : { offer };
  };
  assert.deepEqual(await pages.pairing.check(`  ${LINK}  `), offer);
  await pages.pairing.check(LINK);
  await pages.pairing.link(LINK);
  assert.deepEqual(seen, [
    ["devices_link", { code: LINK, submit: false }],
    ["devices_link", { code: LINK, submit: false }],
    ["devices_link", { code: LINK, submit: true }],
  ], "a second Check is still only a preview");
});

test("a refused Check or Link is said plainly", async () => {
  // The engine refuses a room or friend code at Check.
  bridge = async () => { throw Error("This is not a pairing code. A room or friend invitation goes in Join."); };
  await assert.rejects(pages.pairing.check(LINK), /not a pairing code/);
  bridge = async () => ({ reply: "refused", why: "expired" });
  await assert.rejects(pages.pairing.check(LINK), /no longer works/);
  await assert.rejects(pages.pairing.link(LINK), /no longer works/);
  bridge = async () => ({ reply: "refused", why: "declined" });
  await assert.rejects(pages.pairing.link(LINK), /said no/);
});

// Changed expectation: the wait was matched to the event by the computer's name, which the preview cuts at 32
// graphemes and the event does not, so a long name never heard its Decline. The Link's request matches it now.
test("a Decline that comes while the second computer waits ends the wait with its reason, by its request", () => {
  const heard = (payload: unknown, topic = "peers://redeemed") => pages.pairing.refusal(topic, payload, "q1");
  const birch = { into: "device", name: "Birch" };
  assert.equal(heard({ reply: "refused", why: "declined", request: "q1", target: birch }), "The other computer said no.");
  assert.match(heard({ reply: "refused", why: "expired", request: "q1", target: birch })!, /no longer works/);
  assert.equal(heard({ reply: "accepted", request: "q1", target: birch }), undefined);
  assert.equal(heard({ reply: "refused", why: "declined", request: "q2", target: birch }), undefined,
    "another wait's refusal (a room's is the Join sheet's)");
  assert.equal(heard({ reply: "refused", why: "declined", target: birch }), undefined, "no request, not ours");
  assert.equal(heard({ reply: "refused", why: "declined", request: "q1", target: { into: "chat", chat_id: "r:1" } }),
    undefined, "a room's refusal with the same request is the Join sheet's");
  assert.equal(heard({ reply: "refused", why: "declined", request: "q1", target: birch }, "peers://profile"), undefined);
  assert.equal(pages.pairing.refusal("peers://redeemed", { reply: "refused", why: "declined" }, undefined), undefined,
    "a Link answered at once waits on nothing");
});

test("Settings, Computers: a Decline ends the wait for a computer whose long name the preview cut", async () => {
  const whole = "家のパソコン🖥️".repeat(6);
  const graphemes = [...new Intl.Segmenter().segment(whole)].map((s) => s.segment);
  assert.ok(graphemes.length > 32);
  // As the engine shows a name another computer sent: 32 graphemes, then an ellipsis.
  const cut = graphemes.slice(0, 32).join("") + "\u2026";
  const long = { ...offer, target: { into: "device", name: cut } };
  bridge = async (method, params) => {
    if (method === "devices_list") return { devices: [], ended: [], waiting: [], confirm: [] };
    if (method === "devices_link") return params.submit ? { reply: "pending", request: "q1" } : { offer: long };
    return null;
  };
  const { JSDOM } = createRequire(import.meta.url)("jsdom");
  const dom = new JSDOM("<main></main>", { url: "https://example.test" });
  const { document } = dom.window as Window;
  const host = document.querySelector("main")!;
  const previous = g.window;
  g.window = Object.assign(dom.window, { nova: g.nova });
  g.document = document;
  g.IS_REACT_ACT_ENVIRONMENT = true;
  const { createRoot } = await import("react-dom/client");
  const root = createRoot(host);
  const button = (text: string) => [...host.querySelectorAll("button")].find((b) => b.textContent === text);
  const say = (payload: unknown) => React.act(async () => {
    for (const fn of [...listeners]) fn({ topic: "peers://redeemed", payload });
  });
  try {
    await React.act(async () => root.render(<pages.Pairing />));
    const input = host.querySelector("input[name=code]") as HTMLInputElement;
    const setValue = Object.getOwnPropertyDescriptor(dom.window.HTMLInputElement.prototype, "value")!.set!;
    await React.act(async () => {
      setValue.call(input, LINK);
      input.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
    });
    await React.act(async () => button("Check")!.click());
    assert.ok(host.textContent!.includes("Link to " + cut), host.textContent!);
    await React.act(async () => button("Link")!.click());
    assert.ok(!!button("Waiting"), "it waits for the other computer");
    await say({ reply: "refused", why: "declined", request: "q2", target: { into: "device", name: whole } });
    assert.ok(!!button("Waiting"), "another wait's refusal leaves this one waiting");
    // The event names the computer whole; the preview named it cut.
    await say({ reply: "refused", why: "declined", request: "q1", target: { into: "device", name: whole } });
    assert.ok(!button("Waiting"), "the wait ends");
    assert.ok(!!host.querySelector("input[name=code]"), "the code field is back");
    assert.match(host.textContent!, /The other computer said no\./);
  } finally {
    await React.act(() => root.unmount());
    dom.window.close();
    g.window = previous;
    delete g.document;
    delete g.IS_REACT_ACT_ENVIRONMENT;
  }
});

test("the paste field checks the code; the offer names the computer and its number; Link and Back act on it", () => {
  const { on, said } = handlers();
  const blank = pages.PairingView({ ...idle, on });
  const html = renderToStaticMarkup(blank);
  assert.match(html, /<input[^>]*name="code"[^>]*>/);
  assert.match(html, /<button[^>]*disabled=""[^>]*>Check<\/button>/, "nothing typed, nothing to check");
  find(blank, (p) => p.name === "code").props.onChange({ target: { value: LINK } });
  const typed = pages.PairingView({ ...idle, code: LINK, on });
  find(typed, (p) => p.onSubmit).props.onSubmit({ preventDefault() {} });
  const offered = pages.PairingView({ ...idle, code: LINK, offer, on });
  const shown = renderToStaticMarkup(offered);
  assert.match(shown, /Link to Birch/);
  assert.ok(shown.includes(NUMBER));
  assert.doesNotMatch(shown, /name="code"/, "the code stays as checked");
  find(offered, (p) => p.onSubmit).props.onSubmit({ preventDefault() {} });
  find(offered, named("Back")).props.onClick();
  assert.deepEqual(said, ["type " + LINK, "check", "join", "back"]);
  assert.doesNotMatch(shown, /Ada/, "the computer's name, not the person's");
  const waiting = pages.PairingView({ ...idle, code: LINK, offer, joining: true, on });
  const joining = renderToStaticMarkup(waiting);
  assert.match(joining, /Waiting for Birch to say yes/);
  assert.match(joining, /<button[^>]*disabled=""[^>]*>Waiting<\/button>/);
  find(waiting, named("Back")).props.onClick();
  assert.equal(said.at(-1), "back", "Back stays while it waits");
  // Once it said yes, its Confirm row takes the place of the wait.
  const asked = renderToStaticMarkup(pages.PairingView({ ...idle, code: LINK, offer, joining: true, on,
    confirm: [{ request: "ab".repeat(32), name: "Birch", pair_number: NUMBER }] }));
  assert.match(asked, /Birch said yes/);
  assert.doesNotMatch(asked, /Waiting/);
});

test("Settings, Computers: Link computer asks for a code, and both computers say yes there with the number shown", async (t) => {
  const lists = {
    devices: [], ended: [],
    waiting: [{ request: "r1", name: "Birch", pair_number: NUMBER }],
    confirm: [{ request: "cd".repeat(32), name: "Aster", pair_number: NUMBER }],
  };
  bridge = async (method) => {
    if (method === "devices_list") return lists;
    if (method === "devices_pair") return { code: "ABCD-EFGH", link: LINK, expires_at: 1, qr: [] };
    return null;
  };
  const listed = queries.query("devices_list", {});
  const leave = listed.subscribe(() => {});
  t.after(leave);
  await tick();
  // The page's own state and calls, drawn by the view: its buttons are the ones the person presses.
  let tree: any;
  function Capture() {
    const page = pages.Pairing();
    tree = pages.PairingView(page.props);
    return page;
  }
  const html = renderToStaticMarkup(<Capture />);
  assert.match(html, /Birch wants to link/);
  assert.match(html, /Aster said yes/);
  assert.equal(html.split(NUMBER).length - 1, 2, "each row shows the number to compare");
  calls.length = 0;
  for (const [button, said] of [
    ["Link computer", ["devices_pair", undefined]],
    ["Allow", ["devices_answer", { request: "r1", yes: true }]],
    ["Decline", ["devices_answer", { request: "r1", yes: false }]],
    ["Confirm", ["devices_confirm", { key: "cd".repeat(32), yes: true }]],
    ["Not mine", ["devices_confirm", { key: "cd".repeat(32), yes: false }]],
  ] as const) {
    find(tree, named(button)).props.onClick();
    await tick();
    assert.deepEqual(calls.filter(([m]) => m !== "devices_list").at(-1), said, button);
  }
});
