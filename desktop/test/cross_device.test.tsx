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
await message.loadMarkdown();
const { artifact } = createRequire(import.meta.url)("../preview.cjs");
const { Host, Message, OfflineBanner, pastedPictures } = message;
const { HOST_OFFLINE, PastedPicture, openPage, hostPicture } = await import("../src/turn_files");
const PNG = "iVBORw0KGgo=";
const online = { thread: "7", online: true };
const offline = { thread: "7", online: false };
const source = (rel: string) => readFileSync(new URL("../" + rel, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const shot = "/Users/sam/Library/Application Support/App/attachments/1734300000000-0123456789abcdef01234567.png";
const bare = "/home/sam/.config/App/attachments/1734300000001-0123456789abcdef01234567.jpg";
// A prompt as the composer writes one with two pasted pictures (`images.ts`): a path with a space is quoted.
const prompt = "Why is this red?\n@" + JSON.stringify(shot) + "\n@" + bare;

test("a prompt's pasted pictures are taken out of its words, and any other mention stays", () => {
  assert.deepEqual(pastedPictures(prompt), { text: "Why is this red?", paths: [shot, bare] });
  // A Windows path is absolute by its drive, quoted when it has a space.
  const win = "C:\\Users\\Sam Lee\\AppData\\Roaming\\App\\attachments\\" + "1734300000002-0123456789abcdef01234567.webp";
  assert.deepEqual(pastedPictures("@" + JSON.stringify(win)), { text: "", paths: [win] });
  // A file the person names, a picture outside the attachments folder's naming, or an address stays as written.
  // A relative path or a doubled @ is not a path the composer wrote, even with a pasted picture's name.
  const name = "1734300000000-0123456789abcdef01234567.png";
  for (const text of ["Look at @src/main.ts", "See @/tmp/shot.png", "Mail sam@example.com", "x@" + bare, "@src/" + name, "@@" + bare]) {
    assert.deepEqual(pastedPictures(text), { text, paths: [] }, text);
  }
});

test("a pasted picture of another computer's thread is asked of that computer and only a picture is drawn", async () => {
  calls.length = 0;
  answer = async () => ({ mime: "image/png", data: PNG });
  assert.deepEqual(await hostPicture("7", shot, "pasted_picture"), { src: "data:image/png;base64," + PNG });
  assert.deepEqual(calls, [{ method: "pasted_picture", params: { thread: "7", path: shot } }]);
  for (const mime of ["text/html", "image/svg+xml", "application/octet-stream"]) {
    answer = async () => ({ mime, data: PNG });
    assert.deepEqual(await hostPicture("7", shot, "pasted_picture"), { error: "Not a picture" }, mime);
  }
  answer = async () => {
    throw new Error("That picture was not pasted into this thread.");
  };
  assert.deepEqual(await hostPicture("7", shot, "pasted_picture"), { error: "That picture was not pasted into this thread." });
});

test("a prompt shows its pasted pictures in place of their paths; with the host off each says so, never a local file", () => {
  calls.length = 0;
  const shown = (host: typeof online | null) =>
    renderToStaticMarkup(
      <Host.Provider value={host}>
        <Message user text={prompt} thread="7" />
      </Host.Provider>,
    );
  const off = shown(offline);
  assert.match(off, /<div class="promptText">Why is this red\?<\/div>/);
  assert.doesNotMatch(off, /attachments|file:|@/);
  assert.equal(off.match(/<p class="pastedMissing" role="status">Host computer offline<\/p>/g)?.length, 2);
  // Online, or on this computer, nothing says offline and no path or file URL is drawn.
  for (const host of [online, null]) {
    const on = shown(host);
    assert.doesNotMatch(on, /Host computer offline|attachments|file:/);
  }
  assert.equal(calls.length, 0, "a static render asks nothing; the picture is asked once mounted");
  assert.equal(
    renderToStaticMarkup(
      <Host.Provider value={offline}>
        <PastedPicture thread="7" path={shot} />
      </Host.Provider>,
    ),
    '<p class="pastedMissing" role="status">Host computer offline</p>',
  );
  // The transcript hands each prompt its thread (and, since a prompt rises in when it arrives, whether it did).
  assert.match(
    source("src/thread.tsx"),
    /<Message user text=\{first\.body\} author=\{first\.author\} thread=\{thread\} rise=\{arrived\(first\)\} \/>/,
  );
});

test("a remote thread whose computer is off names it, says what still works and offers a way forward", () => {
  const checks: string[] = [];
  const banner = (host: any, seen?: string) => <OfflineBanner host={host} name="Pine" seen={seen}
    check={() => checks.push("check")} computers={() => checks.push("computers")} />;
  const html = renderToStaticMarkup(banner(offline, "9:05 AM"));
  assert.match(html, /^<div class="hostOffline" role="status">/);
  assert.match(html, /<b>Pine is offline<\/b>/);
  // Send is disabled offline. The draft stays here until the person sends it.
  assert.match(html, /Last seen 9:05 AM\. You can read this thread\. Keep your draft and press Send when Pine is online\./);
  assert.match(html, />Check again</);
  assert.match(html, />Open Computers</);
  assert.doesNotMatch(renderToStaticMarkup(banner(offline)), /Last seen/);
  // Check again asks for Connect's status again; Open Computers goes to the list.
  const tree = OfflineBanner({ host: offline, name: "Pine", check: () => checks.push("check"),
    computers: () => checks.push("computers") }) as any;
  const buttons = tree.props.children.at(-1).props.children;
  buttons[0].props.onClick();
  buttons[1].props.onClick();
  assert.deepEqual(checks, ["check", "computers"]);
  assert.equal(renderToStaticMarkup(banner(online)), "");
  assert.equal(renderToStaticMarkup(banner(null)), "");
  // The open thread draws it with its computer's name, and Check again re-reads Connect's status.
  const main = source("src/main.tsx");
  assert.match(main, /<OfflineBanner host=\{detail\.data\?\.host\} name=\{chosen\?\.name \|\| \(current as Data\)\?\.machine_name\}/);
  assert.match(main, /check=\{\(\) => \{ void link\.refreshStatus\(\);/);
  assert.match(main, /computers=\{\(\) => go\("Machines"\)\} \/>\s*<Transcript\s+key=\{thread\}/);
});

test("a sidebar row whose computer is not online says offline; an online one and a local one do not", async () => {
  const { ownerOffline } = await import("../src/connect");
  const fleet = [
    { key: "pine", online: false }, { key: "birch", online: true }, { key: "here", this: true, online: true },
  ];
  // Positive and negative control, then fail closed: once the fleet is read, a computer it does not list is offline.
  assert.equal(ownerOffline(fleet, "pine", true), true);
  assert.equal(ownerOffline(fleet, "birch", true), false);
  assert.equal(ownerOffline(fleet, "gone", true), true);
  // A local thread, or a fleet not read yet, marks nothing.
  assert.equal(ownerOffline(fleet, null, true), false);
  assert.equal(ownerOffline([], "pine", false), false);
  // The row draws the word alone, never the computer's name; the open synced row names its repository.
  const main = source("src/main.tsx");
  assert.match(main, /const offline = ownerOffline\(machines, t\.machine_key, fleetRead\);/);
  assert.match(main, /\{hosted && offline && <span className="ownerOffline">offline<\/span>\}/);
  assert.doesNotMatch(main, /Folder unavailable/);
});

test("with another computer picked, New worktree and Multiplayer say why they are off", async () => {
  const { remoteOff } = await import("../src/connect");
  assert.match(remoteOff.worktree, /This computer/);
  assert.match(remoteOff.multiplayer, /This computer/);
  const main = source("src/main.tsx");
  // The picker also locks both choices while it verifies the submitted checkout.
  assert.match(main, /disabled=\{submitting \|\| machine !== "local"\}\s+title=\{machine === "local" \? "Run in a new git worktree" : remoteOff\.worktree\}/);
  assert.match(main, /disabled=\{submitting \|\| machine !== "local"\}\s+title=\{machine === "local" \? undefined : remoteOff\.multiplayer\}/);
});

test("the offline banner and a pasted picture's place wear theme tokens only", () => {
  const css = source("src/theme.css");
  for (const rule of [".hostOffline {", ".prompt .pastedPicture {", ".prompt .pastedMissing {"]) {
    const at = css.indexOf(rule);
    assert.ok(at >= 0, rule);
    const body = css.slice(at, css.indexOf("}", at));
    assert.doesNotMatch(body, /#[0-9a-f]{3,8}\b|rgba?\(|hsla?\(/i, rule);
  }
});

test("an HTML file from the Changes list opens in the sandboxed preview, with its source a click away", async () => {
  calls.length = 0;
  const page = "<h1>Report</h1><p>café</p>";
  answer = async () => ({ mime: "text/html", data: Buffer.from(page).toString("base64") });
  const opened: any[] = [];
  await openPage("7", "site/report.html", (p) => opened.push(p), () => true);
  assert.deepEqual(calls, [{ method: "thread_file", params: { thread: "7", path: "site/report.html" } }]);
  assert.deepEqual(opened.splice(0), [{ tool: "Browser", name: "report.html", html: page, source: page, file: "site/report.html" }]);
  // The Browser draws it as every artifact, in the same sandbox: Nova's base comes first, the page's markup is kept.
  const shown = artifact(page, false);
  assert.match(shown.html, /^<!doctype html><html><head><style data-nova-base>/);
  assert.ok(shown.html.includes(page));

  // A file the host does not show as a page opens its diff as before; with the host off the pane says so.
  answer = async () => ({ mime: "text/plain", data: "" });
  await openPage("7", "site/notes.html", (p) => opened.push(p), () => true);
  assert.deepEqual(opened.splice(0), [{ tool: "Changes", name: "site/notes.html" }]);
  answer = async () => {
    throw new Error(HOST_OFFLINE);
  };
  await openPage("7", "site/report.html", (p) => opened.push(p), () => true);
  assert.deepEqual(opened.splice(0), [{ tool: "Preview", name: "report.html", markdown: HOST_OFFLINE }]);
  answer = async () => {
    throw new Error("site/gone.html is not there.");
  };
  await openPage("7", "site/gone.html", (p) => opened.push(p), () => true);
  assert.deepEqual(opened.splice(0), [{ tool: "Changes", name: "site/gone.html" }]);

  const bench = source("src/workbench.tsx");
  // A page row of the Changes list opens the page, only while its thread is still the one shown. Changed contract
  // (file previews): a row whose file has a view of its own (a picture, a PDF, a table, a notebook) opens it by its
  // type, its diff a click away; every other row opens its diff.
  assert.match(bench, /onClick=\{\(\) =>\n\s*thread && PAGE\.test\(c\.name\)\n\s*\? void openPage\(thread, c\.name, open, \(\) => shown\.current === thread\)\n\s*: open\(fileKind\(c\.name\)\n\s*\? \{ tool: "Preview", name: c\.name\.split\("\/"\)\.at\(-1\), path: c\.name, file: c\.name \}\n\s*: \{ tool: "Changes", name: c\.name \}\)\}/);
  assert.match(bench, /useEffect\(\(\) => \{\n    shown\.current = thread;\n    return \(\) => \{\n      shown\.current = undefined;\n    \};\n  \}, \[thread\]\);/);
  // View source must retain the originating turn, just like Review and direct diff rows.
  assert.match(bench, /source=\{panel\.file \? \(\) => open\(\{ tool: "Changes", name: panel\.file, turn: panel\.turn \}\) : undefined\}/);
  assert.match(source("src/artifact_actions.tsx"), /title="View source"/);
  assert.match(source("src/thread.tsx"), /<Changed changes=\{edits\.get\(first\.id\)!\} thread=\{thread\}\s+open=\{\(p\) => open\(\{ \.\.\.p, turn: \{ id: first\.id, thread, folder: root \} \}\)\} \/>/);
  // The preview's isolation is the same as every artifact's: no new opening into the window.
  assert.doesNotMatch(bench, /dangerouslySetInnerHTML/);
});

test("a page still loading when the person moves to another thread never opens over that thread", async () => {
  // Thread 7's page is slow to come; the person moves on before it does, and then before its failure does.
  for (const fail of [false, true]) {
    let arrive!: () => void;
    answer = () =>
      new Promise((ok, no) => {
        arrive = () => (fail ? no(new Error(HOST_OFFLINE)) : ok({ mime: "text/html", data: Buffer.from("<p>A</p>").toString("base64") }));
      });
    let still = true;
    const opened: any[] = [];
    const loading = openPage("7", "site/report.html", (p) => opened.push(p), () => still);
    still = false;
    arrive();
    await loading;
    assert.deepEqual(opened, [], fail ? "its failure" : "its page");
  }
});

test("the engine reads pasted pictures from the very folder the window saves them in", () => {
  const main = source("main.cjs");
  assert.match(main, /const attachments = \(\) => join\(app\.getPath\("userData"\), "attachments"\);/);
  assert.match(main, /SEQUENCE_ATTACHMENTS: attachments\(\),/);
  assert.match(main, /const dir = attachments\(\);/);
  // Both a packaged and a development engine get it.
  assert.equal(main.match(/\.\.\.feed/g)?.length, 2);
});

// A rule's block in a stylesheet: from its selector line to its closing brace.
const rule = (sheet: string, selector: string) => {
  const at = sheet.indexOf("\n" + selector + " {\n");
  assert.ok(at >= 0, selector);
  return sheet.slice(at, sheet.indexOf("\n}", at));
};

test("the offline banner's way forward reads as two buttons, not as words on the banner's own fill", () => {
  const html = renderToStaticMarkup(<OfflineBanner host={offline} name="Pine" check={() => {}} computers={() => {}} />);
  // Changed expectation: they were `.pill`s, whose resting fill is --s1, the banner's own, so they read as plain words.
  assert.match(html, /<button type="button" class="sq row">Check again<\/button><button type="button" class="sq row">Open Computers<\/button>/);
  const css = source("src/theme.css");
  assert.match(rule(css, ".hostOffline"), /background: var\(--s1\);/);
  assert.match(rule(css, "button.sq"), /background: color-mix\(in srgb, var\(--t1\) 9%, transparent\);/, "a wash over the banner, never its fill");
  // Negative control: a pill rests on the very fill the banner has (the second select and pill rule; the first sets
  // only their shape).
  assert.match(css, /\nselect,\n\.pill \{\n  background: var\(--s1\);/);
});

// The notice that asks to admit a computer, or says this one joined, rose from the window's corner over the composer's
// Send button and its meters. It now rides just above everything under the conversation, and keeps the corner where
// there is no conversation.
test("a Connect notice never covers the composer: it sits above the composer area, in the corner without one", () => {
  const css = source("src/theme.css");
  assert.match(rule(css, ".chat:not(.new) .composerArea"), /anchor-name: --composer-area;/);
  const toast = rule(css, ".connectToast");
  assert.match(toast, /position: fixed;/);
  assert.match(toast, /position-anchor: --composer-area;/);
  assert.match(toast, /bottom: calc\(anchor\(top, var\(--space-8\)\) \+ var\(--space-12\)\);/);
  assert.doesNotMatch(toast, /bottom: 20px/);
  assert.match(source("src/main.tsx"), /<div className="measure composerArea">/);
});

test("a live copy can use an online owner while the list catches up, never a revoked one", async () => {
  const { copyOwner } = await import("../src/connect");
  const active = { key: "desk", state: "Active", online: false, connection: {} };
  const host = { thread: "7", online: true };
  assert.equal(copyOwner([], "desk", "7", host)?.online, true);
  assert.equal(copyOwner([active], "desk", "7", host)?.online, true);
  assert.equal(copyOwner([], "desk", "8", host), undefined);
  assert.equal(copyOwner([{ ...active, state: "Revoked" }], "desk", "7", host), undefined);
  assert.equal(copyOwner([{ ...active, this: true }], "desk", "7", host), undefined);
});

test("closing a native preview invalidates even an in-flight load before the next tab draws", async () => {
  const { previewQueue } = createRequire(import.meta.url)("../preview.cjs");
  const shown: string[] = [];
  let release!: () => void;
  const load = new Promise<void>((resolve) => { release = resolve; });
  const show = previewQueue(async (name: string, current: () => boolean) => {
    await load;
    if (current()) shown.push(name);
  }, () => shown.push("closed"));
  const stale = show("old");
  await new Promise(resolve => setImmediate(resolve));
  show(null);
  assert.deepEqual(shown, ["closed"]);
  release();
  await stale;
  await show("new");
  assert.deepEqual(shown, ["closed", "new"]);
});
