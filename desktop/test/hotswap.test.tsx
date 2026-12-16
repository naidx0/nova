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
