import { test, type TestContext } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import { readFileSync } from "node:fs";
const bridge = { answer: (_method: string, _args: { thread: string; state: string }): Promise<object> => {
  throw new Error("Unexpected RPC");
} };
Object.assign(globalThis, {
  matchMedia: () => ({ matches: false }),
  window: { nova: { call: (method: string, args: { thread: string; state: string }) => bridge.answer(method, args) } },
});
const { Execution, Earlier, watchPresence } = await import("../src/session");

class SessionDocument extends EventTarget {
  visibilityState: DocumentVisibilityState = "visible";
  change(state: DocumentVisibilityState) {
    this.visibilityState = state;
    this.dispatchEvent(new Event("visibilitychange"));
  }
}

function presenceFixture(t: TestContext, answer: () => Promise<object> = async () => ({})) {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const clearTimer = t.mock.method(globalThis, "clearTimeout").mock;
  const page = new SessionDocument();
  const addListener = t.mock.method(page, "addEventListener").mock;
  const removeListener = t.mock.method(page, "removeEventListener").mock;
  const states: string[] = [];
  t.mock.method(bridge, "answer", (method: string, args: { thread: string; state: string }) => {
    assert.equal(method, "session.presence");
    assert.equal(args.thread, "sample");
    states.push(args.state);
    return answer();
  });
  const globals = globalThis as unknown as { document?: SessionDocument };
  globals.document = page;
  t.after(() => { delete globals.document; });
  return { page, states, addListener, removeListener, clearTimer };
}

for (const [guest, cadence] of [[false, 1200], [true, 450]] as const) {
  test(`presence pauses while hidden and resumes on the ${guest ? "guest" : "host"} cadence`, async (t) => {
    const { page, states, addListener, removeListener, clearTimer } = presenceFixture(t);
    const stop = watchPresence("sample", guest, () => "viewing", () => {});
    try {
      assert.deepEqual(states, ["viewing"]);
      await Promise.resolve();
      const clearsBeforeHide = clearTimer.callCount();
      page.change("hidden");
      assert.equal(clearTimer.callCount(), clearsBeforeHide + 1);
      assert.ok(clearTimer.calls.at(-1)?.arguments[0]);
      t.mock.timers.tick(10 * cadence);
      assert.deepEqual(states, ["viewing"], "no hidden polls");

      page.change("visible");
      assert.deepEqual(states, ["viewing", "viewing"], "refresh immediately on restore");
      await Promise.resolve();
      t.mock.timers.tick(cadence - 1);
      assert.equal(states.length, 2);
      t.mock.timers.tick(1);
      assert.equal(states.length, 3);
      await Promise.resolve();
      t.mock.timers.tick(cadence);
      assert.equal(states.length, 4);
      await Promise.resolve();
    } finally {
      stop();
    }

    assert.deepEqual(states, ["viewing", "viewing", "viewing", "viewing", "away"]);
    assert.equal(addListener.callCount(), 1);
    assert.deepEqual(removeListener.calls.map(call => call.arguments), addListener.calls.map(call => call.arguments));
    assert.ok(clearTimer.calls.at(-1)?.arguments[0], "unmount clears the scheduled timer");
    t.mock.timers.tick(10 * cadence);
    page.change("hidden");
    page.change("visible");
    assert.equal(states.length, 5);
  });
}

test("a session mounted hidden waits until visible and coalesces a restore during a read", async (t) => {
  let resolveFirst!: (snapshot: object) => void;
  const first = new Promise<object>(resolve => { resolveFirst = resolve; });
  let reads = 0;
  const { page, states } = presenceFixture(t, () => ++reads === 1 ? first : Promise.resolve({}));
  page.change("hidden");
  const stop = watchPresence("sample", true, () => "viewing", () => {});
  try {
    t.mock.timers.tick(4500);
    assert.deepEqual(states, []);
    page.change("visible");
    assert.deepEqual(states, ["viewing"]);
    page.change("hidden");
    page.change("visible");
    page.change("hidden");
    page.change("visible");
    assert.deepEqual(states, ["viewing"], "the in-flight read owns the snapshot lock");
    resolveFirst({});
    await Promise.resolve();
    assert.deepEqual(states, ["viewing", "viewing"], "run one catch-up as soon as the read settles");
    await Promise.resolve();
    t.mock.timers.tick(450);
    assert.equal(states.length, 3);
    await Promise.resolve();
  } finally {
    stop();
  }
});

test("sharing keeps the coding sidebar, worktree and composer on the host", () => {
  const app = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  assert.ok(app.includes('home.workbench.threads.filter((t) => !channels.has("n" + t.id))'));
  assert.ok(app.includes('multi ? "Multiplayer" : "Private"'));
  assert.ok(app.includes('channel ? "Share room" : "Share"'));
  const coding = app.slice(app.indexOf('shared !== "member" && <>'));
  for (const control of ["<Transcript", "New worktree", "<ModelPicker", "<textarea"]) assert.ok(coding.includes(control));
});

test("a coding session shows who is typing and where the turn runs", () => {
  const html = renderToStaticMarkup(<Execution session={{ host: "Aster", me: "a", members: [{ key: "b", name: "Birch" }],
    presence: { b: "typing" }, execution: { machine: "Studio", folder: "sample", provider: "codex", billing: "Aster", git: "Oak", connectors: ["Issues"] } }} />);
  for (const word of ["Birch is typing", "Studio", "sample", "codex", "Aster", "Oak", "Issues"]) assert.ok(html.includes(word));
});

test("a viewer sees the folder without private machine, Git or connector fields", () => {
  const html = renderToStaticMarkup(<Execution session={{ host: "Aster", me: "a", members: [],
    presence: {}, execution: { folder: "sample", provider: "codex", billing: "Aster" } }} />);
  assert.ok(html.includes("sample"));
  assert.ok(!html.includes("Git"));
});

test("the invitation waits for Create link and uses a dimmed backdrop", () => {
  const invite = readFileSync(new URL("../src/room_invite.tsx", import.meta.url), "utf8");
  const css = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8");
  assert.doesNotMatch(invite, /if \(coding[^}]*run\(submit\)/);
  assert.match(invite, /className="mask roomMask"/);
  assert.match(css, /\.roomMask\s*\{[^}]*var\(--bg2\)/);
});

test("guest retry keeps its id and the host can cancel a waiting prompt", () => {
  const src = readFileSync(new URL("../src/session.tsx", import.meta.url), "utf8");
  assert.ok(src.includes("client_id"));
  assert.ok(src.includes('rpc("session.cancel"'));
  assert.ok(src.includes("m.host"));
  assert.ok(src.includes("receipts"));
});

test("only an acknowledged prompt missing from a later poll reports a drop", async () => {
  const { checkReceipts } = await import("../src/session");
  const ids = ["waiting", "sent", "fresh"];
  const receipts = { waiting: "queued", sent: "sent" };
  assert.deepEqual(checkReceipts(ids, ids.slice(0, 2), receipts), { waiting: ["waiting", "fresh"], dropped: false });
  assert.deepEqual(checkReceipts(ids, ids, receipts), { waiting: ["waiting"], dropped: true });
  assert.deepEqual(checkReceipts(ids, ids, {}), { waiting: [], dropped: true });
  assert.deepEqual(checkReceipts(["a"], ["a"], { a: "cancelled" }), { waiting: [], dropped: true });
});

test("a long shared thread opens on its newest messages with a quiet note", () => {
  assert.equal(renderToStaticMarkup(<Earlier omitted={undefined} />), "");
  const html = renderToStaticMarkup(<Earlier omitted={12} />);
  assert.ok(html.includes("Showing the latest messages"));
  assert.ok(html.includes('class="muted'));
  assert.ok(!html.includes("style="));
});
