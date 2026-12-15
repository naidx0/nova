import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { LIMIT, start, visit, step, here, canBack, canForward, navKey, navButton, navGate } from "../src/history";

const thread = (id: string) => ({ page: "Thread", thread: id });

test("history walks back and forward over the places visited, and a new place cuts the forward ones", () => {
  let h = start({ page: "New thread" });
  assert.ok(!canBack(h) && !canForward(h));
  h = visit(h, thread("1"));
  h = visit(h, { page: "Usage" });
  h = visit(h, { page: "Connectors" });
  assert.deepEqual(here(h), { page: "Connectors" });
  h = step(h, -1);
  h = step(h, -1);
  assert.deepEqual(here(h), thread("1"));
  assert.ok(canBack(h) && canForward(h));
  h = step(h, 1);
  assert.deepEqual(here(h), { page: "Usage" });
  // Chrome's rule: going somewhere new from the middle drops what was ahead.
  h = visit(h, { page: "Pilots" });
  assert.ok(!canForward(h));
  assert.deepEqual(h.stack.map((p) => p.page), ["New thread", "Thread", "Usage", "Pilots"]);
});

test("stepping past either end stays put and returns the same history", () => {
  const h = visit(start({ page: "Activity" }), { page: "Usage" });
  const end = step(h, 1);
  assert.equal(end, h);
  const first = step(step(h, -1), -1);
  assert.deepEqual(here(first), { page: "Activity" });
  assert.equal(step(first, -1), first);
});

test("visiting the place already shown adds nothing, whatever the thread id's form", () => {
  let h = start({ page: "Usage" });
  const same = visit(h, { page: "Usage" });
  assert.equal(same, h);
  h = visit(h, thread("7"));
  assert.equal(visit(h, thread("7")), h);
  assert.equal(visit(visit(h, { page: "Thread", thread: undefined }), { page: "Thread" }).stack.length, 3);
  // A different thread on the same page is a new place.
  assert.equal(visit(h, thread("8")).stack.length, 3);
});

test("history keeps the last fifty places", () => {
  let h = start({ page: "New thread" });
  for (let n = 0; n < 120; n++) h = visit(h, thread(String(n)));
  assert.equal(h.stack.length, LIMIT);
  assert.equal(LIMIT, 50);
  assert.equal(h.at, LIMIT - 1);
  assert.deepEqual(here(h), thread("119"));
  assert.deepEqual(h.stack[0], thread("70"));
  let back = h;
  for (let n = 0; n < 200; n++) back = step(back, -1);
  assert.equal(back.at, 0);
});

test("Back and Forward keys are Cmd+[ and Cmd+] on a Mac and Alt+Left and Alt+Right elsewhere", () => {
  const key = (key: string, mods: Partial<Record<"metaKey" | "ctrlKey" | "altKey" | "shiftKey", boolean>> = {}) => ({
    key, metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...mods,
  });
  assert.equal(navKey(key("[", { metaKey: true }), true), -1);
  assert.equal(navKey(key("]", { metaKey: true }), true), 1);
  assert.equal(navKey(key("ArrowLeft", { altKey: true }), false), -1);
  assert.equal(navKey(key("ArrowRight", { altKey: true }), false), 1);
  // Not navigation: a bare arrow, Cmd+Left and Alt+Left on a Mac (they move the caret in text), Cmd+[ off a Mac,
  // extra modifiers.
  assert.equal(navKey(key("ArrowLeft", { metaKey: true }), true), 0);
  assert.equal(navKey(key("ArrowLeft"), false), 0);
  assert.equal(navKey(key("ArrowLeft", { altKey: true }), true), 0);
  assert.equal(navKey(key("[", { ctrlKey: true }), false), 0);
  assert.equal(navKey(key("[", { metaKey: true, shiftKey: true }), true), 0);
  assert.equal(navKey(key("ArrowLeft", { altKey: true, ctrlKey: true }), false), 0);
});

test("a mouse's side buttons are Back (button 3) and Forward (button 4)", () => {
  assert.equal(navButton(3), -1);
  assert.equal(navButton(4), 1);
  for (const b of [0, 1, 2, 5]) assert.equal(navButton(b), 0);
});

test("one press heard twice (the mouse button and the OS's app command) steps once", () => {
  const gate = navGate(80);
  assert.equal(gate(-1, 1000), true);
  assert.equal(gate(-1, 1030), false, "the same press's app command");
  assert.equal(gate(-1, 1200), true, "a second press");
  assert.equal(gate(1, 1210), true, "the other way is a new press");
  assert.equal(gate(0, 1300), false, "no direction is no step");
});

test("the window hears Back and Forward from keys, side buttons, app commands and swipes, and its header shows both", () => {
  const host = readFileSync(new URL("../main.cjs", import.meta.url), "utf8");
  assert.match(host, /command === "browser-backward"\) nav\(-1\)/);
  assert.match(host, /command === "browser-forward"\) nav\(1\)/);
  assert.match(host, /win\.on\("swipe"[^]*?direction === "left"\) nav\(-1\)[^]*?direction === "right"\) nav\(1\)/);
  const app = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  assert.match(app, /if \(topic === "nav"\) return now\.current\.travel\(/);
  assert.match(app, /places\.navKey\(e, mac\)/);
  assert.match(app, /window\.addEventListener\("mouseup", mouse\)/);
  assert.match(app, /setTrail\(\(t\) => places\.visit\(t, \{ page, thread \}\)\), \[page, thread\]/,
    "every way to a screen or thread is recorded, not only the sidebar's");
  assert.match(app, /aria-label="Back" disabled=\{!places\.canBack\(trail\)\}/);
  assert.match(app, /aria-label="Forward"\s+disabled=\{!places\.canForward\(trail\)\}/);
});
