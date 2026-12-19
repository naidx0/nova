import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire, register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";

// Pages import a stylesheet and logo files, which only the bundler reads: here each is an empty module.
register(
  "data:text/javascript," +
    encodeURIComponent(
      'import { readFileSync } from "node:fs"; import { fileURLToPath } from "node:url";' +
        'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; if (url.endsWith("?raw")) { const text = readFileSync(fileURLToPath(url.slice(0, -4)), "utf8"); return { format: "module", source: "export default " + JSON.stringify(text), shortCircuit: true }; } return next(url, context); }',
    ),
);
// Every call the window makes goes to `answer`, which each test sets: the engine's side of the bridge.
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

const message = await import("../src/message");
const app = await import("../src/main");
const { BlockView } = await import("../src/blocks");
const { default: Editor } = await import("../src/editor");
const { artifact } = createRequire(import.meta.url)("../preview.cjs");
const { Host, Log } = message;
const { default: HostPicture, HOST_OFFLINE, hostPicture, openArtifact, useHostPicture } = await import("../src/turn_files");
const PNG = "iVBORw0KGgo=";
const online = { thread: "7", online: true };
const offline = { thread: "7", online: false };
const source = (rel: string) => readFileSync(new URL("../" + rel, import.meta.url), "utf8").replace(/\r\n/g, "\n");

test("a picture a step of another computer's thread read never loads from this computer's disk", () => {
  const rows = ["Read  shots/home.png"];
  // A thread this computer runs shows the picture from its own folder.
  const here = renderToStaticMarkup(<Log rows={rows} root="/Users/sam/app" />);
  assert.match(here, /src="file:\/\/\/Users\/sam\/app\/shots\/home\.png"/);
  // One another computer runs never names a file here, even with a folder of the same path on this computer.
  const there = renderToStaticMarkup(
    <Host.Provider value={online}>
      <Log rows={rows} root="/Users/sam/app" />
    </Host.Provider>,
  );
  assert.doesNotMatch(there, /file:/);
  // With that computer off, the picture's place says so.
  const off = renderToStaticMarkup(
    <Host.Provider value={offline}>
      <Log rows={rows} root="/Users/sam/app" />
    </Host.Provider>,
  );
  assert.doesNotMatch(off, /file:/);
  assert.equal(
    renderToStaticMarkup(<HostPicture host={offline} path="shots/home.png" />),
    '<p class="stepMissing" role="status">Host computer offline</p>',
  );
});

test("a remote picture comes from the thread's own computer and only a real picture type is drawn", async () => {
  calls.length = 0;
  answer = async () => ({ mime: "image/png", data: PNG });
  assert.deepEqual(await hostPicture("7", "shots/home.png"), { src: "data:image/png;base64," + PNG });
  assert.deepEqual(calls, [{ method: "thread_file", params: { thread: "7", path: "shots/home.png" } }]);
  // A page or any other type the host might send is never drawn as a picture.
  for (const mime of ["text/html", "image/svg+xml", "application/octet-stream"]) {
    answer = async () => ({ mime, data: PNG });
    assert.deepEqual(await hostPicture("7", "a.png"), { error: "Not a picture" }, mime);
  }
  // The host's own refusal (outside the thread's folder, too large, not the picture its name says) is shown as said.
  answer = async () => {
    throw new Error("That file is outside the thread's folder.");
  };
  assert.deepEqual(await hostPicture("7", "../secret.png"), { error: "That file is outside the thread's folder." });
});

test("with the host off, a picture is not asked for and says so at once", () => {
  calls.length = 0;
  let seen: unknown;
  function Probe() {
    seen = useHostPicture(offline, "shots/home.png");
    return null;
  }
  renderToStaticMarkup(<Probe />);
  assert.deepEqual(seen, { error: HOST_OFFLINE });
  assert.equal(calls.length, 0);
});

test("a page of blocks shows its pictures from the computer of the thread it came from, whatever thread is open now", () => {
  const doc = { blocks: [{ kind: "image", data: { path: "shots/home.png", caption: "Home" } }] };
  const page = (open: typeof online | null, thread?: string) =>
    renderToStaticMarkup(
      <Host.Provider value={open}>
        <BlockView page={doc} project="/Users/sam/app" thread={thread} />
      </Host.Provider>,
    );
  // From another computer's thread, open while that computer is off: its picture's place says so.
  assert.match(page(offline, "7"), /Host computer offline/);
  assert.doesNotMatch(page(offline, "7"), /file:|Loading image/);
  // Left open after switching to a thread of yet another computer that is off: that one's state is not this page's.
  assert.doesNotMatch(page({ thread: "9", online: false }, "7"), /Host computer offline/);
  // From this computer's own thread, left open on another computer's thread: still read here, never from there.
  assert.doesNotMatch(page(offline), /Host computer offline/);
  assert.match(page(offline), /Loading image/);
});

test("an artifact of another computer's thread opens bound to that thread", async () => {
  const opened: any[] = [];
  const doc = JSON.stringify({ blocks: [] });
  await openArtifact({ id: 5, turn_id: 3, title: "Notes", path: "notes.json", kind: "blocks", thread: "7" } as any, Promise.resolve(doc), (p) => opened.push(p));
  assert.deepEqual(opened, [{ tool: "Preview", name: "Notes", markdown: doc, source: doc, thread: "7" }]);
  assert.match(source("src/workbench.tsx"), /<BlockView page=\{page\} project=\{scope\.project\} thread=\{panel\.thread\} \/>/);
});

test("the missing picture's place wears theme tokens only", () => {
  const css = source("src/theme.css");
  const rule = ".steps .stepMissing {";
  const body = css.slice(css.indexOf(rule), css.indexOf("}", css.indexOf(rule)));
  assert.ok(body.length > rule.length, rule);
  assert.doesNotMatch(body, /#[0-9a-f]{3,8}\b|rgba?\(/i);
});

test("an HTML artifact of another computer's thread is asked of that computer and opens in the sandboxed preview", async () => {
  // The chip asks for the artifact with its thread when another computer runs it (none for this computer's own).
  assert.match(
    source("src/thread.tsx"),
    /m\.openArtifact\(a, call\("artifact", \{ id: a\.id, thread: a\.thread \}\), open\)/,
  );
  const page = "<h1>Report</h1>";
  const opened: any[] = [];
  const chip = { id: 41, turn_id: 3, title: "Report", path: "report.html", kind: "html" } as any;
  await openArtifact(chip, Promise.resolve(page), (p) => opened.push(p));
  assert.deepEqual(opened, [{ tool: "Browser", name: "Report", html: page, source: page }]);
  // The Browser draws it as every artifact: Nova's base comes first, the page's own markup is kept whole.
  const shown = artifact(page, false);
  assert.match(shown.html, /^<!doctype html><html><head><style data-nova-base>/);
  assert.ok(shown.html.includes(page));
});

test("an artifact whose computer is off opens a calm note, never a blank page or a local file", async () => {
  const opened: any[] = [];
  const chip = { id: 41, turn_id: 3, title: "Report", path: "report.html", kind: "html" } as any;
  await openArtifact(chip, Promise.reject(new Error(HOST_OFFLINE)), (p) => opened.push(p));
  assert.deepEqual(opened, [{ tool: "Preview", name: "Report", markdown: HOST_OFFLINE }]);
});

test("a remote thread's pictures are asked of its computer, and its files open with nothing to diff", () => {
  const main = source("src/main.tsx");
  // The host now carries display metadata while keeping detail's online state.
  assert.match(main, /const hostState = detail\.data\?\.host;/);
  assert.match(main, /const threadHost = useMemo[^]*?online: !!hostState\?\.online && hostState\.thread === thread, folder: ownerFolder/);
  assert.match(main, /<Host\.Provider value=\{threadHost\}>/);
  assert.match(source("src/editor.tsx"), /const compare = diff && data\?\.before != null;/);
});

test("a file of another computer's thread opens read-only: nothing here is saved in its place", () => {
  const prefs = { wrap: false, split: false, words: false, compact: false } as any;
  const file = (host: typeof online | null) =>
    renderToStaticMarkup(
      <Host.Provider value={host}>
        <Editor name="AGENTS.md" scope={{ thread: "7", project: "/Users/sam/app" }} prefs={prefs} diff={false} rev={0} editable>
          <span>AGENTS.md</span>
        </Editor>
      </Host.Provider>,
    );
  // This computer's own thread edits and saves its file.
  assert.match(file(null), /class="saveFile"/);
  // Another computer's keeps the file's bar, says why it cannot be edited here, and offers no Save, online or not.
  for (const host of [online, offline]) {
    const there = file(host);
    assert.doesNotMatch(there, /saveFile|Save \(Ctrl\+S\)/);
    assert.match(there, /<span>AGENTS\.md<\/span>/);
    assert.match(there, /Read only: this file is on the thread&#x27;s own computer/);
  }
  // A save names its thread, so the engine refuses one for another computer's thread whatever project is chosen.
  assert.match(source("src/editor.tsx"), /call\("rules_save", \{ \.\.\.scope, path: name, text \}\)/);
});
