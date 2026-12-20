import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { register } from "node:module";
import { readFileSync } from "node:fs";
import { renderToStaticMarkup } from "react-dom/server";

// The window's own parts render here without a window: its stylesheet and logo are empty modules, and the bridge
// answers nothing.
register(
  "data:text/javascript," +
    encodeURIComponent(
      'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; return next(url, context); }',
    ),
);
const g = globalThis as any;
g.window = g;
g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
g.nova = { call: async () => null, listen: () => () => {}, folder: async () => undefined, preview: async () => {} };
const app = await import("../src/main");
const { Transcript } = await import("../src/thread");
const { pilotVerb, PilotLive, loadMarkdown } = await import("../src/message");
const pages = await import("../src/pages");
const { Bot, pilotFolderName } = await import("../src/roster");

const css = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8").replace(/\r\n/g, "\n");
const rule = (selector: string) => {
  const at = css.indexOf("\n" + selector + " {\n");
  assert.ok(at >= 0, selector);
  return css.slice(at, css.indexOf("\n}", at));
};

const scout = { id: "scout", name: "Scout", agent: "claude", model: "default", role: "Reads diffs" };
let id = 0;
const user = (body: string, at: number) => ({ id: ++id, role: "user", kind: "text", body, created_at: at });
const said = (delta: string, at: number) =>
  ({ id: ++id, role: "agent", kind: "text", body: JSON.stringify({ type: "text", delta }), created_at: at });
const step = (label: string, target: string, at: number, kind?: string) =>
  ({ id: ++id, role: "agent", kind: "step", body: JSON.stringify({ type: "step", label, target, kind }), created_at: at });
const dm = (messages: any[], working: boolean, sent?: number, live = "", stopTurn?: () => void) =>
  renderToStaticMarkup(
    <Transcript
      messages={messages}
      live={live}
      working={working}
      sent={sent}
      artifacts={[]}
      open={() => {}}
      stopTurn={stopTurn}
      conversation={{ pilot: scout, members: [], pilots: [scout] }}
    />,
  );
const count = (html: string, pattern: RegExp) => (html.match(pattern) || []).length;

test("a Pilot's DM shows its moving mark and Thinking the moment a message is sent, before the store has it", () => {
  const sent = Date.now();
  // Only the earlier, finished turn is stored yet.
  const html = dm([user("Hi", sent - 60_000), step("Ran", "old build", sent - 59_000), said("Hello.", sent - 58_000)], true, sent);
  assert.match(html, /class="pilotLive"/);
  assert.match(html, /<svg class="bot color\d+"[^>]*data-mood="thinking"/, "the Pilot's own mark, moving");
  assert.match(html, /<span class="shimmer">Thinking…<\/span>/);
  assert.doesNotMatch(html, /old build/, "the earlier turn's steps are not this one's");
});

test("a Pilot's DM names the step it is on, with the steps it took under it, then clears when it is done", () => {
  const sent = Date.now() - 5_000;
  const turn = [
    user("Hi", sent - 60_000),
    said("Hello.", sent - 59_000),
    user("Check the build", sent + 50),
    step("Searched", "build.log", sent + 1_000, "search"),
    step("Ran", "npm test", sent + 2_000, "term"),
  ];
  const live = dm(turn, true, sent);
  assert.match(live, /<span class="shimmer">Running npm test…<\/span>/);
  assert.match(live, /data-mood="working"/);
  assert.match(live, /class="step" data-kind="search"/, "the search it already ran shows as a step");
  assert.match(live, /build\.log/);
  assert.doesNotMatch(live, /class="step" data-kind="run"/, "the step happening now is the shimmering line, not a row");
  const done = dm([...turn, said("All green.", sent + 3_000)], false);
  assert.doesNotMatch(done, /pilotLive|shimmer|class="working"/);
});

test("the live phase reads the newest row of the turn", () => {
  const at = Date.now();
  assert.equal(pilotVerb([user("Go", at)]), "Thinking…");
  assert.equal(pilotVerb([user("Go", at), { role: "agent", kind: "thinking", body: "{}" }]), "Thinking…");
  assert.equal(pilotVerb([user("Go", at), step("Searched", "reports", at)]), "Searching reports…");
  assert.equal(pilotVerb([user("Go", at), step("linear_search", "open bugs", at, "tool")]), "Running linear_search open bugs…");
  assert.equal(pilotVerb([user("Go", at), step("Ran", "ls", at), said("Here.", at)]), "Writing…");
  assert.equal(pilotVerb([step("Ran", "old", at), user("Go", at)]), "Thinking…", "an earlier turn's step is not this one's");
});

test("a Pilot's DM stays running after its call returns, while its detail shows the run", () => {
  // The DM has no row in the list (no status), the call has returned (nothing asked), and no words stream yet.
  const detail = { thread_id: "12", turn_started_at_ms: Date.now() - 3_000 };
  assert.equal(app.threadRunning("12", { detail }), true, "the detail's running turn keeps it in flight");
  assert.equal(app.threadRunning("12", { detail: { thread_id: "12", turn_started_at_ms: null } }), false, "done");
  assert.equal(app.threadRunning("12", { detail: { ...detail, thread_id: "9" } }), false, "another thread's detail says nothing");
  assert.equal(app.threadRunning("12", { asked: true }), true, "a send in flight before the detail is read");
  assert.equal(app.threadRunning(undefined, { detail }), false);
});

test("a failed send gives its words back to its own thread, never to the one open now", () => {
  let box = "";
  const type = (next: (now: string) => string) => void (box = next(box));
  const drafts = new Map<string, string>();
  app.giveBack("Check the build", "12", "12", drafts, type);
  assert.equal(box, "Check the build", "still open: back in the composer");
  box = "";
  app.giveBack("Check the build", "12", "7", drafts, type);
  assert.equal(box, "", "the composer of the thread open now is left alone");
  assert.equal(drafts.get("12"), "Check the build", "its own thread's draft has it for when the person returns");
  drafts.set("12", "newer words");
  app.giveBack("Check the build", "12", "7", drafts, type);
  assert.equal(drafts.get("12"), "newer words", "words typed since are kept");
  box = "typing";
  app.giveBack("Check the build", "12", "12", drafts, type);
  assert.equal(box, "typing");
});

test("while the reply streams in, the live line says Writing and the last step is done", () => {
  const at = Date.now();
  const turn = [user("Go", at), step("Searched", "reports", at + 1, "search"), step("Ran", "npm test", at + 2, "term")];
  assert.equal(pilotVerb(turn, true), "Writing…");
  const html = renderToStaticMarkup(<PilotLive face={null} turn={turn} writing />);
  assert.match(html, /<span class="shimmer">Writing…<\/span>/);
  assert.match(html, /class="step" data-kind="run"/, "the step before the words is done, so it is listed");
  assert.match(html, /class="step" data-kind="search"/);
  const before = renderToStaticMarkup(<PilotLive face={null} turn={turn} />);
  assert.doesNotMatch(before, /class="step" data-kind="run"/, "before the words, it is the line happening now");
});

test("a thought as the newest step keeps the tool step before it in the list", () => {
  const at = Date.now();
  const turn = [user("Go", at), step("Ran", "npm test", at + 1, "term"), step("I should read the log first.", "", at + 2)];
  assert.equal(pilotVerb(turn), "Thinking…");
  const html = renderToStaticMarkup(<PilotLive face={null} turn={turn} />);
  assert.match(html, /class="step" data-kind="run"/);
  assert.match(html, /npm test/);
});

test("a channel keeps its plain Working line", () => {
  const html = renderToStaticMarkup(
    <Transcript messages={[user("Hi all", Date.now())]} live="" working artifacts={[]} open={() => {}}
      conversation={{ members: [], pilots: [scout] }} />,
  );
  assert.doesNotMatch(html, /pilotLive/);
  assert.match(html, /<span class="shimmer">Working<\/span>/);
});

test("a bubble that arrives while its DM is open rises in once; what was there when it opened stays still", () => {
  const opened = Date.now();
  const before = [user("Hi", opened - 60_000), said("Hello.", opened - 59_000)];
  assert.doesNotMatch(dm(before, false), /data-rise/, "opening a DM never replays its history");
  // A poll brings the next turn: its prompt, the reply's byline and its bubble rise, and nothing before them.
  const after = dm([...before, user("Check the build", opened + 1_000), said("All green.", opened + 2_000)], false);
  assert.equal(count(after, /data-rise/g), 3);
  assert.match(after, /<div class="prompt"[^>]*>(?:(?!<\/div>).)*Hi<\/div>/, "the old prompt is drawn");
  assert.doesNotMatch(after, /<div class="prompt" data-rise="">(?:(?!<\/div>).)*Hi</, "and stays still");
  assert.match(after, /<div class="prompt" data-rise=""><div class="promptText">Check the build<\/div>/);
  assert.match(after, /<div class="author" data-rise="">[\s\S]*?<article data-rise=""[^>]*>[\s\S]*?All green\./);
  // A reply that starts streaming in a turn already running when the DM opened still rises as it appears.
  const running = dm([user("Go", opened - 10_000)], true, undefined, "On it");
  assert.match(running, /<article class="streaming" data-rise="">/);
});

test("the bubbles rise and the live block folds away on the compositor's terms, and never under reduced motion", () => {
  const motion = css.slice(css.indexOf("\n@media (prefers-reduced-motion: no-preference) {\n  .conversation [data-rise]"));
  assert.match(motion, /^\n@media \(prefers-reduced-motion: no-preference\) \{\n  \.conversation \[data-rise\],\n  \.conversation \.pilotLive:not\(\[data-leaving\]\) \{\n    animation: enter var\(--med\) var\(--settle\);/);
  assert.match(rule(".pilotLive[data-leaving]"), /animation: leave var\(--t-fold\) var\(--soft\) forwards;/);
  assert.match(rule(".pilotLive[data-leaving]"), /interpolate-size: allow-keywords;/);
  assert.match(css, /@keyframes leave \{\n  to \{\n    height: 0;\n    padding-bottom: 0;\n    opacity: 0;\n  \}\n\}/);
  assert.match(css, /@media \(prefers-reduced-motion: reduce\) \{\n  \*, \*::before, \*::after \{\n    animation: none !important;/);
  const leaving = renderToStaticMarkup(<PilotLive face={null} turn={[user("Go", Date.now())]} leaving />);
  assert.match(leaving, /^<div class="pilotLive" data-leaving="" aria-hidden="true">/, "a block on its way out is not read again");
});

test("once the reply streams in, the Pilot's mark sits on its bubble alone, not on the live line under it too", () => {
  const sent = Date.now() - 5_000;
  const turn = [user("Check the build", sent + 50), step("Ran", "npm test", sent + 1_000, "term")];
  const thinking = dm(turn, true, sent);
  assert.equal(count(thinking, /<svg class="bot color\d+"/g), 1, "before words, the live line carries the mark");
  const writing = dm(turn, true, sent, "All gre");
  assert.equal(count(writing, /<svg class="bot color\d+"/g), 1, "one mark, on the reply's byline");
  assert.match(writing, /<div class="author"[^>]*><svg class="bot color\d+"/);
  assert.match(writing, /<div class="working"><span class="spin spn-ring"[\s\S]*?<span class="shimmer">Writing…<\/span>/);
  const live = renderToStaticMarkup(<PilotLive face={<Bot id="scout" />} turn={turn} writing />);
  assert.doesNotMatch(live, /<svg class="bot color\d+"/);
  // Reopened mid-turn: the reply so far is stored and nothing streams yet, so the byline alone carries the mark.
  const reopened = dm([...turn, said("Looking now.", sent + 2_000), step("Read", "notes.md", sent + 3_000, "read")], true, sent);
  assert.equal(count(reopened, /<svg class="bot color\d+"/g), 1);
  assert.match(reopened, /<div class="working"><span class="spin spn-ring"/);
  assert.doesNotMatch(reopened, /class="shimmer">Writing…/, "it names the step it is on, not Writing");
});

test("a Pilot's bubbles in a row stack under one byline; another sender starts a new one", () => {
  const at = Date.now() - 60_000;
  const html = dm([
    user("Check the build", at), said("Looking now.", at + 1_000), step("Ran", "npm test", at + 2_000, "term"),
    said("All green.", at + 3_000), step("Read", "notes.md", at + 4_000, "read"), said("Notes updated too.", at + 5_000),
  ], false);
  assert.equal(count(html, /<article/g), 3, "three bubbles");
  assert.equal(count(html, /<div class="author"/g), 1, "under one byline");
  assert.match(html, /<div class="author">[\s\S]*?Looking now\.[\s\S]*?<\/article><article>[\s\S]*?All green\.[\s\S]*?<\/article><article>[\s\S]*?Notes updated too\./);
  // A channel: each Pilot's run of bubbles keeps its own byline.
  const ember = { id: "ember", name: "Ember", agent: "claude", model: "default", role: "Writes notes" };
  const by = (row: any, author: string) => ({ ...row, author });
  const channel = renderToStaticMarkup(
    <Transcript messages={[
      user("Hi all", at), by(said("Scout here.", at + 1_000), "scout"), by(said("Ember here.", at + 2_000), "ember"),
      by(step("Read", "notes.md", at + 3_000, "read"), "ember"), by(said("Notes look fine.", at + 4_000), "ember"),
    ]} live="" working={false} artifacts={[]} open={() => {}} conversation={{ members: [], pilots: [scout, ember] }} />,
  );
  assert.equal(count(channel, /<article/g), 3);
  assert.deepEqual([...channel.matchAll(/<div class="author">[\s\S]*?<span class="truncate">(\w+)<\/span>/g)].map((m) => m[1]), ["Scout", "Ember"]);
});

test("wide code and tables in a bubble use the whole column and scroll inside it, with a thumb to say so", async () => {
  await loadMarkdown();
  const reply = "Route:\n\n```\n" + "relay (via Tailscale) -> ".repeat(8) + "desktop\n```\n\n| Step | Where |\n|---|---|\n| Relay | relay host |";
  const html = dm([user("How does a message reach you?", Date.now() - 9_000), said(reply, Date.now() - 8_000)], false);
  assert.match(html, /<article[^>]*>[\s\S]*<div class="code">[\s\S]*<pre>[\s\S]*<\/pre><\/div>[\s\S]*<table>[\s\S]*<\/table>[\s\S]*<\/article>/);
  assert.match(rule(".conversation .prompt,\n.conversation article"), /min-width: 0;/);
  assert.match(rule(".conversation article:has(.code, table)"), /max-width: 100%;/);
  assert.match(rule(".code pre"), /overflow: auto;/);
  assert.match(rule("article table"), /overflow: auto;/);
  assert.match(rule("article table"), /max-width: 100%;/);
  assert.match(rule(".conversation article :is(pre, table)::-webkit-scrollbar-thumb"), /background: var\(--line2\);/);
});

test("a long command a Pilot runs in its DM is the waiting line: the whole command on hover, its clock, Details and Stop", () => {
  const sent = Date.now() - 30_000;
  const command = "npm run build --workspace=desktop -- --mode production --minify --sourcemap --outDir dist/release-candidate";
  const term = (status: string, at: number) => ({
    id: ++id, role: "agent", kind: "step", run_id: 1, created_at: at,
    body: JSON.stringify({ type: "step", kind: "term", label: "Ran", target: command, status, id: "c1" }),
  });
  const turn = [user("Ship it", sent + 50), step("Searched", "build.log", sent + 1_000, "search"), term("running", sent + 2_000)];
  const html = dm(turn, true, sent, "", () => {});
  assert.match(html, /class="pilotLive"[\s\S]*<div class="waitingOn" role="status">/);
  assert.match(html, /<span class="verb shimmer">Waiting<\/span>/);
  assert.ok(html.includes('<span class="what truncate cmd" title="' + command + '">' + command + "</span>"));
  assert.match(html, /<span class="clock">\d+s<\/span><button type="button" aria-haspopup="dialog">Details<\/button><button type="button">Stop<\/button>/);
  assert.doesNotMatch(html, /class="shimmer">Running /, "the command never rides on the shimmering line, cut off at its edge");
  assert.match(html, /class="step" data-kind="search"/, "the steps before it stay listed under it");
  // Words said earlier in the turn are streaming: the command is still the waiting line alone, never also a step row.
  const said_ = said("Building it now.", sent + 1_500);
  const streamed = dm([turn[0], turn[1], said_, turn[2]], true, sent, "Building it now.", () => {});
  assert.equal(count(streamed, /class="waitingOn"/g), 1);
  assert.doesNotMatch(streamed, /class="step" data-kind="run"/, "the running command is not listed as done");
  assert.equal(count(streamed, /<svg class="bot color\d+"/g), 1, "the mark is on the reply's byline only");
  // The turn ends while the command line shows: the block folds away still showing it, and offers no Stop.
  const folding = renderToStaticMarkup(<PilotLive face={null} turn={turn} leaving stop={() => {}} />);
  assert.match(folding, /<div class="pilotLive" data-leaving="" aria-hidden="true"><div class="waitingOn" role="status">/);
  assert.doesNotMatch(folding, />Stop<\/button>/);
  assert.match(renderToStaticMarkup(<PilotLive face={null} turn={turn} stop={() => {}} />), />Stop<\/button>/);
  // The command finished: the line goes back to the Pilot's own.
  const done = dm([...turn, term("done", sent + 9_000)], true, sent, "", () => {});
  assert.doesNotMatch(done, /waitingOn/);
  assert.match(done, /data-mood="working"/);
});

const home = {
  workbench: { threads: [], sessions: {} },
  projects: [],
  pilots: [scout],
  channels: [],
  spaces: [{ id: "me", name: "Studio" }],
  pending: [],
};
const details = (over: Record<string, unknown>) =>
  renderToStaticMarkup(
    <pages.Station
      home={home as any}
      providers={[]}
      selectSpace={() => {}}
      go={() => {}}
      rev={0}
      refresh={() => {}}
      model="default"
      provider="claude"
      machines={[]}
      page="Thread"
      compact
      visible
      pilot={scout as any}
      edit=""
      form={() => {}}
      messagePilot={async () => {}}
      open={() => {}}
      activity={{
        status: [{ id: "scout", state: "idle" }],
        usage: { scout: { runs: 3, tokens: 9000, last: Date.now() } },
        outputs: {},
        threads: [["scout", { id: 7, title: "Another thread" }]],
      }}
      {...over}
    />,
  );

test("a Pilot's details beside its DM: no week tally, last active, active threads or Message button", () => {
  const html = details({});
  assert.doesNotMatch(html, /This week/);
  assert.doesNotMatch(html, /Last active/);
  assert.doesNotMatch(html, /Active threads/);
  assert.doesNotMatch(html, /Another thread/);
  assert.doesNotMatch(html, /> Message<\/button>/, "the DM is already open beside it");
  assert.match(html, />Edit<\/button>/);
  assert.match(html, /<\/i>Idle<\/span>/);
  assert.doesNotMatch(html, /shimmer/);
  assert.match(html, /Project folder/);
});

test("a Pilot's details say Working, and its mark moves, while its DM turn is in flight", () => {
  const html = details({ live: true });
  assert.match(html, /<span class="shimmer">Working<\/span>/);
  assert.doesNotMatch(html, /Idle/);
  assert.match(html, /class="profile"[\s\S]*?data-mood="working"/);
  const waiting = details({ live: true, activity: { status: [{ id: "scout", state: "waiting" }], usage: {}, outputs: {}, threads: [] } });
  assert.match(waiting, /Needs you/, "a turn that asks the person says so");
  assert.doesNotMatch(waiting, /shimmer/);
});

test("the Project folder header puts its title on its own line so its buttons never clip at the pane's edge", () => {
  assert.match(rule(".pilotFolder > span"), /flex-basis: 100%;/);
  assert.match(rule(".pilotFolder > span"), /^(?![\s\S]*margin-right: auto)/);
  assert.match(rule(".pilotFolder"), /flex-wrap: wrap;/);
  assert.match(rule(".inspector"), /min-width: 0;/, "a long line never widens the pane past the window");
  // Before the DM's folder is read, its row holds its place with no name and no action, so nothing flashes a
  // Choose button that a known folder then replaces.
  const html = details({});
  assert.match(html, /<div class="pilotFolder"><span>Project folder<\/span><div class="folderRow" aria-busy="true"><svg[^>]*>[\s\S]*?<\/svg><span class="folderName"><\/span><\/div><\/div>/);
  assert.doesNotMatch(html, /Choose project folder/);
});

const folder = (draft?: string | null) =>
  renderToStaticMarkup(<pages.PilotFolder pilot={scout as any} draft={draft} change={() => {}} />);

test("a Pilot's chosen folder is one compact row: its name, its whole path on hover, Change and Clear", () => {
  const path = "D:/projects/Agent Work";
  const html = folder(path);
  assert.match(html, /^<div class="pilotFolder"><span>Project folder<\/span><div class="folderRow"><svg/);
  assert.ok(html.includes('<span class="folderName" title="' + path + '"><b class="truncate">Agent Work</b><small class="truncate path">' + path + "</small></span>"));
  assert.match(html, /<button type="button" aria-label="Change project folder">Change<\/button>/);
  assert.match(html, /<button type="button" aria-label="Clear project folder" title="Back to the default folder">Clear<\/button><\/div><\/div>$/);
  assert.doesNotMatch(html, /Choose project folder/, "a folder is set, so nothing asks to choose one");
  assert.equal(pilotFolderName("D:\\work\\Agent Work\\"), "Agent Work", "a Windows path names its last folder");
});

test("the default folder reads as chosen too: its name, Default under it, Change and no Clear", () => {
  const html = folder(null);
  assert.ok(html.includes('<span class="folderName" title="' + pilotFolderName(null) + '"><b class="truncate">' + pilotFolderName(null) + '</b><small class="truncate">Default</small></span>'));
  assert.match(html, />Change<\/button><\/div><\/div>$/);
  assert.doesNotMatch(html, />Clear</);
  assert.doesNotMatch(html, /Choose project folder/);
});

test("the folder row is a flat card that fits the details pane: it trims its name and path, and its actions never wrap", () => {
  assert.match(rule(".folderRow"), /flex-basis: 100%;/);
  assert.match(rule(".folderRow"), /min-width: 0;/);
  assert.match(rule(".folderRow"), /min-height: 40px;/);
  assert.match(rule(".folderRow"), /border-radius: var\(--r-xs\);/);
  assert.match(rule(".folderRow"), /background: var\(--s1\);/);
  assert.match(rule(".folderName"), /flex: 1;/);
  assert.match(rule(".folderName"), /min-width: 0;/);
  assert.match(rule(".folderName > small"), /font-size: var\(--f11\);/);
  assert.match(rule(".folderName > .path"), /font-family: var\(--mono\);/, "a path reads in the code face; Default does not");
  assert.match(rule(".folderRow > button"), /flex: none;/);
  assert.match(rule(".folderRow > button"), /white-space: nowrap;/);
});

test("a coding turn waiting for a process slot replaces Thinking even with a running child", () => {
  const prompt = user("Check the build too", Date.now() - 27_000);
  const render = (slotWaiting: boolean, working = true, messages = [prompt]) => renderToStaticMarkup(
    <Transcript thread="7" messages={messages} artifacts={[]} open={() => {}} live="" working={working}
      agents={[{ id: "8", title: "Read the diff", running: true }]} slotWaiting={slotWaiting} />,
  );
  for (const html of [render(true), render(true, true, [])]) {
    assert.equal(count(html, /Waiting for a free agent slot/g), 1);
    assert.doesNotMatch(html, /Thinking|Waiting on 1 subagent/);
  }
  assert.match(render(false), /Thinking/);
  assert.doesNotMatch(render(false), /free agent slot/);
  assert.doesNotMatch(render(true, false), /free agent slot|Thinking/);
});
