import React, { act } from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
// @ts-expect-error: jsdom ships no types here.
import { JSDOM } from "jsdom";
import { createRoot } from "react-dom/client";
import { renderToStaticMarkup } from "react-dom/server";
// product-copy: begin
import list from "../../crates/seq-usage/src/pricing.json";
// product-copy: end
import data from "../src/model_scores.json";

// The bridge the app's modules look for when they load: nothing here calls it.
const bridge = globalThis as any;
bridge.window = bridge;
bridge.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
bridge.nova = { call: async () => null, listen: () => () => {} };
const { arrange, Frontier, frontierModel, priceKey } = await import("../src/frontier");

const price = (input: number, output: number) => ({ input, output });
const prices = {
  cheap: price(1, 1), best: price(10, 10), worse: price(10, 10), middle: price(4, 4), dear: price(20, 20), unscored: price(2, 2),
};
const scores = {
  cheap: { name: "Cheap", score: 140 }, best: { name: "Best", score: 160 }, worse: { name: "Worse", score: 150 },
  middle: { name: "Middle", score: 139 }, dear: { name: "Dear", score: 160 }, unpriced: { name: "Unpriced", score: 170 },
};

test("the frontier is every model no other beats on both price and score", () => {
  const { points } = frontierModel([], prices, scores);
  assert.deepEqual(points.map((p) => p.id), ["cheap", "middle", "best", "worse", "dear"], "cheapest first");
  // Middle costs more than Cheap and scores less; Worse ties Best on price; Dear ties Best on score.
  assert.deepEqual(points.filter((p) => p.frontier).map((p) => p.id), ["cheap", "best"]);
  const twins = frontierModel([], { a: price(1, 1), b: price(1, 1) }, { a: { name: "A", score: 1 }, b: { name: "B", score: 1 } });
  assert.deepEqual(twins.points.map((p) => p.frontier), [true, true], "an exact tie beats neither");
});

test("price blends three parts input with one part output", () => {
  const { points } = frontierModel([], { m: price(4, 20) }, { m: { name: "M", score: 1 } });
  assert.equal(points[0].price, 8);
});

test("a model with no price or no score is left out and counted, never placed", () => {
  const { points, used, left } = frontierModel(
    [{ id: "best", tokens: 50 }, { id: "unpriced", tokens: 30 }, { id: "unscored", tokens: 20 }, { id: "mystery", tokens: 5 }, { id: "cheap", tokens: 0 }],
    prices, scores,
  );
  assert.equal(used, 4, "a model with no tokens in the period is not used");
  assert.deepEqual(left, ["unpriced", "unscored", "mystery"]);
  assert.deepEqual(points.filter((p) => p.tokens).map((p) => p.id), ["best"]);
  for (const bad of [price(0, 0), price(NaN, 1)])
    assert.equal(frontierModel([], { m: bad }, { m: { name: "M", score: 1 } }).points.length, 0, "no log of zero");
});

test("a model's log names resolve as the engine prices them, and only those", () => {
  assert.equal(priceKey("claude-haiku-4-5-20251001"), "claude-haiku-4-5");
  assert.equal(priceKey("anthropic/claude-opus-5-5[1m]"), "claude-opus-5-5");
  assert.equal(priceKey("claude-opus-5-5-latest"), "claude-opus-5-5");
  assert.equal(priceKey("gpt-5.5-turbo"), "gpt-5.5-turbo");
  const { points, used } = frontierModel([{ id: "claude-opus-5-5", tokens: 3 }, { id: "claude-opus-5-5[1m]", tokens: 4 }]);
  assert.equal(used, 1);
  assert.equal(points.find((p) => p.id === "claude-opus-5-5")!.tokens, 7, "one mark for one model");
  // An object's own prototype is no model.
  assert.deepEqual(frontierModel([{ id: "constructor", tokens: 1 }]).left, ["constructor"]);
});

test("every dataset names its source, its date and its terms, and every score is a plain number", () => {
  assert.ok(data.datasets.length);
  for (const d of data.datasets) {
    for (const url of [d.url, d.data_url, d.license_url]) assert.match(url, /^https:\/\//);
    assert.match(d.as_of, /^\d{4}-\d{2}-\d{2}$/);
    assert.ok(d.name && d.publisher && d.license);
    for (const [id, s] of Object.entries(d.scores) as [string, { score: number; low?: number; high?: number }][]) {
      assert.equal(id, priceKey(id), id + " is the id prices use");
      assert.ok(Number.isFinite(s.score), id);
      if (s.low !== undefined) assert.ok(s.low <= s.score && s.score <= s.high!, id);
    }
  }
});

const crowd = Object.keys(list.models).map((id, i) => ({ id, tokens: 1000 * (i + 1) }));
const overlap = (a: any, b: any) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

test("labels never cover each other or leave the plot, from a phone's width up", () => {
  const across = (y: number, a: number, b: number, l: any) => a < l.x + l.w && l.x < b && l.y + 3 < y && y < l.y + l.h - 3;
  const some = ["claude-opus-5-5", "claude-sonnet-5-5", "gpt-6.1-sol", "gpt-6-sol", "claude-haiku-5-5", "gpt-6-luna", "gpt-6-astra", "claude-fable-5-1"];
  for (const width of [300, 520, 900, 1100]) {
    const { points } = frontierModel(crowd.filter((m) => some.includes(m.id)));
    const { marks, plot } = arrange(points, width);
    const labels = marks.flatMap((m) => (m.label ? [m.label] : []));
    for (const id of some) assert.ok(marks.find((m) => m.id === id)!.label, id + " is labelled at " + width);
    labels.forEach((a, i) => {
      assert.ok(a.x >= 0 && a.x + a.w <= width && a.y >= 0 && a.y + a.h <= plot.bottom, "inside at " + width);
      labels.slice(i + 1).forEach((b) => assert.ok(!overlap(a, b), a.text + " over " + b.text + " at " + width));
    });
    const line = marks.filter((m) => m.frontier);
    if (width >= 520) for (const l of labels)
      line.slice(1).forEach((m, i) => assert.ok(!across(line[i].y, line[i].x, m.x, l), "the frontier strikes " + l.text + " at " + width));
    for (const m of marks) assert.ok(m.x >= plot.left && m.x <= plot.right && m.y >= plot.top && m.y <= plot.bottom);
  }
});

test("with every model used, names still never cover each other and the most used keeps its own", () => {
  for (const width of [300, 520, 700, 1100])
    for (const used of [crowd, crowd.map((m, i) => ({ ...m, tokens: 1000 * (crowd.length - i) }))]) {
      const { marks } = arrange(frontierModel(used).points, width);
      const labels = marks.flatMap((m) => (m.label ? [m.label] : []));
      labels.forEach((a, i) => labels.slice(i + 1).forEach((b) => assert.ok(!overlap(a, b), a.text + " over " + b.text + " at " + width)));
      assert.ok(marks.reduce((a, b) => (b.tokens > a.tokens ? b : a)).label, "the most used is named at " + width);
    }
});

test("a mark's area is its tokens, and a model not used is the same small dot", () => {
  const { marks } = arrange(frontierModel([{ id: "claude-opus-5-5", tokens: 400 }, { id: "gpt-6-sol", tokens: 100 }]).points, 900);
  const size = (id: string) => marks.find((m) => m.id === id)!.size;
  assert.equal(size("claude-opus-5-5"), 2 * size("gpt-6-sol"));
  assert.equal(size("gpt-5"), size("claude-opus-4-1"));
  assert.ok(size("gpt-5") < size("gpt-6-sol"));
});

test("the chart says what it plots, whose scores they are and that these are list prices", () => {
  const html = renderToStaticMarkup(
    <Frontier models={[{ id: "claude-opus-5-5", tokens: 3_000_000 }, { id: "mystery", tokens: 5 }]} period="the past 7 days" />,
  );
  assert.match(html, /1 of your 2 models/);
  assert.match(html, /mystery/);
  assert.match(html, /Epoch Capabilities Index/);
  assert.match(html, /Epoch AI/);
  assert.match(html, /CC BY 4\.0/);
  for (const iso of [data.datasets[0].as_of, list.snapshot]) {
    const [y, m, d] = iso.split("-").map(Number);
    const month = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" ")[m - 1];
    assert.ok(html.includes(`as of ${month} ${d}, ${y}`), iso);
  }
  assert.match(html, /long prompts can cost more/);
  assert.match(html, /List prices, not your bill/);
  assert.match(html, /3 parts input, 1 part output/);
  assert.doesNotMatch(html, /you paid|you spent|your cost/i);
  // The text equivalent has the person's own models with every number the chart draws.
  const table = html.slice(html.indexOf("<table"), html.indexOf("</table>"));
  assert.match(table, /Claude Opus 5\.5/);
  const rate = list.models["claude-opus-5-5"];
  assert.ok(table.includes(data.datasets[0].scores["claude-opus-5-5"].score.toFixed(1)));
  assert.ok(table.includes("$" + ((3 * rate.input + rate.output) / 4).toFixed(2)));
  assert.match(table, /3M|3\.0M/);
  assert.doesNotMatch(table, /GPT-5 nano/);
  assert.ok(!html.includes(String.fromCharCode(183)), "no middle dot");
});

test("no usage, or none that can be placed, is one plain line and no chart", () => {
  const none = renderToStaticMarkup(<Frontier models={[]} period="the past 7 days" />);
  assert.match(none, /No model usage in the past 7 days/);
  const unknown = renderToStaticMarkup(<Frontier models={[{ id: "mystery", tokens: 5 }]} period="the past 7 days" />);
  assert.match(unknown, /1 of your 1 model /);
  for (const html of [none, unknown]) assert.doesNotMatch(html, /frontPlot|<table/);
});

test("focus and hover show a mark's details, the arrow keys move by price and Escape closes", async () => {
  const dom = new JSDOM("<div id=root></div>", { pretendToBeVisual: true });
  const g = globalThis as any;
  const kept = { window: g.window, document: g.document, ResizeObserver: g.ResizeObserver };
  Object.assign(g, { window: dom.window, document: dom.window.document, IS_REACT_ACT_ENVIRONMENT: true,
    ResizeObserver: class { observe() {} disconnect() {} } });
  const root = createRoot(dom.window.document.getElementById("root")!);
  try {
    await act(async () => root.render(
      <Frontier models={[{ id: "claude-opus-5-5", tokens: 100 }, { id: "gpt-6.1-sol", tokens: 50 }]} period="the past 7 days" />));
    const doc = dom.window.document;
    const tip = () => doc.querySelector("[role=tooltip]")?.textContent ?? "";
    const stops = [...doc.querySelectorAll<HTMLElement>(".frontMark")];
    assert.equal(stops.filter((m) => m.tabIndex === 0).length, 1, "one tab stop");
    const opus = stops.find((m) => /^Claude Opus 5\.5/.test(m.getAttribute("aria-label")!))!;
    assert.equal(opus.tabIndex, 0, "it starts on the model used most");
    await act(async () => opus.focus());
    assert.match(tip(), /Claude Opus 5\.5/);
    const range = data.datasets[0].scores["claude-opus-5-5"];
    assert.ok(tip().includes(range.low.toFixed(1) + " to " + range.high.toFixed(1)));
    const cheapest = frontierModel([]).points[0].name;
    const key = (k: string) => act(async () => {
      doc.activeElement!.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: k, bubbles: true }));
    });
    await key("Home");
    assert.ok(tip().startsWith(cheapest));
    assert.match(tip(), /Not used/);
    await key("ArrowRight");
    assert.ok(tip() && !tip().startsWith(cheapest));
    await key("Escape");
    assert.equal(tip(), "");
    const plot = doc.querySelector(".frontPlot")!;
    const sol = stops.find((m) => /^GPT-6\.1 Sol/.test(m.getAttribute("aria-label")!))!;
    await act(async () => {
      plot.dispatchEvent(new dom.window.MouseEvent("pointermove", { bubbles: true,
        clientX: parseFloat(sol.style.left) + 2, clientY: parseFloat(sol.style.top) - 2 }));
    });
    assert.match(tip(), /GPT-6\.1 Sol/, "the nearest mark answers the pointer");
  } finally {
    await act(async () => root.unmount());
    Object.assign(g, kept);
  }
});
