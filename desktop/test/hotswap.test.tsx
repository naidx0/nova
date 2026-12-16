import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import { RunAction } from "../src/limit_card";

test("checkpoint continues on the selected model and swaps only on a changed live pick", () => {
  const props = {
    thread: "9", checkpoint: { prompt: 11, agent: "a", model: "first", effort: "low" },
    provider: "a", model: "first", effort: "low", name: "First", refresh() {}, report() {},
  };
  const render = (live: boolean, model = "first", effort = "low") =>
    renderToStaticMarkup(<RunAction {...props} live={live} model={model} effort={effort} />);
  assert.match(render(false), /Continue on First/);
  assert.equal(render(true), "");
  assert.match(render(true, "second"), /Swap &amp; continue/);
  assert.match(render(true, "first", "high"), /Swap &amp; continue/);
});
