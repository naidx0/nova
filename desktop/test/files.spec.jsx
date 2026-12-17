// @vitest-environment jsdom
import React, { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

vi.hoisted(() => { window.nova = { call: vi.fn() }; window.matchMedia = () => ({ matches: false }); });
vi.mock("../src/editor", () => ({ default: () => null }));
vi.mock("../src/file_preview", async (original) => ({ ...(await original()), default: () => null }));
const { Files } = await import("../src/workbench");

const files = ["README.md", "results/sweep.md", "src/app.ts"];
let host, root, scrolled;
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  window.nova.call.mockImplementation(async (method) => (method === "files" ? files : null));
  scrolled = [];
  Element.prototype.scrollIntoView = function () { scrolled.push(this.title); };
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  host.remove();
  delete Element.prototype.scrollIntoView;
  window.nova.call.mockReset();
  vi.unstubAllGlobals();
});

const show = (name) => act(async () => {
  root.render(<Files scope={{ thread: "1" }} prefs={{ theme: "light" }} rev={0} changes={[]} name={name} select={() => {}} hidden={false} />);
  await new Promise((done) => setTimeout(done, 0));
});
const row = (path) => host.querySelector(`button[title="${path}"]`);
const folder = (label) => [...host.querySelectorAll("button[aria-expanded]")].find((b) => b.textContent === label);

// A chat link names a file for Files. Narrower than its two columns Files shows that file alone, and Back to files
// clears the name: the list it returns to used to mark the folder's first file and keep a folded folder folded.
test("a file a link opens unfolds its folder, comes into view and stays marked after Back to files", async () => {
  await show(undefined);
  expect(row("README.md").getAttribute("aria-current")).toBe("true");
  await act(async () => folder("results").click());
  await act(async () => folder("results").click());
  expect(row("results/sweep.md")).toBeNull();

  await show("results/sweep.md");
  expect(folder("results").getAttribute("aria-expanded")).toBe("true");
  expect(row("results/sweep.md").getAttribute("aria-current")).toBe("true");
  expect(scrolled).toContain("results/sweep.md");

  scrolled.length = 0;
  await show(undefined);
  expect(row("results/sweep.md").getAttribute("aria-current")).toBe("true");
  expect(row("README.md").getAttribute("aria-current")).toBe("false");
  expect(scrolled).toEqual(["results/sweep.md"]);
});
