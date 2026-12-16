import { test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import { readFileSync } from "node:fs";
Object.assign(globalThis, { matchMedia: () => ({ matches: false }), window: { nova: {} } });
const { Execution, Earlier } = await import("../src/session");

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
