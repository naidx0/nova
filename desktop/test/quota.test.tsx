import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
import type { Data } from "../src/api";
import { Quota } from "../src/quota";

// Keep this server render out of the UI suite's stub window. Number Flow expects
// a browser to draw its digits once it sees a window.
const { JSDOM } = createRequire(import.meta.url)("jsdom");

test("the rail draws only rings and describes each reporting plan without opening Usage", () => {
  const window = (used_pct: number, id = "five_hour") => ({
    id, kind: id === "five_hour" ? "session" : "weekly", label: id === "five_hour" ? "Session" : "Weekly",
    used_pct, observed_at: Date.now(), resets_at: null, window_mins: null,
  });
  const meter = (account_id: string, used: number) => ({
    account_id, account_label: account_id, provider: "claude", plan: null,
    state: { state: "fresh" }, session: window(used), weekly: null,
  });
  const rail = (limits: Data[]) => {
    const html = renderToStaticMarkup(<Quota limits={limits} open={() => {}} />);
    const button = JSDOM.fragment(html).querySelector("button") as HTMLButtonElement;
    assert.equal(button.querySelector('[role="tooltip"]'), null);
    const visible = Array.from(button.childNodes, (node) => node.textContent).filter(Boolean).join(" ");
    return { html, visible };
  };
  const unknown = { ...meter("Unsupported", 0), state: { state: "unknown", why: "never_read" }, session: null };
  const missing = [
    unknown,
    { ...meter("Old", 99), state: { state: "unknown", why: "stale" } },
    { ...meter("Expired", 100), session: { ...window(100), resets_at: Date.now() - 1 } },
    meter("Invalid", NaN), meter("Infinite", Infinity),
    { ...unknown, state: { state: "fresh" }, windows: [window(100, "weekly:opus_only")] },
  ];
  const two = rail([...missing, meter("Studio", 0), {
    ...meter("Review", 30), weekly: window(84, "weekly:all_models"),
  }]);
  // The rail is icon-only. The accessible name keeps the readings and count.
  assert.equal(two.visible, "");
  assert.match(two.html, /aria-label="Usage[^"]*16% left[^"]*2 plans/);
  assert.doesNotMatch(two.html, /Unsupported|Old|Invalid|Infinite/);
  assert.equal(rail(missing).visible, "No data");
  assert.match(rail([unknown, meter("Studio", 0)]).html, /Session 100% left/);
  assert.match(rail([meter("Studio", 100)]).html, /Session 0% left/);
  for (const used of [99.6, 99.99]) {
    const last = rail([meter("Studio", used), meter("Work", 20)]);
    assert.equal(last.visible, "");
    assert.match(last.html, /aria-label="Usage Lowest: &lt;1% left across 2 plans/);
    assert.doesNotMatch(last.html, /\b0% left|stroke-dasharray="0 100"/);
    assert.match(rail([meter("Studio", used)]).html, /Session &lt;1% left/);
  }
  // A tighter session must not replace a live weekly reading.
  for (const id of ["weekly", "weekly:all_models", "seven_day", undefined]) {
    const weekly = { ...window(24, "weekly"), id, label: id?.startsWith("weekly") ? "All models" : "WEEKLY" };
    const plans = rail([{ ...meter("Studio", 92), weekly }, meter("Work", 45)]);
    assert.deepEqual([...plans.html.matchAll(/stroke-dasharray="([\d.]+) 100"/g)].map(m => m[1]), ["76", "55"]);
    assert.match(plans.html, /Usage Lowest: 55% left across 2 plans/);
    assert.match(plans.html, /Session 8% left/);
    assert.match(rail([{ ...meter("Studio", 92), weekly: { ...weekly, resets_at: Date.now() - 1 } }]).html,
      /stroke-dasharray="8 100"/);
  }
  const many = rail(Array.from({ length: 12 }, (_, i) => meter(String(i), i === 11 ? 100 : i)));
  assert.equal(many.visible, "");
  assert.match(many.html, /aria-label="Usage Lowest: 0% left across 12 plans/);
  assert.equal(many.html.match(/pathLength="100"/g)?.length, 3);
  assert.match(many.html, /stroke-dasharray="0 100"/);
});
