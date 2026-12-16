import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
import type { ConnectMachine } from "../src/api";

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
const { connect } = await import("../src/api");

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

test("the profile menu names the person's own account, else this computer's local profile, never an agent plan", async () => {
  const status = (signed_in: boolean) => ({
    signed_in, bound: signed_in, person: signed_in ? { id: "p1", email: "ada@example.test", created_at: 1 } : null,
    machine: null, pending: [], online_count: 1,
  });
  // product-copy: begin
  const account = "Nova Connect";
  // product-copy: end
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
    assert.match(renderToStaticMarkup(after), /<summary>Enter an address<\/summary>/);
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
