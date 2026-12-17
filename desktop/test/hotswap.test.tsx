import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
// The desktop API reads the system theme and bridge when its module loads.
Object.assign(globalThis, { matchMedia: () => ({ matches: false }), window: { nova: {} } });
const visit = { place: { current: { visit: 1 } }, clear() {} };
const { RunAction } = await import("../src/limit_card");

// A pick in the composer is the person's answer: their next send hands the thread over with its context, so a changed
// pick never asks again above the box ("Claude will receive this thread's context", "Continue on Opus").
test("an interrupted run offers Continue only on the pick it ran on, and a changed pick asks nothing", () => {
  const props = {
    ...visit, thread: "9", checkpoint: { prompt: 11, agent: "a", model: "first", effort: "low" },
    provider: "a", model: "first", effort: "low", name: "First", refresh() {}, report() {},
  };
  const same = renderToStaticMarkup(<RunAction {...props} />);
  assert.match(same, /Run interrupted/);
  assert.match(same, /Continue on First/);
  for (const changed of [{ provider: "codex", name: "Codex" }, { model: "second", name: "Second" }, { effort: "high" }]) {
    const html = renderToStaticMarkup(<RunAction {...props} {...changed} />);
    assert.equal(html, "", JSON.stringify(changed));
    assert.doesNotMatch(html, /will receive this thread|Continue on|Swap/);
  }
  // A checkpoint that names no model or effort (a failover cleared them) matches whatever the composer resolves.
  const open = { ...props, checkpoint: { prompt: 11, agent: "a", model: "" } };
  assert.match(renderToStaticMarkup(<RunAction {...open} model="second" effort="high" name="Second" />), /Continue on Second/);
});

test("the usage limit owns recovery while its card is visible", () => {
  const props = { ...visit, thread: "9", checkpoint: { prompt: 11, agent: "a", model: "first" },
    provider: "a", model: "first", name: "First", effort: "", refresh() {}, report() {} };
  assert.equal(renderToStaticMarkup(<RunAction {...props} limited />), "");
  assert.match(renderToStaticMarkup(<RunAction {...props} />), /limitHoldActions/);
});

test("a swap clears only its submitted pick and reports failures only on its own visit", async () => {
  const { finishSwap } = await import("../src/limit_card");
  const place = { current: { visit: 1 } };
  const results: string[] = [];
  const complete = (work: Promise<null>) => finishSwap(work, place, () => results.push("clear"), (why) => results.push(why));
  const late = complete(Promise.reject(new Error("old")));
  const moved = complete(Promise.resolve(null));
  place.current.visit += 2;
  await Promise.all([late, moved]);
  assert.deepEqual(results, []);
  await complete(Promise.resolve(null));
  await complete(Promise.reject(new Error("current")));
  assert.deepEqual(results, ["clear", "current"]);
});

test("the composer shows one recovery action when a checkpoint also has a usage hold", async () => {
  const { ThreadActions } = await import("../src/limit_card");
  const run = { ...visit, checkpoint: { prompt: 11, agent: "a", model: "first" },
    provider: "a", model: "first", name: "First", effort: "" };
  const props = { thread: "9", run, refresh() {}, report() {} };
  const hold = { id: 30, provider: "claude", resets_at_ms: Date.now() + 60000, armed: true, waiting: false };
  const limited = renderToStaticMarkup(<ThreadActions {...props} hold={hold} />);
  assert.equal(limited.match(/class="limitHold"/g)?.length, 1);
  assert.match(limited, /Claude reached its usage limit/);
  assert.doesNotMatch(limited, /Run interrupted/);
  assert.match(renderToStaticMarkup(<ThreadActions {...props} />), /Continue on First/);
});

test("a pick that moves the thread to another agent draws nothing above the composer", async () => {
  const { ThreadActions } = await import("../src/limit_card");
  const run = { ...visit, checkpoint: { prompt: 11, agent: "grok", model: "grok-4" },
    provider: "claude", model: "opus", name: "Opus", effort: "" };
  assert.equal(renderToStaticMarkup(<ThreadActions thread="9" run={run} refresh={() => {}} report={() => {}} />), "");
});
