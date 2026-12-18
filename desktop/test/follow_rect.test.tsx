import assert from "node:assert/strict";
import { test } from "node:test";
import { followRect } from "../src/follow_rect";

// The Browser's page is a native view placed in window coordinates. A ResizeObserver sees its slot change size, never
// move: dragging the chat column or opening a panel beside it moved the slot and left the page floating over the chat.
function frames() {
  const queue: (() => void)[] = [];
  const g = globalThis as any;
  g.requestAnimationFrame = (fn: () => void) => queue.push(fn);
  g.cancelAnimationFrame = () => queue.length = 0;
  return () => queue.splice(0).forEach((fn) => fn());
}

test("the page follows its slot when the slot moves without changing size, once per move", () => {
  const frame = frames();
  const rect = { x: 544, y: 120, width: 700, height: 500 };
  const slot = { getBoundingClientRect: () => ({ ...rect }) } as Element;
  let moved = 0;
  const stop = followRect(() => slot, () => moved++);
  frame();
  frame();
  assert.equal(moved, 0, "a slot that stays put is not reported");
  rect.x = 324;
  frame();
  assert.equal(moved, 1, "moved sideways, same size");
  frame();
  assert.equal(moved, 1, "reported once, not every frame");
  rect.y = 90;
  frame();
  assert.equal(moved, 2, "moved down or up");
  rect.height = 480.4;
  frame();
  assert.equal(moved, 3, "a resize is still reported");
  stop();
  rect.x = 10;
  frame();
  assert.equal(moved, 3, "nothing after it stops");
});

test("a slot that is gone is waited for, not reported", () => {
  const frame = frames();
  let slot: Element | null = null;
  let moved = 0;
  const stop = followRect(() => slot, () => moved++);
  frame();
  assert.equal(moved, 0);
  stop();
});

test("the Browser follows its slot with it", async () => {
  const { readFileSync } = await import("node:fs");
  const bench = readFileSync(new URL("../src/workbench.tsx", import.meta.url), "utf8");
  assert.match(bench, /followRect\(\(\) => host\.current, sync\)/);
});
