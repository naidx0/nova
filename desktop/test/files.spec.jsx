// @vitest-environment jsdom
import React, { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeEach, expect, onTestFinished, test, vi } from "vitest";

vi.hoisted(() => { window.nova = { call: vi.fn(), listen: () => () => {} }; window.matchMedia = () => ({ matches: false }); });
vi.mock("../src/editor", () => ({ default: () => null }));
vi.mock("../src/file_preview", async (original) => ({ ...(await original()), default: () => null }));
vi.mock("../src/terminal", () => ({ default: () => <div>Shell</div>, colors: () => ({}), termOptions: () => ({}) }));
vi.mock("@xterm/xterm", () => ({ Terminal: class {
  options = {};
  loadAddon() {}
  open() {}
  dispose() {}
  write() {}
} }));
vi.mock("@xterm/addon-fit", () => ({ FitAddon: class {} }));
const { TerminalTool } = await import("../src/action_runs");
const { notice } = await import("../src/message_base");
const { ActionsButton, askSetup, runs } = await import("../src/actions");
const { Browser, Files } = await import("../src/workbench");

let files, host, root, scrolled;
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  files = ["README.md", "results/sweep.md", "src/app.ts"];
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

const show = (name, thread = "1", request = undefined) => act(async () => {
  root.render(<Files scope={{ thread }} prefs={{ theme: "light" }} rev={0} changes={[]} name={name} request={request} select={() => {}} hidden={false} />);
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

test("a file a link opens shows even when the filter hides it or the list runs past its first 300 rows", async () => {
  await show(undefined);
  const find = host.querySelector('input[aria-label="Find a file"]');
  const type = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
  await act(async () => {
    type.call(find, "app");
    find.dispatchEvent(new Event("input", { bubbles: true }));
  });
  expect(row("results/sweep.md")).toBeNull();
  await show("results/sweep.md");
  expect(find.value).toBe("");
  expect(row("results/sweep.md").getAttribute("aria-current")).toBe("true");

  root.unmount();
  root = createRoot(host);
  files = ["README.md", ...Array.from({ length: 400 }, (_, i) => `big/f${String(i).padStart(3, "0")}.md`)];
  scrolled = [];
  await show("big/f350.md", "2");
  expect(row("big/f350.md").getAttribute("aria-current")).toBe("true");
  expect(scrolled).toContain("big/f350.md");
  expect(host.textContent).toContain("Show more");
});

// Each click on a link opens a new panel, even for the file already open, and Files shows that file again: a folder the
// person folded since opens, and its row comes into view. Drawn again for the same panel (a tab switch) it keeps
// the person's fold.
test("clicking the link of the file already open shows it again", async () => {
  const first = {};
  await show("results/sweep.md", "1", first);
  await act(async () => folder("results").click());
  expect(row("results/sweep.md")).toBeNull();
  await show("results/sweep.md", "1", first);
  expect(row("results/sweep.md")).toBeNull();

  scrolled.length = 0;
  await show("results/sweep.md", "1", {});
  expect(folder("results").getAttribute("aria-expanded")).toBe("true");
  expect(row("results/sweep.md").getAttribute("aria-current")).toBe("true");
  expect(scrolled).toContain("results/sweep.md");
});

test("a copy shows only the owner's folder as text and drops it offline", async () => {
  const { Host } = await import("../src/message_base");
  const path = String.raw`D:\Studio\worktrees\app`;
  const render = (online) => act(async () => {
    root.render(<Host.Provider value={{ thread: "77", online, folder: path }}>
      <Files scope={{ thread: "77" }} prefs={{ theme: "light" }} rev={0} changes={[]} select={() => {}} hidden={false} />
    </Host.Provider>);
  });
  await render(true);
  expect(host.textContent).toContain(path);
  expect(host.querySelector("svg")).toBeTruthy();
  expect(host.querySelector("button, a")).toBeNull();
  await render(false);
  expect(host.textContent).not.toContain(path);
  expect(host.textContent).toContain("Folder unavailable");
  expect(window.nova.call).not.toHaveBeenCalled();
});

test("Files shows only the current owner's dev action count and never guesses zero", async () => {
  const { FileRefresh, Host } = await import("../src/message_base");
  const { useOwnerFolder } = await import("../src/connect");
  const stale = Promise.withResolvers();
  const counts = [1, stale.promise, 0, null, 2];
  window.nova.call.mockImplementation(async op => op === "owner_folder" ? "/app" : counts.shift());
  function Copy({ machine, online }) {
    const folder = useOwnerFolder("77", machine, online);
    return <Host.Provider value={{ thread: "77", online, folder, owner: machine.key }}>
      <Files scope={{ thread: "77" }} prefs={{ theme: "light" }} rev={0} changes={[]} select={() => {}} hidden={false} />
    </Host.Provider>;
  }
  let machine;
  const show = async (owner, rev, online = true) => {
    const render = () => act(async () => root.render(<FileRefresh.Provider value={rev}>
      <Copy machine={machine} online={online} />
    </FileRefresh.Provider>));
    // Refresh advances the file revision before Connect returns a new machine and rechecks its folder.
    if (machine && machine.key === owner && online) await render();
    machine = { key: owner };
    await render();
  };
  await show("studio", 1);
  expect(host.textContent).toContain("1 dev action running");
  expect(window.nova.call).toHaveBeenCalledWith("owner_dev_actions", { thread: "77", machine_key: "studio", folder: "/app" });
  await show("studio", 2);
  expect(host.textContent).not.toContain("1 dev action running");
  await show("desk", 3);
  await act(async () => stale.resolve(9));
  expect(host.textContent).toContain("No dev actions running");
  await show("desk", 4);
  expect(host.textContent).toContain("Dev actions unavailable");
  await show("desk", 5);
  expect(host.textContent).toContain("2 dev actions running");
  await show("desk", 6, false);
  expect(host.textContent).not.toContain("dev action");
  expect(window.nova.call.mock.calls.filter(([op]) => op === "owner_dev_actions")).toHaveLength(5);
  expect(window.nova.call.mock.calls.filter(([op]) => op === "owner_folder")).toHaveLength(5);
  expect(window.nova.call).toHaveBeenCalledTimes(10);
});

test("only the open copy asks and a late answer cannot cross an unlink or a switch", async () => {
  const { useOwnerFolder } = await import("../src/connect");
  const replies = [];
  window.nova.call.mockImplementation(() => new Promise(resolve => replies.push(resolve)));
  const studio = { key: "studio" };
  function Label({ thread, owner }) {
    return useOwnerFolder(thread, owner, true) || "unavailable";
  }
  const open = (thread, owner) => act(async () => root.render(<Label {...{ thread, owner }} />));
  await open("7", undefined);
  expect(replies).toHaveLength(0);
  await open("7", studio);
  await open("7", studio);
  expect(window.nova.call.mock.calls).toEqual([["owner_folder", { thread: "7", machine_key: "studio" }]]);
  await open("8", studio);
  await act(async () => replies[0]("/wrong"));
  expect(host.textContent).toBe("unavailable");
  await act(async () => replies[1]("/work/app"));
  expect(host.textContent).toBe("/work/app");
  await open("8", undefined);
  expect(host.textContent).toBe("unavailable");
  await open("8", { ...studio });
  expect(host.textContent).toBe("unavailable");
  await act(async () => replies[2]("/work/new"));
  expect(host.textContent).toBe("/work/new");
});

test("a quiet copy loses its folder when admission refreshes stop, even with a late reply", async () => {
  const { useOwnerFolder } = await import("../src/connect");
  const { Host } = await import("../src/message_base");
  const studio = { key: "studio" };
  function Copy({ owner }) {
    const folder = useOwnerFolder("77", owner, true);
    return <Host.Provider value={{ thread: "77", online: true, folder }}>
      <span>{folder}</span>
      <Files scope={{ thread: "77" }} prefs={{ theme: "light" }} rev={0} changes={[]} select={() => {}} hidden={false} />
    </Host.Provider>;
  }
  const refresh = owner => act(async () => root.render(<Copy owner={owner} />));
  const expire = () => act(async () => vi.advanceTimersByTimeAsync(60_000));
  vi.useFakeTimers();
  try {
    window.nova.call.mockResolvedValue("/work/app");
    await refresh(studio);
    expect(host.textContent.match(/\/work\/app/g)).toHaveLength(2);
    await expire();
    expect(host.textContent).not.toContain("/work/app");
    expect(host.textContent).toContain("Folder unavailable");
    let finish;
    window.nova.call.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    await refresh({ ...studio });
    await expire();
    await act(async () => finish("/stale"));
    expect(host.textContent).not.toContain("/stale");
    await refresh({ ...studio });
    expect(host.textContent.match(/\/work\/app/g)).toHaveLength(2);
    expect(window.nova.call).toHaveBeenCalledTimes(3);
  } finally {
    vi.useRealTimers();
  }
});

test("returning to Files after Expand opens another PDF shows the first document again", async () => {
  const { default: FilePreview } = await vi.importActual("../src/file_preview");
  const bridge = window.nova;
  onTestFinished(() => { window.nova = bridge; });
  // The host keeps only the last private file it wrote.
  const written = [];
  const previewDocument = async (_, name) => `file:///doc-${written.push(name)}/${name}`;
  const preview = vi.fn();
  window.nova = { ...bridge, previewDocument, preview };
  vi.stubGlobal("ResizeObserver", class {
    constructor(sync) { this.observe = sync; }
    disconnect() {}
  });
  const render = (expanded) => act(async () => root.render(<>
    <FilePreview path="first.pdf" scope={{}} text="%PDF-first" hidden={expanded} />
    {expanded && <FilePreview path="second.pdf" scope={{}} text="%PDF-second" hidden={false} />}
  </>));
  const shown = () => preview.mock.lastCall[0]?.doc;
  await render(false);
  expect(shown()).toBe("file:///doc-1/first.pdf");
  await render(true);
  expect(shown()).toBe("file:///doc-2/second.pdf");
  await render(true);
  expect(written).toEqual(["first.pdf", "second.pdf"]);
  await render(false);
  expect(shown()).toBe("file:///doc-3/first.pdf");
});

test("a failed passkey handoff lets the person retry the original page and ignores late failures", async ({ onTestFinished }) => {
  const listeners = new Set();
  const openExternal = vi.fn().mockResolvedValue(undefined);
  const bridge = window.nova;
  onTestFinished(() => { window.nova = bridge; });
  window.nova = {
    ...bridge, openExternal, preview: vi.fn(),
    listen: (f) => { listeners.add(f); return () => listeners.delete(f); },
  };
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  const from = "https://studio.test/project";
  const signin = (url = "https://github.com/login") => act(async () => {
    for (const send of listeners) send({ topic: "preview.signin", from, url });
  });
  const click = () => act(async () => host.querySelector(".previewNote button").click());
  const error = () => host.querySelector('.previewNote [role="alert"]');
  await act(async () => root.render(<Browser start={from} hidden={false} />));
  await signin();
  const viewport = host.querySelector(".viewport");
  openExternal.mockRejectedValueOnce(Error("private host detail"));
  await click();
  expect(openExternal.mock.calls).toEqual([[from]]);
  expect(error()?.textContent).toMatch(/browser.*try again/i);
  expect(host.textContent).not.toContain("private host detail");
  expect(host.querySelector(".viewport")).toBe(viewport);
  await click();
  expect(openExternal.mock.calls).toEqual([[from], [from]]);
  expect(error()).toBeNull();

  const older = Promise.withResolvers();
  openExternal.mockReturnValueOnce(older.promise);
  await click();
  await click();
  expect(openExternal).toHaveBeenCalledTimes(4);
  await act(async () => older.reject(Error("late")));
  expect(error()).toBeNull();

  const previous = Promise.withResolvers();
  openExternal.mockReturnValueOnce(previous.promise);
  await click();
  await signin("https://appleid.apple.com/");
  await act(async () => previous.reject(Error("previous page")));
  expect(error()).toBeNull();
  openExternal.mockRejectedValueOnce(Error("failed"));
  await click();
  expect(error()).toBeTruthy();
  await signin("");
  expect(host.querySelector(".previewNote")).toBeNull();

  // A link can fail before it commits. The host sends only preview.failed in that case.
  await signin();
  const pending = Promise.withResolvers();
  openExternal.mockReturnValueOnce(pending.promise);
  await click();
  await act(async () => {
    for (const send of listeners) send({ topic: "preview.failed", url: "https://next.test/", description: "Offline" });
  });
  await act(async () => pending.reject(Error("old handoff")));
  expect(host.querySelector(".previewFailed")?.textContent).toContain("next.test");
  expect(host.querySelector(".previewNote")).toBeNull();
});

const projectActions = (name) => ({
  folder: "/" + name, primary: name, runs: [],
  actions: [{ name, command: name, kind: "dev", trusted: true }],
});
const showActions = (thread, open = vi.fn()) => act(async () => {
  root.render(<ActionsButton scope={{ thread }} open={open} mac={false} />);
});
const shortcut = () => act(async () => {
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "B", ctrlKey: true, shiftKey: true }));
});

test.each(["resolve", "reject"])("a late Actions list cannot replace or erase the current shortcut (%s)", async (finish) => {
  const old = Promise.withResolvers();
  const run = vi.fn(async () => ({ approve: projectActions("Build").actions[0] }));
  window.nova.call.mockImplementation((method, args) => method === "actions.run" ? run(args)
    : args.thread === "1" ? old.promise : Promise.resolve(projectActions("Build")));
  await showActions("1");
  await showActions("2");
  expect(host.querySelector(".actionsButton")).toBeTruthy();
  await act(async () => old[finish](finish === "resolve" ? projectActions("Test") : Error("Offline")));
  await shortcut();
  expect(run.mock.calls).toEqual([[{ thread: "2", name: "Build" }]]);
  expect(host.querySelector(".actionApprove")).toBeTruthy();
  await showActions("3");
  expect(host.querySelector(".actionApprove")).toBeNull();
});

test.each(["stay", "switch"])("worktree setup asks only in the chat where Open was clicked (%s)", async (visit) => {
  const pending = Promise.withResolvers();
  const raised = vi.spyOn(notice, "needsYou").mockImplementation(() => {});
  onTestFinished(() => raised.mockRestore());
  window.nova.call.mockImplementation(async (method, args) =>
    args.thread === "1" ? pending.promise : projectActions("Build"));
  await showActions("4");
  askSetup({ thread: "1", folder: "/worktree", name: "Prepare", command: "npm install" });
  await showActions("2");
  const open = raised.mock.calls[0][2];
  open();
  expect(window.nova.call).toHaveBeenLastCalledWith("actions.list", { thread: "1" });
  if (visit === "switch") await showActions("3");
  await act(async () => pending.resolve({
    folder: "/worktree", runs: [],
    actions: [{ name: "Prepare", command: "npm ci", kind: "setup", trusted: true }],
  }));
  expect(window.nova.call.mock.calls.every(([method]) => method === "actions.list")).toBe(true);
  if (visit === "switch") expect(host.querySelector(".actionApprove")).toBeNull();
  else expect(host.querySelector(".actionCommand")?.textContent).toBe("npm ci");
});

test.each(["approval", "run"])("an old action's late %s cannot open over a different thread", async (reply) => {
  onTestFinished(() => {
    runs.delete(17);
    localStorage.removeItem("actions.last:/Test");
  });
  const pending = Promise.withResolvers();
  const open = vi.fn();
  window.nova.call.mockImplementation((method) => method === "actions.run" ? pending.promise : Promise.resolve(projectActions("Test")));
  await showActions("1", open);
  await shortcut();
  expect(window.nova.call).toHaveBeenCalledWith("actions.run", { thread: "1", name: "Test" });
  await showActions("2", open);
  await act(async () => pending.resolve(reply === "approval"
    ? { approve: projectActions("Test").actions[0] }
    : { id: 17, folder: "/Test", name: "Test", state: "succeeded" }));
  expect(host.querySelector(".actionApprove")).toBeNull();
  expect(open).not.toHaveBeenCalled();
});

test("Run again is available only in the folder that owns the selected action", async () => {
  vi.stubGlobal("ResizeObserver", class { observe() {} disconnect() {} });
  const next = Promise.withResolvers();
  const back = Promise.withResolvers();
  let first = true;
  const project = folder => ({ ...projectActions("Build"), folder,
    runs: [{ id: folder === "/a" ? 31 : 32, name: "Build", command: "build " + folder, folder, state: "succeeded" }] });
  const rerun = Promise.withResolvers();
  const open = vi.fn();
  onTestFinished(() => {
    for (const id of [31, 32, 33]) runs.delete(id);
    localStorage.removeItem("actions.last:/b");
  });
  window.nova.call.mockImplementation(async (method, args) => {
    if (method === "actions.run") return rerun.promise;
    if (method === "actions.output") return { data: "", end: 0 };
    if (method === "actions.list") {
      if (args.project === "/b") return next.promise;
      if (first) return project("/a");
      return back.promise;
    }
    throw Error(method);
  });
  const terminal = project => act(async () => {
    root.render(<TerminalTool scope={{ project }} run={31} theme="light" open={open} />);
  });
  await terminal("/a");
  expect(host.querySelector(".runHead")?.textContent).toContain("build /a");
  await terminal("/b");
  expect(host.textContent).not.toContain("Run again");
  first = false;
  await terminal("/a");
  expect(host.textContent).not.toContain("Run again");
  await act(async () => back.reject(Error("Project no longer available")));
  expect(host.textContent).not.toContain("Run again");
  await terminal("/b");
  await act(async () => next.resolve(project("/b")));
  expect(host.textContent).not.toContain("Run again");
  expect(host.querySelector(".shellPane").hidden).toBe(false);
  await act(async () => host.querySelector('button[title^="build /b"]').click());
  expect(host.querySelector(".runHead").textContent).toContain("build /b");
  expect(host.textContent).toContain("Run again");
  // Imported chats can open Terminal without a header Actions button.
  await act(async () => host.querySelector(".runHead button").click());
  expect(window.nova.call).toHaveBeenCalledWith("actions.run", { project: "/b", name: "Build" });
  await terminal("/a");
  await act(async () => rerun.resolve({ ...project("/b").runs[0], id: 33 }));
  expect(runs.get(33).folder).toBe("/b");
  expect(open).not.toHaveBeenCalled();

  // A new run in the same Terminal retries a lookup that previously failed.
  const recovered = { ...project("/a").runs[0], id: 34 };
  onTestFinished(() => runs.delete(34));
  runs.set(34, recovered);
  first = true;
  await act(async () => root.render(<TerminalTool scope={{ project: "/a" }} run={34} theme="light" open={open} />));
  expect(host.querySelector(".runHead")?.textContent).toContain("build /a");
});

test("a failed thread watch retries, follows the owner back and cancels stale retries", async () => {
  const { WatchThreads } = await import("../src/workbench");
  const { queries } = await import("../src/api");
  const refresh = vi.spyOn(queries, "refresh");
  vi.useFakeTimers();
  onTestFinished(() => { refresh.mockRestore(); vi.useRealTimers(); });
  const calls = [];
  window.nova.call.mockImplementation(async (method, { threads }) => {
    expect(method).toBe("watch_threads");
    calls.push(threads);
    if (calls.length === 1) throw Error("bridge restarting");
    return calls.length !== 4;
  });
  const showWatch = (thread, online, retry = 0) => act(async () => {
    root.render(<WatchThreads thread={thread} side="8" online={online} retry={retry} />);
  });
  await showWatch("7", false);
  await vi.advanceTimersByTimeAsync(3000);
  expect(calls).toEqual([["7", "8"], ["7", "8"]]);
  refresh.mockClear();
  await showWatch("7", true);
  expect(calls).toHaveLength(3);
  for (const id of ["7", "8"]) expect(refresh).toHaveBeenCalledWith(expect.arrayContaining(["detail"]), id);
  await showWatch("7", true, 1);
  expect(calls).toHaveLength(4);
  await showWatch("9", true, 1);
  await vi.advanceTimersByTimeAsync(6000);
  expect(calls.slice(4)).toEqual([["9", "8"]]);
});

test("a linked HTML page reads from its thread for the sandboxed browser", async () => {
  window.nova.call.mockImplementation(async method => {
    if (method === "files") return ["page.html"];
    throw Error("Host computer offline");
  });
  await show("page.html", "23", { page: true });
  expect(window.nova.call).toHaveBeenCalledWith("thread_file", { thread: "23", path: "page.html" });
});
