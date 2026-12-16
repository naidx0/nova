import { test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import { readFileSync } from "node:fs";
Object.assign(globalThis, { matchMedia: () => ({ matches: false }), window: { nova: {} } });
const { Execution } = await import("../src/session");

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
