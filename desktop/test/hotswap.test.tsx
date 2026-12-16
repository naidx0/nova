import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
// The desktop API reads the system theme and bridge when its module loads.
Object.assign(globalThis, { matchMedia: () => ({ matches: false }), window: { nova: {} } });
const visit = { place: { current: { visit: 1 } }, clear() {} };
const { RunAction } = await import("../src/limit_card");

test("checkpoint continues on the selected model and swaps only on a changed live pick", () => {
  const props = {
    ...visit, thread: "9", checkpoint: { prompt: 11, agent: "a", model: "first", effort: "low" },
    provider: "a", model: "first", effort: "low", name: "First", refresh() {}, report() {},
  };
  const render = (live: boolean, model = "first", effort = "low") =>
    renderToStaticMarkup(<RunAction {...props} live={live} model={model} effort={effort} />);
  assert.match(render(false), /Continue on First/);
  const swap = renderToStaticMarkup(<RunAction {...props} live provider="codex" />);
  assert.match(swap, /Codex will receive this thread/);
  assert.match(swap, /Swap &amp; continue/);
  assert.equal(render(true), "");
  assert.match(render(true, "second"), /Swap &amp; continue/);
  assert.match(render(true, "first", "high"), /Swap &amp; continue/);
});

test("the usage limit owns recovery while its card is visible", () => {
  const props = { ...visit, thread: "9", checkpoint: { prompt: 11, agent: "a", model: "first" },
    provider: "b", model: "second", name: "Second", effort: "", refresh() {}, report() {} };
  for (const live of [false, true]) {
    assert.equal(renderToStaticMarkup(<RunAction {...props} live={live} limited />), "");
    assert.match(renderToStaticMarkup(<RunAction {...props} live={live} />), /limitHoldActions/);
  }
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
  const run = { ...visit, checkpoint: { prompt: 11, agent: "a", model: "first" }, live: false,
    provider: "a", model: "first", name: "First", effort: "" };
  const props = { thread: "9", run, refresh() {}, report() {}, keep() {} };
  const hold = { provider: "claude", resets_at_ms: Date.now() + 60000, armed: true, waiting: false };
  const limited = renderToStaticMarkup(<ThreadActions {...props} hold={hold} />);
  assert.equal(limited.match(/class="limitHold"/g)?.length, 1);
  assert.match(limited, /Claude reached its usage limit/);
  assert.doesNotMatch(limited, /Run interrupted/);
  assert.match(renderToStaticMarkup(<ThreadActions {...props} />), /Continue on First/);
});
