// @vitest-environment jsdom
// Standalone DOM checks: vitest run desktop/test/transcript.spec.jsx (Vitest 4 with jsdom).
import React, { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { Transcript } from "../src/thread";
import { blocks, createBlockParser } from "../src/markdown";

vi.hoisted(() => { window.nova = {}; window.matchMedia = () => ({ matches: true }); });
const draws = vi.hoisted(() => vi.fn());
vi.mock("../src/message", async (original) => {
  const actual = await original();
  return { ...actual, Message(props) {
    draws(props.text);
    return <actual.Message {...props} />;
  } };
});

let host, root;
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(640);
  vi.spyOn(Element.prototype, "scrollHeight", "get").mockReturnValue(16000);
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function () {
    // The spacer spans all measured and estimated rows, not just one turn.
    if (this.matches(".longList > div")) return parseFloat(this.style.height);
    return this.classList.contains("transcript") ? 640 : 160;
  });
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
  draws.mockClear();
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

function thread(count) {
  const messages = Array.from({ length: count }, (_, id) => ({
    id, role: "user", body: "Prompt " + id, created_at: id,
  }));
  const open = vi.fn();
  return (live) => act(async () => {
    root.render(<Transcript messages={messages} working live={live} changes={[]} artifacts={[]}
      agents={[]} stopAgents={() => {}} open={open} />);
  });
}

test("only the last turn draws again while the composer and stream change", async () => {
  const render = thread(30);
  await render("first");
  expect(host.querySelectorAll("section")).toHaveLength(30);
  expect(draws).toHaveBeenCalledWith("Prompt 0");
  draws.mockClear();
  await render("first");
  await render("first delta");
  expect(draws).toHaveBeenCalledWith("first delta");
  expect(draws.mock.calls.flat().filter((s) => s.startsWith("Prompt ") && s !== "Prompt 29")).toEqual([]);
});

test("a hundred turns keep a bounded window and the same live DOM at either end", async () => {
  const render = thread(100);
  await render("anchor\n\nnext");
  const pane = host.querySelector(".transcript");
  const article = pane.querySelector(".streaming");
  expect(article).toBeTruthy();
  for (const offset of [0, 8000, 0]) {
    await act(async () => {
      pane.scrollTop = offset;
      pane.dispatchEvent(new Event("scroll"));
    });
    await render("anchor\n\nnext " + offset);
    expect(pane.querySelectorAll("section").length).toBeGreaterThan(1);
    expect(pane.querySelectorAll("section").length).toBeLessThan(25);
    expect(pane.querySelector(".prompt").textContent === "Prompt 0").toBe(offset === 0);
    expect(Array.from(pane.querySelectorAll("section .prompt")).at(-1).textContent).toBe("Prompt 99");
    expect(pane.querySelector(".streaming")).toBe(article);
  }
});

test("a streaming parser agrees with a fresh split at every partial line and after edits", () => {
  const parse = createBlockParser();
  const text = "# Head\n\nFirst\n\n- item\n\n1. next\n\n> quote\n\n| A | B |\n|---|---|\n|a|b|\n\n" +
    "```ts\n<a>\n\n[ref]: url\n```\n\n~~~\n\ncode\n~~~\n\nEnd";
  for (const source of [text, text + "\n\n[ref]: here", text + "\n\n<div>", "[a\n\nb]: url", "x\n\ny", "x\n\n- y", ""]) {
    for (let n = 0; n <= source.length; n++) {
      const partial = source.slice(0, n);
      expect(parse(partial)).toEqual(blocks(partial));
    }
  }
});

test("measuring history keeps the end pinned before the browser delivers scroll events", async () => {
  // The live turn fills a screen. History starts at its estimated size, then the row refs measure it.
  vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(function () {
    const height = this.querySelector(".longList > div")?.style.height;
    return (parseFloat(height) || 0) + 640;
  });
  const tops = new WeakMap();
  vi.spyOn(Element.prototype, "scrollTop", "get").mockImplementation(function () { return tops.get(this) ?? 0; });
  vi.spyOn(Element.prototype, "scrollTop", "set").mockImplementation(function (top) {
    tops.set(this, Math.min(top, this.scrollHeight - this.clientHeight));
  });
  await thread(100)("first");
  const pane = host.querySelector(".transcript");
  expect(pane.scrollTop).toBeGreaterThan(0);
  expect(pane.scrollTop).toBe(pane.scrollHeight - pane.clientHeight);
});

test("an expanded prompt stays expanded when the next turn begins", async () => {
  const messages = [{ id: 1, role: "user", body: "long prompt ".repeat(80), created_at: 0 }];
  const props = { working: true, changes: [], artifacts: [], open: vi.fn(), live: "reply" };
  await act(async () => root.render(<Transcript {...props} messages={messages} />));
  act(() => host.querySelector(".prompt button").click());
  const prompt = host.querySelector(".prompt");
  expect(prompt.dataset.fold).toBe("open");
  const next = { id: 2, role: "user", body: "next", created_at: 1 };
  await act(async () => root.render(<Transcript {...props} messages={[...messages, next]} />));
  expect(host.querySelector(".prompt")).toBe(prompt);
  expect(prompt.dataset.fold).toBe("open");
});
