// @vitest-environment jsdom
// The Add server and Import sheets as a person uses them: typing, Test connection, Import.
import React, { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { AddServer, ImportServers, SetHeaders } from "../src/connector_sheets";

vi.hoisted(() => { window.nova = { call: vi.fn() }; window.matchMedia = () => ({ matches: true }); });

let host, root;
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  window.nova.call.mockReset();
  host.remove();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const typeInto = (input, value) => {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(input, value);
  input.dispatchEvent(new Event("input", { bubbles: true }));
};
const button = (name) => [...host.querySelectorAll("button")].find((b) => b.textContent.trim() === name);

test("a Test connection answer for an address changed since is never shown", async () => {
  let answer;
  window.nova.call.mockImplementation((method) =>
    method === "connector_try" ? new Promise((done) => (answer = done)) : Promise.resolve(null));
  await act(async () => root.render(<AddServer taken={[]} close={() => {}} added={() => {}} />));
  await act(async () => typeInto(host.querySelector("input[name=name]"), "Docs"));
  await act(async () => button("URL").click());
  await act(async () => typeInto(host.querySelector("input[name=url]"), "https://one.example.test/mcp"));
  await act(async () => button("Test connection").click());
  await act(async () => typeInto(host.querySelector("input[name=url]"), "https://two.example.test/mcp"));
  await act(async () => answer({ tools: ["from_one"], error: null, sign_in: false }));
  expect(host.textContent).not.toContain("from_one");
  expect(host.textContent).not.toContain("Connected");
  // The address on the sheet now is tested and its answer shown.
  await act(async () => button("Test connection").click());
  await act(async () => answer({ tools: ["from_two"], error: null, sign_in: false }));
  expect(host.textContent).toContain("from_two");
});

test("an empty scan names each missing app once and offers no access switch", async () => {
  window.nova.call.mockResolvedValue([{ source: "claude", label: "Claude Code", found: false, servers: [] }]);
  await act(async () => root.render(<ImportServers close={() => {}} imported={vi.fn()} />));
  expect(host.textContent).toContain("No config file");
  expect(host.textContent.match(/Claude Code/g)).toHaveLength(1);
  expect(host.querySelector("input[type=checkbox]")).toBeNull();
  expect(button("Import").disabled).toBe(true);
});

test("a server listed twice goes once, and the copy left out asks for nothing", async () => {
  const scan = [{ source: "claude", label: "Claude Code", found: true, servers: [
    { name: "notes", kind: "stdio", program: "node", secrets: [], skip: null, digest: "d1" },
    { name: "notes", kind: "stdio", program: "node", secrets: [{ key: "TOKEN", place: "env", keep: "enter" }],
      skip: "Listed twice; the first one is used.", digest: "d2" },
  ] }];
  const sent = [];
  window.nova.call.mockImplementation(async (method, params) => {
    if (method === "connectors_import_scan") return scan;
    if (method === "connectors_import") {
      sent.push(params);
      return { added: [{ name: "notes" }], skipped: [] };
    }
    return null;
  });
  const errors = vi.spyOn(console, "error").mockImplementation(() => {});
  const imported = vi.fn();
  await act(async () => root.render(<ImportServers close={() => {}} imported={imported} />));
  expect(button("Import 1")).toBeTruthy();
  await act(async () => host.querySelector("form").dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })));
  expect(host.textContent).not.toContain("Enter TOKEN");
  expect(sent).toEqual([{ source: "claude", names: ["notes"], digests: { notes: "d1" }, values: {}, agents: ["agents"] }]);
  expect(imported).toHaveBeenCalledWith(["notes"]);
  expect(errors.mock.calls.flat().join(" ")).not.toContain("same key");
});

test("a plain HTTP 401 offers a header field and only HTTPS offers sign-in", async () => {
  window.nova.call.mockResolvedValue({ sign_in: true, tools: [] });
  await act(async () => root.render(<AddServer name="Docs" taken={[]} close={() => {}} added={() => {}} />));
  await act(async () => button("URL").click());
  const probe = async (url) => {
    await act(async () => typeInto(host.querySelector("input[name=url]"), url));
    await act(async () => button("Test connection").click());
  };
  await probe("https://docs.example.test/mcp");
  expect(host.textContent).toContain("choose Sign in");
  await probe("http://127.0.0.1:3000/mcp");
  expect(host.textContent).toContain("This server needs a header.");
  expect(host.textContent).not.toContain("Sign in");
  const field = host.querySelector('[aria-label="Header name"]');
  expect(field).toBeTruthy();
  await act(async () => typeInto(field, "Authorization"));
  await act(async () => button("Test connection").click());
  expect(host.querySelectorAll('[aria-label="Header name"]')).toHaveLength(1);
});

test("a changed destination needs a fresh selection and fresh credentials", async () => {
  const sent = [];
  const scan = (digest) => [{ source: "claude", label: "Claude Code", found: true, servers: [
    { name: "docs", kind: "http", host: "https://" + digest + ".example.test", digest,
      secrets: ["TOKEN", "KEY"].map((key) => ({ key, place: "header", keep: "enter" })) },
  ] }];
  window.nova.call.mockImplementation(async (method, params) => {
    if (method === "connectors_import_scan") return scan(sent.length ? "new" : "old");
    sent.push(params);
    return { added: [], skipped: [{ name: "docs", reason: "It changed since you looked. Look again before you import it." }] };
  });
  await act(async () => root.render(<ImportServers close={() => {}} imported={() => {}} />));
  const fields = () => [...host.querySelectorAll("input[type=password]")];
  const fill = async (value) => {
    for (const input of fields()) await act(async () => typeInto(input, value));
  };
  await fill("first");
  await act(async () => button("Import 1").click());
  expect(host.textContent).toContain("https://new.example.test");
  expect(host.textContent).toContain("This server changed since you looked. Review it again.");
  expect(fields().map((f) => f.value)).toEqual(["", ""]);
  const pick = host.querySelector(".connFound input[type=checkbox]");
  expect(pick.checked).toBe(false);
  await act(async () => pick.click());
  await act(async () => button("Import 1").click());
  expect(sent).toHaveLength(1);
  await fill("second");
  await act(async () => button("Import 1").click());
  expect(sent[1].digests).toEqual({ docs: "new" });
  expect(sent[1].values).toEqual({ docs: { TOKEN: "second", KEY: "second" } });
});

test("a header save carries the launch revision and instance shown when the sheet opened", async () => {
  const c = { id: "c-docs", name: "Docs", host: "http://localhost", launch_rev: "rev-1", instance: "original" };
  const render = (row) => root.render(<SetHeaders c={row} saved={() => {}} close={() => {}} />);
  window.nova.call.mockResolvedValue({});
  await act(async () => render(c));
  await act(async () => typeInto(host.querySelector('[aria-label="Header name"]'), "X-Key"));
  await act(async () => typeInto(host.querySelector('[aria-label="Header value"]'), "entered"));
  await act(async () => render({ ...c, launch_rev: "rev-2", instance: "replacement" }));
  await act(async () => button("Save headers").click());
  expect(window.nova.call).toHaveBeenCalledWith("connector_headers", {
    id: c.id, launch_rev: c.launch_rev, instance: c.instance, secrets: [{ key: "X-Key", place: "header", value: "entered" }],
  });
});

test("Show command asks for the whole line only when pressed, and shows it", async () => {
  const scan = [{ source: "claude", label: "Claude Code", found: true, servers: [
    { name: "pg", kind: "stdio", program: "npx", secrets: [], skip: null, digest: "d1" },
  ] }];
  const asked = [];
  window.nova.call.mockImplementation(async (method, params) => {
    if (method === "connectors_import_scan") return scan;
    if (method === "connectors_import_show") {
      asked.push(params);
      return { command: "npx", args: ["-y", "pg-mcp", "--dsn", "host=h password=planted-pass"] };
    }
    return null;
  });
  await act(async () => root.render(<ImportServers close={() => {}} imported={() => {}} />));
  expect(host.textContent).toContain("npx");
  expect(host.textContent).not.toContain("pg-mcp");
  expect(asked).toEqual([]);
  await act(async () => button("Show command").click());
  expect(asked).toEqual([{ source: "claude", name: "pg", digest: "d1" }]);
  expect(host.textContent).toContain("npx -y pg-mcp --dsn host=h password=planted-pass");
  // Hide puts it away again: the line leaves the page, and Show command asks again.
  await act(async () => button("Hide").click());
  expect(host.textContent).not.toContain("planted-pass");
  await act(async () => button("Show command").click());
  expect(asked).toHaveLength(2);
});
