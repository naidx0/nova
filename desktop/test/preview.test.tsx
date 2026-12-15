import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
const { VIEWPORTS, fit, ring, level, snapshot } = createRequire(import.meta.url)("../preview.cjs");

test("Desktop fills the pane; Tablet and Phone sit centred at their width, never wider than the pane", () => {
  const pane = { x: 600, y: 90, width: 700, height: 500 };
  assert.deepEqual(fit(pane, "desktop"), pane);
  assert.deepEqual(fit(pane, "phone"), { x: 755, y: 90, width: 390, height: 500 });
  // A pane narrower than the device fills it, as a phone held up to a small window would.
  assert.deepEqual(fit(pane, "tablet"), pane);
  assert.deepEqual(fit({ ...pane, width: 1001 }, "tablet"), { x: 716, y: 90, width: 768, height: 500 });
  // An unknown name is Desktop; the bounds stay whole pixels.
  assert.deepEqual(fit(pane, "watch"), pane);
  for (const name of Object.keys(VIEWPORTS))
    for (const width of [0, 389, 391, 767, 1279]) {
      const r = fit({ x: 11, y: 7, width, height: 300 }, name);
      assert.ok([r.x, r.y, r.width, r.height].every(Number.isInteger), name + " " + width);
      assert.ok(r.x >= 11 && r.x + r.width <= 11 + width, name + " " + width);
    }
});

test("the console keeps the last hundred lines of one page, each cut short, and counts what went wrong", () => {
  const logs = ring();
  logs.push("info", "boot");
  logs.push("warning", "deprecated");
  logs.push("error", "x".repeat(5000), "http://localhost:5173/src/main.ts", 12);
  assert.deepEqual(logs.counts(), { errors: 1, warnings: 1, total: 3 });
  const [, , last] = logs.list();
  assert.equal(last.text.length, 2000);
  assert.equal(last.source, "http://localhost:5173/src/main.ts:12");
  for (let n = 0; n < 250; n++) logs.push("error", "e" + n);
  const kept = logs.list();
  assert.equal(kept.length, 100);
  assert.equal(kept[0].text, "e150");
  assert.equal(kept.at(-1).text, "e249");
  assert.deepEqual(logs.counts(), { errors: 100, warnings: 0, total: 100 });
  // A copy: what a caller holds does not move under it.
  kept.length = 0;
  assert.equal(logs.list().length, 100);
  logs.clear();
  assert.deepEqual(logs.counts(), { errors: 0, warnings: 0, total: 0 });
});

test("console levels read the same from Electron's named and numbered forms", () => {
  assert.deepEqual(["debug", "info", "warning", "error"].map(level), ["debug", "info", "warning", "error"]);
  assert.deepEqual([0, 1, 2, 3].map(level), ["debug", "info", "warning", "error"]);
  assert.equal(level("warn"), "warning");
  assert.equal(level(undefined), "info");
});

test("a page snapshot for an agent never carries a password, card or one-time code", () => {
  const field = (props: Record<string, unknown>) => ({ tagName: "INPUT", type: "text", value: "", labels: [], ...props });
  const fields = [
    field({ name: "email", value: "ada@example.test", labels: [{ innerText: " Email " }] }),
    field({ type: "password", name: "pw", value: "hunter2" }),
    field({ name: "card", autocomplete: "cc-number", value: "4111111111111111" }),
    field({ name: "otp", autocomplete: "one-time-code", value: "123456" }),
    field({ type: "hidden", name: "csrf", value: "token-value" }),
    { tagName: "TEXTAREA", type: "textarea", name: "note", value: "hello", labels: [] },
  ];
  const g = globalThis as Record<string, unknown>;
  const saved = { document: g.document, location: g.location };
  g.document = {
    title: "Sign in",
    body: { innerText: "Welcome back" },
    querySelectorAll: () => fields,
  };
  g.location = { href: "http://localhost:5173/login" };
  try {
    const shot = snapshot();
    assert.equal(shot.url, "http://localhost:5173/login");
    assert.equal(shot.title, "Sign in");
    assert.equal(shot.text, "Welcome back");
    const text = JSON.stringify(shot);
    for (const secret of ["hunter2", "4111111111111111", "123456", "token-value"]) assert.ok(!text.includes(secret), secret);
    assert.deepEqual(shot.fields[0], { tag: "input", type: "text", name: "email", label: "Email", value: "ada@example.test" });
    assert.deepEqual(shot.fields.slice(1, 5).map((f: { secret?: boolean }) => f.secret), [true, true, true, true]);
    assert.equal(shot.fields[5].value, "hello");
    // The snapshot runs in the page as source text: it must stand alone.
    assert.doesNotThrow(() => new Function("return (" + snapshot.toString() + ")")());
  } finally {
    Object.assign(g, saved);
  }
});
