import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";

// Pages import a stylesheet and logo files, which only the bundler reads: here each is an empty module.
register(
  "data:text/javascript," +
    encodeURIComponent(
      'import { readFileSync } from "node:fs"; import { fileURLToPath } from "node:url";' +
        'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; if (url.endsWith("?raw")) { const text = readFileSync(fileURLToPath(url.slice(0, -4)), "utf8"); return { format: "module", source: "export default " + JSON.stringify(text), shortCircuit: true }; } return next(url, context); }',
    ),
);
// Every call the window makes goes to `answer`, which each test sets: the host's side of the session.
type Call = { method: string; params: any };
const calls: Call[] = [];
let answer: (method: string, params: any) => Promise<unknown> = async () => null;
const g = globalThis as any;
g.window = g;
g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
g.nova = {
  call: (method: string, params: any) => {
    calls.push({ method, params });
    return answer(method, params);
  },
  listen: () => () => {},
  folder: async () => undefined,
  preview: async () => {},
};

const { via } = await import("../src/api");
const { Offline, SharedPreview } = await import("../src/workbench");
const { watchPreview, watchTerminal } = await import("../src/session_bench");
const { Manage } = await import("../src/session");
const source = (rel: string) => readFileSync(new URL("../" + rel, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const settle = () => new Promise((r) => setTimeout(r, 20));
const local = ["files", "changes", "read", "terminal.open", "terminal.write", "preview.run", "preview.detect"];

test("a guest's workbench reads Files, Changes and a file through the session, a host's from its own folder", () => {
  const guest = { thread: "7", session: true };
  assert.equal(via("files", guest), "session.files.list");
  assert.equal(via("changes", guest), "session.changes");
  assert.equal(via("read", guest), "session.files.read");
  const host = { thread: "7", project: "/work/sample" };
  assert.deepEqual([via("files", host), via("changes", host), via("read", host)], ["files", "changes", "read"]);
  // The guest's scope carries no folder of this computer, and the lists the window keeps go the same way.
  // Copies have no local project either. Guests still list files through their session.
  const app = source("src/main.tsx");
  // New chats use the displayed checkout. Existing hosts keep their project and guests still have none.
  assert.ok(app.includes('const activeProject = newThread ? localPath : project || home.projects[0]?.path;'));
  assert.ok(app.includes('project: guest || copied ? undefined : activeProject, session: guest || undefined'));
  assert.ok(app.includes('via("changes", scope)') && app.includes('via("files", scope)'));
  const bench = source("src/workbench.tsx");
  assert.ok(bench.includes('host.thread === scope.thread && !scope.session'));
  assert.ok(bench.includes('useQuery<string[]>(copy ? "" : via("files", scope), scope, rev)'));
  assert.ok(source("src/editor.tsx").includes('useQuery(via("read", scope)'));
});

test("a guest's file opens read only, with no save", () => {
  const bench = source("src/workbench.tsx");
  assert.ok(bench.includes("editable={!scope.session}"));
  const editor = source("src/editor.tsx");
  assert.ok(editor.includes("const elsewhere = !!useContext(Host) || !!scope.session;"));
  assert.ok(editor.includes("const editable = asked && !elsewhere;"));
});

test("a guest watches the host's terminal and never sends it a keystroke", async () => {
  calls.length = 0;
  const reads = [
    { handle: "h1", data: "npm test\n", cursor: 9, open: true, reset: false },
    { data: "ok\n", cursor: 12, open: false, reset: false },
  ];
  answer = async (method) => (method === "session.terminal.close" ? true : reads.shift());
  const shown: string[] = [];
  let ended = "";
  const stop = watchTerminal("7", (text) => shown.push(text), (why) => (ended = why));
  for (let i = 0; i < 100 && !ended; i++) await settle();
  assert.deepEqual(shown, ["npm test\n", "ok\n"]);
  assert.equal(ended, "The host's terminal ended");
  assert.deepEqual(calls[1], { method: "session.terminal.read", params: { thread: "7", handle: "h1", cursor: 9 } });
  stop();
  assert.deepEqual(calls.at(-1), { method: "session.terminal.close", params: { thread: "7", handle: "h1" } });
  assert.ok(calls.every((c) => c.method.startsWith("session.terminal.")), JSON.stringify(calls));
  // The watching terminal takes no input and opens no shell here.
  const console = source("src/terminal.tsx");
  assert.ok(console.includes("disableStdin: watching"));
  const watching = console.slice(console.indexOf("if (watching) {"), console.indexOf("const input = term.onData"));
  assert.ok(watching.includes("watchTerminal(") && !watching.includes("openTerminal") && !watching.includes("onData"));
});

test("only the host's shared preview opens for a guest, as pictures it sends", async () => {
  calls.length = 0;
  const frame = { handle: "p1", url: "http://localhost:5173/", title: "Sample", image: { mime: "image/jpeg", data: "AAAA" } };
  answer = async (method) => (method === "session.preview.close" ? true : frame);
  const frames: unknown[] = [];
  const stop = watchPreview("7", (f) => frames.push(f), () => {});
  for (let i = 0; i < 100 && !frames.length; i++) await settle();
  stop();
  await settle();
  assert.deepEqual(frames, [frame]);
  assert.deepEqual(calls.map((c) => c.method), ["session.preview.open", "session.preview.close"]);
  // The guest names no address: the host decides which page is shared.
  assert.deepEqual(calls[0].params, { thread: "7" });
  const bench = source("src/workbench.tsx");
  assert.ok(bench.includes("scope.session\n          ? <SharedPreview thread={scope.thread}"));
  assert.match(renderToStaticMarkup(<SharedPreview thread="7" hidden />), /Opening the host&#x27;s preview/);
});

test("with the host gone a guest sees a calm offline state and nothing of this computer", async () => {
  calls.length = 0;
  answer = async () => {
    throw new Error("Host offline");
  };
  let ended = "";
  const stop = watchTerminal("7", () => {}, (why) => (ended = why));
  for (let i = 0; i < 100 && !ended; i++) await settle();
  stop();
  assert.equal(ended, "Host offline");
  const off = renderToStaticMarkup(<Offline error="Host offline" />);
  assert.match(off, /Host offline/);
  assert.match(off, /come back when the host reconnects/);
  const ended_ = renderToStaticMarkup(<Offline error="This shared thread is unavailable." />);
  assert.match(ended_, /Session ended/);
  assert.match(renderToStaticMarkup(<Offline error="Select a project first" />), /<p>Select a project first<\/p>/);
  assert.ok(!calls.some((c) => local.includes(c.method)), JSON.stringify(calls));
  // Files and Changes show the same state in place of a list.
  const bench = source("src/workbench.tsx");
  assert.ok(bench.includes("{error ? <Offline error={error} /> : !data ? <small>Reading files…</small>"));
  assert.ok(bench.includes("{error ? <Offline error={error} /> : !rows.length && <p>No changes</p>}"));
});

test("the host sees what guests can read and shares the terminal and preview only by choice", () => {
  const html = renderToStaticMarkup(<Manage thread="7" close={() => {}} revision={0} />);
  assert.match(html, /Guests can browse this thread&#x27;s files and uncommitted changes, read only/);
  for (const words of ["Let guests watch this thread&#x27;s terminal output", "Let guests see this thread&#x27;s preview"])
    assert.match(html, new RegExp('<input type="checkbox" disabled=""/>' + words));
  assert.doesNotMatch(html, /checked=""/);
  assert.ok(source("src/session.tsx").includes('rpc("session.workspace.set", { thread, [what]: e.target.checked })'));
});

test("the host's preview names the thread its Browser tab shows, so a guest sees only its own thread's page", () => {
  assert.ok(source("src/workbench.tsx").includes("thread: scope?.thread,"));
  const host = source("main.cjs");
  assert.ok(host.includes("thread: url ? paneThread : null,"));
  assert.ok(host.includes("paneThread = html == null && spec.thread ? String(spec.thread) : null;"));
});
