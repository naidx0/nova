import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire, register } from "node:module";
import { readFileSync } from "node:fs";
import { renderToStaticMarkup } from "react-dom/server";
import type { ConnectMachine, SignInMethod } from "../src/api";

// The pages import stylesheets and images, which only the bundler reads: here each is an empty module.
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

const fleet = await import("../src/connect");
const pages = await import("../src/pages");
const { connect, queries } = await import("../src/api");

// The 96-bit code a new computer shows on its own screen.
const CODE = "3f2a 9c01 77de 0b4e 51aa c2f0";
const pending = {
  key: "ab".repeat(32), name: "Studio", this: false, state: "Pending", online: false,
  transport: null, rtt_ms: null, os: null, providers: [],
} satisfies ConnectMachine;

/** The submit event of the Admit form after the person typed `value` into it. */
function typed(value: string) {
  return {
    preventDefault() {},
    currentTarget: { elements: { namedItem: (name: string) => (name === "code" ? { value } : null) } },
  };
}

const settle = async (op: Promise<unknown>) => { await op; };

test("Admit asks for the code shown on the new computer and sends exactly what was typed", async (t) => {
  const admit = t.mock.method(connect, "admit", async () => ({}));
  const form = fleet.Admit({ machine: pending, busy: false, update: settle })!;
  const html = renderToStaticMarkup(form);
  assert.match(html, /<form/);
  const input = html.match(/<input[^>]*>/)?.[0] ?? "";
  assert.match(input, /name="code"/);
  assert.match(input, /required/);
  assert.match(html, /aria-label="[^"]*Studio[^"]*"/);
  assert.match(html, /<button[^>]*>Admit<\/button>/);
  await form.props.onSubmit(typed(" 3F2A9C01 77DE-0B4E 51AA C2F0 "));
  assert.deepEqual(admit.mock.calls[0].arguments, [pending.key, " 3F2A9C01 77DE-0B4E 51AA C2F0 "]);
});

test("Admit never echoes a code from the row and is offered only for another computer that waits", async (t) => {
  const admit = t.mock.method(connect, "admit", async () => ({}));
  // Even a row that carried a fingerprint is never shown nor sent: only what the person typed goes.
  const echo = { ...pending, fingerprint: CODE };
  const form = fleet.Admit({ machine: echo, busy: false, update: settle })!;
  assert.ok(!renderToStaticMarkup(form).includes(CODE));
  await form.props.onSubmit(typed("1111 2222 3333 4444 5555 6666"));
  assert.deepEqual(admit.mock.calls[0].arguments, [pending.key, "1111 2222 3333 4444 5555 6666"]);
  for (const machine of [{ ...pending, this: true }, { ...pending, state: "Active" as const },
    { ...pending, state: "Revoked" as const }])
    assert.equal(fleet.Admit({ machine, busy: false, update: settle }), null);
  assert.match(renderToStaticMarkup(fleet.Admit({ machine: pending, busy: true, update: settle })!),
    /<button[^>]*disabled/);
});

test("A wrong code fails closed: the reason reaches the person and the form does not throw", async (t) => {
  const refusal = "That code is not the one the new computer shows. Check it on that computer and type it again.";
  t.mock.method(connect, "admit", async () => { throw Error(refusal); });
  let shown = "";
  const update = async (op: Promise<unknown>) => {
    try { await op; } catch (e) { shown = (e as Error).message; throw e; }
  };
  const form = fleet.Admit({ machine: pending, busy: false, update })!;
  await form.props.onSubmit(typed("0000"));
  assert.equal(shown, refusal);
});

test("The new computer shows its code and where to type it; the approver's row shows none", () => {
  const mine = renderToStaticMarkup(<pages.MachineIdentity machine={{ ...pending, this: true, fingerprint: CODE }} />);
  assert.match(mine, /Verification code <code>3f2a 9c01 77de 0b4e 51aa c2f0<\/code>/);
  assert.match(mine, /Type this code on a computer this account already trusts/);
  const theirs = renderToStaticMarkup(<pages.MachineIdentity machine={pending} />);
  assert.doesNotMatch(theirs, /<code>/);
  assert.match(theirs, /Pending/);
  assert.match(theirs, /Type the code Studio shows/);
  const active = renderToStaticMarkup(<pages.MachineIdentity machine={{ ...pending, state: "Active", fingerprint: CODE }} />);
  assert.match(active, /Fingerprint <code>3f2a 9c01 77de 0b4e 51aa c2f0<\/code>/);
});

// product-copy: begin
const account = "Nova Connect";
// product-copy: end

test("the profile menu names the person's own account, else this computer's local profile, never an agent plan", async () => {
  const status = (signed_in: boolean) => ({
    signed_in, bound: signed_in, person: signed_in ? { id: "p1", email: "ada@example.test", created_at: 1 } : null,
    machine: null, pending: [], online_count: 1,
  });
  assert.deepEqual(fleet.profileOf(status(true), "Studio"), { name: "ada@example.test", detail: account, signedIn: true });
  assert.deepEqual(fleet.profileOf(status(false), "Studio"), { name: "Studio", detail: "Local profile", signedIn: false });
  assert.deepEqual(fleet.profileOf(undefined, ""), { name: "This computer", detail: "Local profile", signedIn: false });
  const app = (await import("node:fs")).readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  const menu = app.slice(app.indexOf('<Menu label="Account"'), app.indexOf("</Menu>", app.indexOf('<Menu label="Account"')));
  assert.match(menu, /profileOf\(link\.status/);
  assert.doesNotMatch(menu, /active\?\.plan|provider\?\.name|active\?\.name/, "a provider's plan is not the person's profile");
  assert.match(menu, /label="Sign in with GitHub"/);
});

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
const named = (text: string) => (props: any) => props.children === text;

test("a mistyped account server is cleared with Clear: the bridge is told \"\" and the field comes back empty", async () => {
  // The bridge's account.id_url: a GitHub profile typed by mistake.
  let url: string | null = "https://example.invalid/profile";
  const asked: Array<{ method: string; params: any }> = [];
  const was = bridge;
  bridge = async (method: string, params: any) => {
    asked.push({ method, params });
    if (method === "account_set_url") url = params.url || null;
    if (method === "account_url") return { url, from: url ? "setting" : "none" };
    return null;
  };
  try {
    const errors: string[] = [];
    const saved: string[] = [];
    const setup = (server: { url: string | null; from: string }) => pages.ServerSetup({
      server, open: true, toggle() {},
      saved: async (u: string) => { saved.push(u); }, fail: (why: string) => { errors.push(why); },
    });
    const before = setup({ url, from: "setting" });
    const clear = find(before, named("Clear"));
    assert.ok(clear, "a saved URL offers Clear beside Save");
    assert.ok(find(before, named("Save")));
    await clear.props.onClick();
    assert.deepEqual(asked, [{ method: "account_set_url", params: { url: "" } }]);
    assert.deepEqual(saved, [""]);
    assert.deepEqual(errors, []);
    // Read again, the setting is gone: the field is empty and there is nothing left to clear.
    const after = setup(await bridge("account_url", {}) as any);
    assert.equal(url, null);
    assert.ok(!find(after, named("Clear")));
    assert.equal(find(after, (p) => p.name === "server").props.defaultValue, "");
    // Unset, this field is only for an account server of one's own: connecting to Connect is ConnectFirst's, checked.
    assert.match(renderToStaticMarkup(after), /<summary>Another account server<\/summary>/);
    // From the environment there is no field and no Clear: the setting cannot remove it.
    assert.ok(!find(setup({ url: "https://id.example.test", from: "env" }), named("Clear")));
    // A refused clear says why, and nothing counts as saved.
    bridge = async () => { throw new Error("The account server could not be changed"); };
    await find(setup({ url: "https://id.example.test", from: "setting" }), named("Clear")).props.onClick();
    assert.deepEqual(saved, [""]);
    assert.deepEqual(errors, ["The account server could not be changed"]);
  } finally {
    bridge = was;
  }
});

test("yes to a connect link saves the address only after its /health check passes", async () => {
  const asked: Array<{ method: string; params: any }> = [];
  const was = bridge;
  bridge = async (method: string, params: any) => { asked.push({ method, params }); return null; };
  try {
    const checked: string[] = [];
    const url = await fleet.adoptConnect("connect.example.test", async (host: string) => {
      checked.push(host);
      return "https://" + host;
    });
    assert.equal(url, "https://connect.example.test");
    assert.deepEqual(checked, ["connect.example.test"]);
    assert.deepEqual(asked, [{ method: "account_set_url", params: { url: "https://connect.example.test" } }]);
    // The check refuses: nothing is saved, and the reason is what the person sees.
    await assert.rejects(fleet.adoptConnect("bad.example.test", async () => { throw new Error("bad.example.test is not a Connect"); }),
      /bad\.example\.test is not a Connect/);
    await assert.rejects(fleet.adoptConnect("bad.example.test", undefined), /cannot check/);
    assert.equal(asked.length, 1);
  } finally {
    bridge = was;
  }
});

// sequence://connect/<host>#<invite>: an Add a device link opened on a new computer hands the app its server and its
// invite. Signed out the app adopts the server, signs in, and sends the invite once it waits there; signed in and
// waiting on that server it asks to join; anything else is refused, and the invite is let go.
const HOST = "home-connect.example.workers.dev";
const INVITE = "q4Lw-Vb8_xN2cT0aRk7mJe";
const offer = { host: HOST, fragment: INVITE };
const status = (over: Record<string, unknown> = {}) => ({
  signed_in: false, bound: false, person: null, machine: null, pending: [], online_count: 0, ...over,
}) as any;
const mine = (state: ConnectMachine["state"]) => ({ ...pending, this: true, state });
const waiting = status({ signed_in: true, machine: mine("Pending") });
const active = status({ signed_in: true, bound: true, machine: mine("Active") });
const none = { url: null, from: "none" };
const onHost = { url: "https://" + HOST, from: "setting" };

test("a direct Connect refresh fences delayed thread reads on expiry and person changes", async (t) => {
  let link!: ReturnType<typeof fleet.useConnect>;
  function Probe() {
    link = fleet.useConnect();
    return null;
  }
  renderToStaticMarkup(<Probe />);
  const previous = bridge;
  const reads: ((value: string) => void)[] = [];
  let current = status();
  bridge = async (method) => {
    if (method === "connect.status") return current;
    assert.equal(method, "detail");
    return new Promise((resolve) => reads.push(resolve));
  };
  const tick = () => new Promise<void>((resolve) => setImmediate(resolve));
  await link.refreshStatus();
  const thread = queries.query("detail", { thread: "7" });
  const leave = thread.subscribe(() => {});
  t.after(() => { leave(); bridge = previous; });
  assert.equal(reads.length, 1, "a local profile works without signing in");
  reads[0]("local");
  await tick();
  assert.equal(thread.getSnapshot()?.data, "local");
  current = status({ signed_in: true, person: { id: "a" } });
  await link.refreshStatus();
  assert.equal(thread.getSnapshot(), undefined);
  current = status();
  await link.refreshStatus();
  reads[1]("expired");
  await tick();
  assert.equal(thread.getSnapshot(), undefined);
  assert.equal(reads.length, 2);
  current = status({ signed_in: true, person: { id: "b" } });
  await link.refreshStatus();
  current = status({ signed_in: true, person: { id: "c" } });
  await link.refreshStatus();
  reads[2]("before switch");
  await tick();
  assert.equal(thread.getSnapshot(), undefined);
  reads[3]("current");
  await tick();
  assert.equal(thread.getSnapshot()?.data, "current");
});

test("signed out, a connect link with an invite adopts its host, then joins once this computer waits there", async () => {
  assert.equal(fleet.linkUse(offer, status(), false, none), "adopt");
  assert.equal(fleet.linkUse(offer, status(), false, onHost), "adopt", "a saved server is asked about, never kept quietly");
  // Held through the sign-in: kept until this computer waits to be admitted, then sent.
  assert.equal(fleet.inviteFate(status()), "keep");
  assert.equal(fleet.inviteFate(undefined), "keep");
  assert.equal(fleet.inviteFate(status({ signed_in: true })), "keep", "signed in, its row still on its way");
  assert.equal(fleet.inviteFate(waiting), "join");
  // The link sent is the one the other computer made, rebuilt from the host and the invite.
  assert.equal(fleet.inviteLink(offer), `https://${HOST}/add#${INVITE}`);
  assert.equal(fleet.inviteLink({ host: "localhost:8787", fragment: INVITE }), `http://localhost:8787/add#${INVITE}`);
  assert.equal(fleet.inviteLink({ host: "127.0.0.1:8787", fragment: INVITE }), `http://127.0.0.1:8787/add#${INVITE}`);
  assert.equal(fleet.inviteLink({ host: "localhost.example.test", fragment: INVITE }),
    `https://localhost.example.test/add#${INVITE}`, "only this computer itself goes over http");
  const asked: Array<{ method: string; params: any }> = [];
  const was = bridge;
  bridge = async (method: string, params: any) => { asked.push({ method, params }); return { state: "sent", host: HOST }; };
  try {
    await fleet.adoptConnect(HOST, async (host: string) => "https://" + host);
    await connect.invite_join(fleet.inviteLink(offer));
    assert.deepEqual(asked, [
      { method: "account_set_url", params: { url: "https://" + HOST } },
      { method: "connect.invite_join", params: { link: `https://${HOST}/add#${INVITE}` } },
    ]);
  } finally {
    bridge = was;
  }
  // The question says what comes after yes; a link with no invite asks as before.
  const asks = (props: any) => renderToStaticMarkup(pages.ConnectOffer({ host: HOST, busy: false, use() {}, dismiss() {},
    ...props }));
  assert.match(asks({ note: pages.INVITE_NOTE }), /After you sign in, allow this computer on your other one\./);
  assert.doesNotMatch(asks({}), /After you sign in/);
  assert.ok(!asks({ note: pages.INVITE_NOTE }).includes(INVITE), "the invite is never shown");
});

test("signed in and waiting on that very server, a connect link asks to join with its invite", async () => {
  assert.equal(fleet.linkUse(offer, waiting, false, onHost), "join");
  assert.equal(fleet.linkUse(offer, waiting, false, { url: `https://${HOST}/`, from: "env" }), "join",
    "joining changes no server, so one from the environment is fine");
  // Another server, or no invite to send: not used.
  for (const [link, server] of [[offer, { url: "https://other.example.test", from: "setting" }], [{ host: HOST }, onHost]] as const)
    assert.match((fleet.linkUse(link, waiting, false, server) as any).refused, /already signed in here/);
  assert.equal(fleet.linkUse(offer, waiting, false, undefined), "wait", "the address in effect is read first");
  const joined: string[] = [];
  const card = pages.JoinOffer({ host: HOST, join: () => joined.push("join"), dismiss: () => joined.push("dismiss") });
  assert.match(renderToStaticMarkup(card), new RegExp(`Join <b>${HOST.replace(/\./g, "\\.")}</b> with this invite\\?`));
  find(card, named("Join")).props.onClick();
  find(card, named("Not now")).props.onClick();
  assert.deepEqual(joined, ["join", "dismiss"]);
  // The waiting computer's Join field never shows the invite it was handed.
  const add = await import("../src/add_device");
  const html = renderToStaticMarkup(<add.JoinDevice invite={fleet.inviteLink(offer)} took={() => {}} />);
  assert.ok(!html.includes(INVITE), "the invite is sent, never shown");
  assert.match(html, /<input[^>]*name="link"[^>]*value=""/);
});

test("a held invite is sent only to its own server, once, and nothing keeps it once it is let go", async () => {
  assert.equal(fleet.inviteFor(offer, onHost), `https://${HOST}/add#${INVITE}`);
  assert.equal(fleet.inviteFor(offer, { url: "https://other.example.test", from: "setting" }), undefined,
    "a server saved since is not the one the invite is for");
  assert.equal(fleet.inviteFor(offer, undefined), undefined, "the address in effect is read first");
  assert.equal(fleet.inviteFor(undefined, onHost), undefined);
  const add = await import("../src/add_device");
  const sent: { current?: string } = {};
  const link = fleet.inviteLink(offer);
  assert.equal(add.toSend(sent, link), link);
  assert.equal(add.toSend(sent, link), undefined, "sent once");
  assert.equal(add.toSend(sent, undefined), undefined);
  assert.equal(sent.current, undefined, "let go: nothing keeps the invite");
  assert.equal(add.toSend(sent, link), link, "the same link opened again is sent again");
});

test("signed in and already in the account, a connect link is never adopted or joined, and a held invite goes", () => {
  assert.match((fleet.linkUse(offer, active, false, onHost) as any).refused, /already signed in here/);
  assert.equal(fleet.inviteFate(active), "drop");
  assert.equal(fleet.inviteFate(status({ signed_in: true, machine: mine("Revoked") })), "drop", "removed: nothing to join");
  assert.equal(fleet.inviteFate(status({ signed_in: true, bound: true, machine: mine("Pending") })), "drop");
});

test("a connect link is refused when SEQUENCE_ID_URL sets the server or Connect's status cannot be read", () => {
  assert.match((fleet.linkUse(offer, status(), false, { url: "https://id.example.test", from: "env" }) as any).refused,
    /SEQUENCE_ID_URL sets the account server here/);
  assert.match((fleet.linkUse(offer, undefined, true, none) as any).refused,
    /could not check whether this computer is signed in/);
  assert.match((fleet.linkUse(offer, undefined, true, undefined) as any).refused, /could not check/, "before any read too");
  assert.equal(fleet.linkUse(offer, undefined, false, none), "wait", "still reading the status");
  assert.equal(fleet.linkUse(offer, status(), false, undefined), "wait", "still reading the address");
});

test("signed out with no server, a Connect another computer of the person's uses is offered, never set quietly", () => {
  const link = { status: status(), offer() {}, hold() {}, ask() {}, refreshStatus: async () => {} };
  const draw = (server: any) => renderToStaticMarkup(<fleet.ConnectContext.Provider value={link as any}>
    <pages.SignIn server={server} />
  </fleet.ConnectContext.Provider>);
  const found = draw({ ...none, found: HOST });
  assert.match(found, /Use \w+ Connect at <b>home-connect\.example\.workers\.dev<\/b>\?/);
  assert.match(found, /Your other computer uses it\./);
  // Its yes is the sign-in itself now: one click adopts the address, signs in and waits for the other's Allow.
  assert.match(found, /<button class="primary">(<svg.*?<\/svg>)?Sign in with GitHub<\/button>/);
  assert.doesNotMatch(found, /Set up \w+ Connect/, "the offer stands in for the setup until Not now");
  // A server saved here, or one from the environment, is never second-guessed.
  for (const server of [{ ...onHost, found: HOST }, { url: "https://id.example.test", from: "env", found: HOST }])
    assert.doesNotMatch(draw(server), /Your other computer uses it/);
  assert.doesNotMatch(draw(none), /Your other computer uses it/, "control: nothing found, nothing offered");
  assert.match(draw(none), /This is my first computer/);
});

// A second computer of a person who already runs Connect: no server is saved here and none was found, so the screen
// asks first whether Connect is set up on another computer and leads with connecting to it. Deploying again only
// makes Cloudflare refuse the name, or, renamed, a second Worker the first computer never sees.
// product-copy: begin
const WORKER = "nova-connect";
const wrongService = "is not a " + account;
// product-copy: end
const SUB = "rae-lab";

/** The submit event of a form whose field `name` holds `value`. */
function entered(name: string, value: string) {
  return {
    preventDefault() {},
    currentTarget: { elements: { namedItem: (n: string) => (n === name ? { value } : null) } },
  };
}

test("only bare subdomains expand to a Worker, never a host from a link or address", () => {
  const read = pages.connectAddress;
  assert.deepEqual(read("myteam"), { host: `${WORKER}.myteam.workers.dev` });
  assert.deepEqual(read(`https://office/add#${INVITE}`), { host: "office", fragment: INVITE });
  assert.deepEqual(read("http://intranet/"), { host: "intranet" });
  assert.deepEqual(read("office/"), { host: "office" });
  assert.deepEqual(read("office:443"), { host: "office" });
  assert.deepEqual(read("sequence://connect/office"), { host: "office" });
  assert.throws(() => read("sequence://connect/office#"), /link is incomplete.*copy.*again/i);
  assert.deepEqual(read(`sequence://connect/office#${INVITE}`), { host: "office", fragment: INVITE });
  assert.deepEqual(read("https://myteam.workers.dev/"), { host: "myteam.workers.dev" });
});

test("incomplete Add a device links ask for a fresh copy without checking a server", () => {
  const errors: string[] = [];
  const first = pages.ConnectFirst({ busy: false, connect: () => assert.fail("unexpected check"),
    fail: (why) => errors.push(why) });
  const form = find(first, (p) => p.onSubmit);
  for (const suffix of ["", "#", "#short", "#" + INVITE + "!"]) {
    form.props.onSubmit(entered("connect", `https://${HOST}/add${suffix}`));
    assert.match(errors.pop()!, /link is incomplete.*copy.*again/i);
  }
});

for (const choice of ["manual save", "new Connect attempt"]) {
  test(`a late health check cannot save or sign in after a ${choice}`, async (t) => {
    const newer = "https://new.example.test";
    const calls: string[] = [];
    const was = bridge;
    bridge = async (method, params) => {
      calls.push(method === "account_set_url" ? params.url : method);
      if (method === "connect.auth") return { auth: ["github"] };
    };
    let resolve!: (url: string) => void;
    const slow = new Promise<string>((done) => { resolve = done; });
    g.nova.connectCheck = t.mock.fn((host: string) => host === HOST ? slow : Promise.resolve("https://" + host));
    try {
      // Capture both handlers from one render so they share SignIn's generation.
      let panel: React.ReactNode;
      function Capture() {
        panel = pages.SignIn({ server: none });
        return panel;
      }
      renderToStaticMarkup(<Capture />);
      const start = find(panel, (p) => p.connect).props.connect;
      start(offer);
      assert.equal(g.nova.connectCheck.mock.callCount(), 1);
      if (choice === "manual save") {
        t.mock.method(g, "FormData", function () { return { get: () => newer }; });
        const setup = pages.ServerSetup(find(panel, (p) => p.server).props);
        find(setup, (p) => p.onSubmit).props.onSubmit(entered("server", newer));
      } else {
        start({ host: "new.example.test" });
      }
      await new Promise((done) => setImmediate(done));
      // A sign-in asks which sign-ins the new server set up (`connect.auth`) before it starts one.
      const expected = choice === "manual save" ? [newer] : [newer, "connect.auth", "connect.signin_start"];
      assert.deepEqual(calls, expected);
      resolve("https://" + HOST);
      await new Promise((done) => setImmediate(done));
      assert.deepEqual(calls, expected);
    } finally {
      delete g.nova.connectCheck;
      bridge = was;
    }
  });
}

test("the address helper takes the Add a device link, an address or the bare subdomain, and refuses anything else", () => {
  const read = pages.connectAddress;
  const worker = { host: `${WORKER}.${SUB}.workers.dev` };
  // The workers.dev subdomain Cloudflare gave the account is enough: the Worker's own name is the deploy's.
  assert.deepEqual(read(SUB), worker);
  assert.deepEqual(read(`  ${SUB.toUpperCase()}  `), worker);
  assert.deepEqual(read(`${SUB}.workers.dev`), worker);
  assert.deepEqual(read(`${WORKER}.${SUB}.workers.dev`), worker);
  assert.deepEqual(read(`https://${WORKER}.${SUB}.workers.dev/`), worker);
  assert.deepEqual(read(`https://${HOST}`), { host: HOST }, "a Worker deployed under another name");
  assert.deepEqual(read("connect.example.test"), { host: "connect.example.test" }, "a custom domain");
  assert.deepEqual(read("http://localhost:8787"), { host: "localhost:8787" });
  assert.deepEqual(read("localhost:8787"), { host: "localhost:8787" });
  // The link Add a device copied brings its invite along, never shown: it is sent once this computer waits there.
  assert.deepEqual(read(`https://${HOST}/add#${INVITE}`), offer);
  assert.deepEqual(read(`${HOST}/add#${INVITE}`), offer);
  assert.deepEqual(read(`sequence://connect/${HOST}#${INVITE}`), offer);
  assert.deepEqual(read(`https://${HOST}/#${INVITE}`), { host: HOST }, "a hash on another page is no invite");
  // A truncated invite must not silently turn into an address-only sign-in.
  assert.throws(() => read(`https://${HOST}/add#short`), /link is incomplete.*copy.*again/i);
  for (const bad of ["", "   ", "not an address", `ftp://${HOST}`, `https://rae@${HOST}`, "https://", "-rae",
    `${WORKER}_x.${SUB}.workers.dev`, "[::1]", "localhost"])
    assert.throws(() => read(bad), (e: Error) => {
      assert.match(e.message, /^That is not a \w+ Connect address\. It looks like https:\/\/[a-z-]+\.<your-subdomain>\.workers\.dev\.$/, bad);
      return true;
    });
});

test("with no server, Connect asks whether it is set up on another computer and leads with connecting to it", async () => {
  const connected: any[] = [];
  const errors: string[] = [];
  const first = pages.ConnectFirst({ busy: false, connect: (l: any) => connected.push(l), fail: (w: string) => errors.push(w) });
  const html = renderToStaticMarkup(first);
  assert.match(html, /<p class="connectAsk">Already set up \w+ Connect on another computer\?<\/p>/);
  // The exact names the first computer shows, and the button there that copies the link.
  assert.match(html, /On that computer, open Settings \/ Computers &amp; Mesh, click Add a device, then Copy link\./);
  const field = html.match(/<input[^>]*>/)?.[0] ?? "";
  assert.match(field, /name="connect"/);
  assert.match(field, /required=""/);
  assert.match(html, /aria-label="Link from Add a device, or your \w+ Connect address"/);
  // Where the address comes from: its shape, that the subdomain is enough, and where Cloudflare shows it.
  assert.match(html, /<code>https:\/\/[a-z-]+\.&lt;your-subdomain&gt;\.workers\.dev<\/code> and the subdomain alone is enough\./);
  // Or no typing at all: the Worker's own page opens it here.
  assert.match(html, /Or skip typing: in Cloudflare, open Workers &amp; Pages, then [a-z-]+, click Visit, then Open in \w+\./);
  // Connecting first, and the one primary; deploying waits under First computer?, and says what a taken name means.
  const ask = html.indexOf("on another computer?");
  const deploy = html.indexOf("First computer?");
  assert.ok(ask >= 0 && deploy > ask, "connecting is asked before deploying");
  assert.equal(html.match(/class="sq solid"/g)?.length, 1);
  assert.match(html, /<button class="sq solid">Connect<\/button>/);
  assert.match(html, /<button type="button" class="sq">Set up \w+ Connect<\/button>/);
  assert.doesNotMatch(html, /class="primary"/);
  assert.match(html, /If Cloudflare says the name already exists, it is already set up: do not rename it\. Connect to it above\./);
  // The field connects to what was typed, the link's invite included; a refused address goes nowhere and says why.
  const form = find(first, (p) => typeof p.onSubmit === "function");
  form.props.onSubmit(entered("connect", ` ${SUB} `));
  form.props.onSubmit(entered("connect", `https://${HOST}/add#${INVITE}`));
  assert.deepEqual(connected, [{ host: `${WORKER}.${SUB}.workers.dev` }, offer]);
  form.props.onSubmit(entered("connect", "not an address"));
  assert.equal(connected.length, 2);
  assert.deepEqual(errors, [`That is not a ${WORKER.split("-")[0].replace(/^./, (c) => c.toUpperCase())} Connect address. It looks like https://${WORKER}.<your-subdomain>.workers.dev.`]);
  // A refusal is said right under the field it is about, not at the foot of the card.
  const refused = renderToStaticMarkup(pages.ConnectFirst({ busy: false, connect() {}, fail() {}, error: "127.0.0.1:8 is not a Connect" }));
  assert.match(refused, /<\/form><span class="red" role="status">127\.0\.0\.1:8 is not a Connect<\/span><p>/);
  assert.doesNotMatch(html, /class="red"/, "nothing refused, nothing said");
  // While a check is on its way, Connect waits.
  assert.match(renderToStaticMarkup(pages.ConnectFirst({ busy: true, connect() {}, fail() {} })),
    /<button class="sq solid" disabled="">Checking…<\/button>/);
});

// No server and nothing found: the door asks which computer this is, two plain choices with neither pressed, before
// any deploy or address field shows. A later computer that deploys again only makes Cloudflare refuse the name.
test("signed out with no server and nothing found, SignIn asks which computer this is before any setup", () => {
  // `auth` null: a server from before /health named its sign-ins, so every one is offered.
  const link = { status: status(), offer() {}, hold() {}, ask() {}, refreshStatus: async () => {} };
  const draw = (server: any) => renderToStaticMarkup(<fleet.ConnectContext.Provider value={link as any}>
    <pages.SignIn server={server} auth={null} />
  </fleet.ConnectContext.Provider>);
  const unset = draw(none);
  assert.match(unset, new RegExp(pages.CONNECT_LEAD.replace(/\./g, "\\.")));
  assert.match(unset, /<button type="button" class="sq" aria-pressed="false">This is my first computer<\/button>/);
  assert.match(unset, /<button type="button" class="sq" aria-pressed="false">I already use \w+ on another computer<\/button>/);
  assert.doesNotMatch(unset, /First computer\?|Set up \w+ Connect|name="connect"/, "nothing set up before the choice");
  assert.doesNotMatch(unset, /class="(primary|sq solid)"/, "neither choice is pressed for the person");
  // The other ways wait, closed, under the door.
  assert.match(unset, /<details class="connectOther"><summary>Other ways to connect<\/summary>/);
  assert.match(unset, /<summary>Another account server<\/summary>/);
  assert.match(unset, /<summary>Headless server<\/summary>/);
  assert.doesNotMatch(unset, /Sign in with GitHub/, "nothing to sign in to yet");
  // A saved server: sign in, and no question about setting one up.
  const set = draw(onHost);
  assert.doesNotMatch(set, /my first computer|First computer\?/);
  assert.match(set, /Sign in with GitHub/);
  // A Connect found on a linked computer is offered instead, until Not now.
  assert.doesNotMatch(draw({ ...none, found: HOST }), /my first computer/);
});

// A fresh Worker has no sign-in set up until GITHUB_CLIENT_ID is added: Connect offers only what the account server's
// /health names (`connect.auth`), says the one step when it names none, and offers every sign-in when it does not say.
test("signed out on a saved server, SignIn offers only the sign-ins the server set up", () => {
  const link = { status: status(), offer() {}, hold() {}, ask() {}, refreshStatus: async () => {} };
  const draw = (auth?: SignInMethod[] | null) => renderToStaticMarkup(<fleet.ConnectContext.Provider value={link as any}>
    <pages.SignIn server={onHost} auth={auth} />
  </fleet.ConnectContext.Provider>);
  const buttons = (html: string) => [...html.matchAll(/<button[^>]*>(.*?)<\/button>/g)].map((m) => m[1].replace(/<svg.*?<\/svg>/g, ""));
  const none = draw([]);
  assert.match(none, /One step left/);
  assert.match(none, /<code>GITHUB_CLIENT_ID<\/code>/);
  assert.match(none, /Settings, then Variables and Secrets/);
  assert.match(none, /no client secret/);
  assert.match(none, /Enable Device Flow/);
  assert.ok(buttons(none).includes("Check again"));
  assert.doesNotMatch(none, /Sign in with|>Google<|>Email</, "no sign-in that would only be refused");
  assert.doesNotMatch(none, /class="red"/);
  const github = draw(["github"]);
  assert.ok(buttons(github).includes("Sign in with GitHub"));
  assert.doesNotMatch(github, /Google|Email|One step left/);
  const others = draw(["google", "email"]);
  assert.doesNotMatch(others, /GitHub/);
  assert.match(others, /<button class="primary">Sign in with Google<\/button>/, "the first offered one leads");
  assert.ok(buttons(others).includes("Email"));
  // An account server from before /health named its sign-ins: every one, as before.
  for (const label of ["Sign in with GitHub", "Google", "Email"]) assert.ok(buttons(draw(null)).includes(label), label);
  // Not read yet: nothing to press that might be refused.
  assert.match(draw(undefined), /Checking sign-in/);
  assert.doesNotMatch(draw(undefined), /Sign in with/);
});

for (const [auth, starts] of [[[], false], ["unset", false], ["offline", false], [["google"], false], [["github"], true], [null, true]] as const) {
  test(`a GitHub sign-in started for the person asks the server first (${JSON.stringify(auth)})`, async (t) => {
    const calls: string[] = [];
    const was = bridge;
    bridge = async (method, params) => {
      calls.push(method === "account_set_url" ? params.url : method);
      if (method === "connect.auth" && auth === "offline") throw Error("Offline");
      if (method === "connect.auth") return { auth };
      if (method === "connect.signin_start") return { provider: "github", verification_uri: "https://github.com/login/device",
        user_code: "ABCD-1234", interval: 5, expires_in: 900 };
    };
    g.nova.connectCheck = t.mock.fn(async (host: string) => "https://" + host);
    try {
      let panel: React.ReactNode;
      function Capture() {
        panel = pages.SignIn({ server: none });
        return panel;
      }
      renderToStaticMarkup(<Capture />);
      find(panel, (p) => p.connect).props.connect({ host: HOST });
      for (let i = 0; i < 5; i++) await new Promise((done) => setImmediate(done));
      const started = calls.includes("connect.signin_start");
      assert.equal(started, starts, calls.join(" "));
      assert.ok(calls.indexOf("connect.auth") < (started ? calls.indexOf("connect.signin_start") : Infinity));
    } finally {
      delete g.nova.connectCheck;
      bridge = was;
    }
  });
}

test("the profile menu signs in with GitHub only where the server offers it, else opens Connect", () => {
  assert.deepEqual(fleet.offeredSignIns(undefined), [], "not read yet");
  assert.deepEqual(fleet.offeredSignIns(null), ["github", "google", "email"], "a server from before /health named them");
  assert.deepEqual(fleet.offeredSignIns([]), []);
  assert.deepEqual(fleet.offeredSignIns(["google"]), ["google"]);
  // While the menu reads the sign-ins, a plain Sign in that opens Connect: never a GitHub item the server may refuse.
  assert.equal(fleet.menuSignIn(undefined), "open");
  assert.deepEqual(fleet.offeredSignIns("unset"), []);
  assert.equal(fleet.menuSignIn("unset"), "setup");
  assert.equal(fleet.menuSignIn(null), "github");
  assert.equal(fleet.menuSignIn(["github", "email"]), "github");
  assert.equal(fleet.menuSignIn(["email"]), "open");
  assert.equal(fleet.menuSignIn([]), "setup");
  const app = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  const menu = app.slice(app.indexOf('<Menu label="Account"'), app.indexOf("</Menu>", app.indexOf('<Menu label="Account"')));
  assert.match(menu, /menuSignIn\(signIns\.error \? undefined : signIns\.data\?\.auth\)/);
  assert.doesNotMatch(menu, /offeredSignIns/, "one rule for the item, menuSignIn's");
  assert.match(menu, /"Finish \w+ Connect setup"/, "no sign-in set up: the item opens the setup step");
});

test("Check again asks the account server once: the panel reads its sign-ins again, with no read beside it", async () => {
  const link = { status: status(), offer() {}, hold() {}, ask() {}, refreshStatus: async () => {} };
  const asked: string[] = [];
  const was = bridge;
  bridge = async (method) => {
    asked.push(method);
    return { auth: ["github"] };
  };
  let reloads = 0;
  let panel: React.ReactNode;
  function Capture() {
    panel = pages.SignIn({ server: onHost, auth: [], reload: () => ++reloads });
    return panel;
  }
  try {
    renderToStaticMarkup(<fleet.ConnectContext.Provider value={link as any}><Capture /></fleet.ConnectContext.Provider>);
    await find(panel, (p) => p.check).props.check();
    for (let i = 0; i < 3; i++) await new Promise((done) => setImmediate(done));
    assert.equal(reloads, 1, "the panel's own read of connect.auth");
    assert.deepEqual(asked, [], "no second read of /health beside it");
  } finally {
    bridge = was;
  }
});

test("an incoming invite keeps Retry available if the server address could not be read", () => {
  const link = { status: status(), offered: offer, offer() {}, hold() {}, ask() {} };
  const html = renderToStaticMarkup(<fleet.ConnectContext.Provider value={link as any}>
    <pages.SignIn readError="Address unavailable" />
  </fleet.ConnectContext.Provider>);
  assert.match(html, /Address unavailable/);
  assert.match(html, />Retry</);
  assert.doesNotMatch(html, /Sign in with/);
});

test("the address controls cannot start a second write while a server change is busy", () => {
  const html = renderToStaticMarkup(<pages.ServerSetup server={onHost} open busy toggle={() => {}}
    saved={async () => {}} fail={assert.fail} />);
  for (const label of ["Save", "Clear"]) assert.match(html, new RegExp("<button[^>]*disabled[^>]*>" + label + "</button>"));
  assert.match(html, /<input[^>]*disabled/);
});

// The app's own panel in a document: the real SignIn, useConnect and JoinDevice, with the bridge faked.
async function mount(t: any, render: () => React.ReactNode) {
  const { JSDOM } = createRequire(import.meta.url)("jsdom");
  const dom = new JSDOM("<main></main>", { url: "https://example.test" });
  const host = dom.window.document.querySelector("main")!;
  const previous = g.window;
  g.window = Object.assign(dom.window, { nova: g.nova });
  g.document = dom.window.document;
  g.IS_REACT_ACT_ENVIRONMENT = true;
  const { createRoot } = await import("react-dom/client");
  const root = createRoot(host);
  await React.act(async () => root.render(render()));
  t.after(async () => {
    await React.act(async () => root.unmount());
    dom.window.close();
    g.window = previous;
    delete g.document;
    delete g.IS_REACT_ACT_ENVIRONMENT;
  });
  const until = async (ok: () => boolean, what: string) => {
    for (let i = 0; i < 200 && !ok(); i++) await React.act(() => new Promise<void>((done) => setTimeout(done, 5)));
    assert.ok(ok(), what + "\n" + host.textContent);
  };
  const button = (text: RegExp) => [...host.querySelectorAll("button")].find((b) => text.test(b.textContent || ""));
  return { host, until, button, dom };
}

let captured!: ReturnType<typeof fleet.useConnect>;
function Panel({ children }: { children: React.ReactNode }) {
  captured = fleet.useConnect();
  return <fleet.ConnectContext.Provider value={captured}>{children}</fleet.ConnectContext.Provider>;
}

/** A Connect server at HOST that a linked computer of the person's uses, and the calls the panel makes of it in order. */
function registry(over: { check?: (host: string) => Promise<string>; found?: string } = {}) {
  const calls: string[] = [];
  const state = { url: null as string | null, signed: false };
  const waits = status({ signed_in: true, machine: mine("Pending") });
  g.nova.connectCheck = async (host: string) => {
    calls.push("check " + host);
    return over.check ? over.check(host) : "https://" + host;
  };
  bridge = async (method: string, params: any) => {
    switch (method) {
      case "account_url":
        return state.url ? { url: state.url, from: "setting" } : { url: null, from: "none", found: over.found };
      case "account_set_url":
        calls.push("save " + params.url);
        state.url = params.url || null;
        return null;
      case "connect.status": return state.signed ? waits : status();
      case "connect.auth": return { auth: ["github"] };
      case "connect.signin_start":
        calls.push("sign in");
        return { provider: "github", attempt: "a1", verification_uri: "https://github.com/login/device",
          user_code: "ABCD-1234", interval: 0, expires_in: 900 };
      case "connect.signin_poll":
        if (params.phase === "prepare") return { pending: true, ready: true, interval: 0 };
        calls.push("signed in");
        state.signed = true;
        return { pending: false, status: waits };
      case "connect.invite_join":
        calls.push("join " + params.link);
        return { state: "sent", host: HOST };
      case "devices_list": return { devices: [], waiting: [], confirm: [], ended: [] };
      case "github_signed_in": return false;
      default: return null;
    }
  };
  return calls;
}

test("signed out with a found Connect server, one click adopts it, signs in and waits for the other computer's Allow", async (t) => {
  const was = bridge;
  t.after(() => { bridge = was; delete g.nova.connectCheck; });
  const calls = registry({ found: HOST });
  const { host, until, button } = await mount(t, () => <Panel><pages.ConnectPanel machines={[]} /></Panel>);
  await until(() => !!button(/Sign in with GitHub/), "the found door");
  // One primary on the door, and no pairing code until Other ways to connect is opened.
  assert.equal(host.querySelectorAll(".connectSign button.primary, .connectSign button.sq.solid").length, 1);
  assert.equal(host.querySelector("details.connectOther")!.hasAttribute("open"), false);
  assert.match(host.textContent!, new RegExp(`Use \\w+ Connect at ${HOST.replace(/\./g, "\\.")}\\?`), "the consent sentence stays");
  await React.act(async () => button(/Sign in with GitHub/)!.click());
  await until(() => host.textContent!.includes(pages.WAITING_ALLOW), "waiting for Allow");
  assert.deepEqual(calls, ["check " + HOST, "save https://" + HOST, "sign in", "signed in"]);
});

// FirstComputer owns its error state, so click its mounted button rather than walking unrendered JSX.
test("ConnectFirst opens setup once and keeps browser and address failures separate", async (t) => {
  const opened: string[] = [];
  g.nova.openExternal = async (url: string) => { opened.push(url); };
  t.after(() => { delete g.nova.openExternal; });
  const { host, button } = await mount(t, () => <pages.ConnectFirst busy={false} connect={() => {}}
    fail={() => assert.fail("unexpected address failure")} error="Invalid address" />);
  const setup = button(/^Set up \w+ Connect$/)!;
  await React.act(async () => setup.click());
  assert.deepEqual(opened, [pages.DEPLOY_CONNECT]);
  g.nova.openExternal = async () => { throw Error("Browser unavailable"); };
  await React.act(async () => setup.click());
  assert.equal(host.querySelector("form + [role=status]")?.textContent, "Invalid address");
  assert.equal(setup.closest(".connectFirst")?.querySelector("[role=status]")?.textContent, "Browser unavailable");
});

test("first computer keeps browser failures under setup and discards stale attempts", async (t) => {
  const was = bridge;
  t.after(() => { bridge = was; delete g.nova.connectCheck; delete g.nova.openExternal; });
  const calls = registry();
  const attempts: { resolve: () => void; reject: (err: Error) => void }[] = [];
  g.nova.openExternal = (url: string) => {
    assert.equal(url, pages.DEPLOY_CONNECT);
    return new Promise<void>((resolve, reject) => attempts.push({ resolve, reject }));
  };
  const { host, until, button } = await mount(t, () => <Panel><pages.ConnectPanel machines={[]} /></Panel>);
  const click = async (name: RegExp) => React.act(async () => button(name)!.click());
  const first = /This is my first computer/;
  const other = /I already use/;
  const setup = /^Set up \w+ Connect$/;
  const errors = () => [...host.querySelectorAll(".connectSign .red")].map(el => el.textContent);
  await until(() => !!button(first), "the two choices");
  await click(first);
  await click(setup);
  await React.act(async () => attempts[0].reject(Error("Browser unavailable")));
  assert.equal(button(setup)!.closest(".connectActions")!.nextElementSibling?.getAttribute("role"), "status");
  assert.deepEqual(errors(), ["Browser unavailable"]);
  await click(other);
  assert.deepEqual(errors(), []);
  await click(first);
  assert.deepEqual(errors(), []);
  await click(setup);
  await React.act(async () => attempts[1].reject(Error("Try again")));
  assert.deepEqual(errors(), ["Try again"]);
  await click(setup);
  assert.deepEqual(errors(), []);
  await click(setup);
  await React.act(async () => attempts[3].resolve());
  await React.act(async () => attempts[2].reject(Error("Late failure")));
  assert.deepEqual(errors(), []);
  await click(setup);
  await click(other);
  await React.act(async () => attempts[4].reject(Error("Left setup")));
  assert.deepEqual(errors(), []);
  await click(first);
  assert.deepEqual(errors(), []);
  assert.deepEqual(calls, []);
});

test("a pasted Add a device link adopts its server, signs in, then joins with its invite, in that order", async (t) => {
  const was = bridge;
  t.after(() => { bridge = was; delete g.nova.connectCheck; });
  const calls = registry();
  const { host, until, button, dom } = await mount(t, () => <Panel><pages.ConnectPanel machines={[]} /></Panel>);
  await until(() => !!button(/I already use/), "the two choices");
  await React.act(async () => button(/I already use/)!.click());
  assert.equal(!!button(/Sign in with GitHub/), false, "a fresh install cannot start discovery");
  assert.match(host.textContent!, /Add a device, then Copy link/);
  assert.ok(button(/^Connect$/)!.classList.contains("solid"));
  const field = host.querySelector("input[name=connect]") as HTMLInputElement;
  field.value = `https://${HOST}/add#${INVITE}`;
  await React.act(async () => {
    field.form!.dispatchEvent(new dom.window.Event("submit", { bubbles: true, cancelable: true }));
  });
  await until(() => calls.some((c) => c.startsWith("join ")), "the invite sent");
  await until(() => host.textContent!.includes(pages.WAITING_ALLOW), "waiting for Allow");
  assert.deepEqual(calls, ["check " + HOST, "save https://" + HOST, "sign in", "signed in", `join https://${HOST}/add#${INVITE}`]);
});

test("a found Connect server that fails its health check saves nothing and signs in to nothing", async (t) => {
  const was = bridge;
  t.after(() => { bridge = was; delete g.nova.connectCheck; });
  const calls = registry({ found: HOST, check: async () => { throw Error(HOST + " " + wrongService); } });
  const { host, until, button } = await mount(t, () => <Panel><pages.ConnectPanel machines={[]} /></Panel>);
  await until(() => !!button(/Sign in with GitHub/), "the found door");
  await React.act(async () => button(/Sign in with GitHub/)!.click());
  await until(() => host.textContent!.includes(wrongService), "the refusal said");
  assert.deepEqual(calls, ["check " + HOST], "nothing saved, no sign-in");
});

for (const timing of ["already found", "found later"]) {
  test(`profile sign-in needs confirmation of the named host (${timing})`, async (t) => {
    const was = bridge;
    t.after(() => { bridge = was; delete g.nova.connectCheck; });
    const calls = registry();
    let discover!: (host: string) => void;
    function Door() {
      const [found, set] = React.useState(timing === "already found" ? HOST : undefined);
      discover = set;
      return <pages.SignIn server={{ url: null, from: "none", found }} auth="unset" />;
    }
    const { host, button } = await mount(t, () => <Panel><Door /></Panel>);
    // Even a GitHub item from a stale profile menu cannot consent to a discovered address.
    await React.act(async () => captured.ask("github"));
    if (timing === "found later") await React.act(async () => discover(HOST));
    assert.deepEqual(calls, [], "no check, save or sign-in before the named offer is accepted");
    assert.ok(host.textContent!.includes(HOST));
    await React.act(async () => button(/Not now/)!.click());
    assert.deepEqual(calls, []);
    assert.equal(captured.asked, undefined);
  });
}

test("profile sign-in follows the same flow after confirmation of the discovered host", async (t) => {
  const was = bridge;
  t.after(() => { bridge = was; delete g.nova.connectCheck; });
  const flow = async (start: (b: ReturnType<typeof mount> extends Promise<infer M> ? M : never) => Promise<void>) => {
    const calls = registry({ found: HOST });
    const mounted = await mount(t, () => <Panel><pages.ConnectPanel machines={[]} /></Panel>);
    await mounted.until(() => !!mounted.button(/Sign in with GitHub/), "the found door");
    await start(mounted);
    await mounted.until(() => mounted.host.textContent!.includes(pages.WAITING_ALLOW), "waiting for Allow");
    return calls;
  };
  const door = await flow(async ({ button }) => React.act(async () => button(/Sign in with GitHub/)!.click()));
  // Changed contract: profile navigation never accepts a server the menu did not name.
  const menu = await flow(async ({ button }) => {
    await React.act(async () => captured.ask("github"));
    await React.act(async () => button(/Sign in with GitHub/)!.click());
  });
  assert.deepEqual(menu, door);
  const app = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  const items = app.slice(app.indexOf('<Menu label="Account"'), app.indexOf("</Menu>", app.indexOf('<Menu label="Account"')));
  for (const label of ["Sign in with GitHub", "Sign in", "Finish \\w+ Connect setup"])
    assert.match(items, new RegExp(`label="${label}"[^>]*onClick=\\{signIn\\}`), label);
  assert.match(app, /const signIn = \(\) => \{\s*const auth = signIns\.error \? undefined : signIns\.data\?\.auth;\s*link\.ask\(auth === undefined \? "open" : menuSignIn\(auth\) === "github" \? "github" : undefined\);\s*go\("Machines"\);/);
});

test("the joining computer says it joined once, on the Pending to Active edge, and never on a relaunch", async (t) => {
  const was = bridge;
  t.after(() => { bridge = was; });
  const active = status({ signed_in: true, bound: true, machine: mine("Active") });
  const reads = [waiting, waiting, active, active];
  bridge = async (method: string) => method === "connect.status" ? reads.shift() ?? active
    : method === "connect.machines" ? [] : null;
  function Notice() {
    captured = fleet.useConnect();
    return captured.joined ? <fleet.JoinedNotice threads={2} close={captured.seenJoined} /> : null;
  }
  const { host, until, button } = await mount(t, () => <Notice />);
  await until(() => captured.status?.machine?.state === "Pending", "waiting first");
  assert.equal(host.querySelector(".connectToast"), null, "nothing while it waits");
  await React.act(async () => { await captured.refreshStatus(); });
  await React.act(async () => { await captured.refreshStatus(); });
  await until(() => !!host.querySelector(".connectToast"), "the notice");
  assert.match(host.textContent!, /This computer is in your account now/);
  assert.match(host.textContent!, /2 threads from your other computers are in your sidebar\./);
  // Read again while it shows: still one notice.
  await React.act(async () => { await captured.refreshStatus(); });
  assert.equal(host.querySelectorAll(".connectToast").length, 1);
  await React.act(async () => button(/^OK$/)!.click());
  assert.equal(host.querySelector(".connectToast"), null);
  await React.act(async () => { await captured.refreshStatus(); });
  assert.equal(host.querySelector(".connectToast"), null, "not said again");
  // A relaunch that reads Active first is no join.
  assert.equal(fleet.joinedEdge(undefined, active), false);
  assert.equal(fleet.joinedEdge("Active", active), false);
  assert.equal(fleet.joinedEdge("Pending", active), true);
  assert.equal(fleet.joinedEdge("Pending", status({ signed_in: true, machine: mine("Revoked") })), false);
  assert.equal(fleet.arrived([{ copy: true }, { machine_key: "k", machine_transport: "relay" },
    { machine_key: "k", machine_transport: "local" }, {}]), 2);
});

test("a waiting computer this one already links is let in with one Allow; any other still needs its code", async (t) => {
  const allow = t.mock.method(connect, "allow", async () => ({}));
  const linked = fleet.Admit({ machine: { ...pending, linked: true }, busy: false, update: settle })!;
  assert.match(renderToStaticMarkup(linked), /^<button class="sq solid">Allow<\/button>$/);
  await linked.props.onClick();
  assert.deepEqual(allow.mock.calls[0].arguments, [pending.key]);
  const typed = renderToStaticMarkup(fleet.Admit({ machine: { ...pending, linked: false }, busy: false, update: settle })!);
  assert.match(typed, /name="code"/, "control: an unlinked one asks for its code");
  assert.doesNotMatch(typed, />Allow</);
});

test("Settings keeps the pairing code under a closed Other ways to connect, and opens it for an incoming ask", async (t) => {
  const was = bridge;
  t.after(() => { bridge = was; delete g.nova.connectCheck; });
  registry();
  const { host, until } = await mount(t, () => <Panel><pages.ConnectPanel machines={[]} pairing={<pages.Pairing />} /></Panel>);
  await until(() => !!host.querySelector("details.connectOther input[name=code]"), "pairing inside the disclosure");
  const other = host.querySelector("details.connectOther")!;
  assert.equal(other.hasAttribute("open"), false, "closed until asked for");
  assert.equal(host.querySelectorAll("input[name=code]").length, 1, "nowhere else");
  for (const door of ["Link computer", "Another account server", "Headless server"])
    assert.ok(other.textContent!.includes(door), door);
  const settings = readFileSync(new URL("../src/pages.tsx", import.meta.url), "utf8");
  // First-run setup can now open the join form, with pairing still under Other ways.
  assert.match(settings, /tab === "Computers & Mesh" && <ConnectPanel machines=\{machines\} pairing=\{<Pairing \/>\} joining=\{joining\} \/>/);
  // Another computer typed this one's code: its ask must not hide in a closed fold.
  const ask = { request: "q1", name: "Birch", pair_number: "1a2b 3c4d 5e6f 7a8b 9c0d 1e2f" };
  const plain = bridge;
  bridge = async (method: string, params: any) => method === "devices_list"
    ? { devices: [], waiting: [ask], confirm: [], ended: [] } : plain(method, params);
  // As the bridge's devices://changed does: the lists are read again.
  queries.refresh(["devices_list"]);
  const { host: asked, until: wait } = await mount(t, () => <Panel><pages.ConnectPanel machines={[]} pairing={<pages.Pairing />} /></Panel>);
  await wait(() => asked.querySelector("details.connectOther")?.hasAttribute("open") === true, "opened for the ask");
  assert.match(asked.textContent!, /Birch wants to link/);
});
