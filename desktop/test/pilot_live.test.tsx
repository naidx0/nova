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
const { pilotVerb } = await import("../src/message");
const pages = await import("../src/pages");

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
const dm = (messages: any[], working: boolean, sent?: number) =>
  renderToStaticMarkup(
    <app.Transcript
      messages={messages}
      live=""
      working={working}
      sent={sent}
      changes={[]}
      artifacts={[]}
      open={() => {}}
      conversation={{ pilot: scout, members: [], pilots: [scout] }}
    />,
  );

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
  assert.equal(pilotVerb([user("Go", at), step("Searched", "invoices", at)]), "Searching invoices…");
  assert.equal(pilotVerb([user("Go", at), step("linear_search", "open bugs", at, "tool")]), "Running linear_search open bugs…");
  assert.equal(pilotVerb([user("Go", at), step("Ran", "ls", at), said("Here.", at)]), "Writing…");
  assert.equal(pilotVerb([step("Ran", "old", at), user("Go", at)]), "Thinking…", "an earlier turn's step is not this one's");
});

test("a channel keeps its plain Working line", () => {
  const html = renderToStaticMarkup(
    <app.Transcript messages={[user("Hi all", Date.now())]} live="" working changes={[]} artifacts={[]} open={() => {}}
      conversation={{ members: [], pilots: [scout] }} />,
  );
  assert.doesNotMatch(html, /pilotLive/);
  assert.match(html, /<span class="shimmer">Working<\/span>/);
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
  assert.match(html, /Project folder/);
});

test("a Pilot's details say Working, and its mark moves, while its DM turn is in flight", () => {
  const html = details({ live: true });
  assert.match(html, /Working/);
  assert.doesNotMatch(html, /Idle/);
  assert.match(html, /class="profile"[\s\S]*?data-mood="working"/);
  const waiting = details({ live: true, activity: { status: [{ id: "scout", state: "waiting" }], usage: {}, outputs: {}, threads: [] } });
  assert.match(waiting, /Needs you/, "a turn that asks the person says so");
});

test("the Project folder header puts its title on its own line so its buttons never clip at the pane's edge", () => {
  assert.match(rule(".pilotFolder > span"), /flex-basis: 100%;/);
  assert.match(rule(".pilotFolder > span"), /^(?![\s\S]*margin-right: auto)/);
  assert.match(rule(".pilotFolder"), /flex-wrap: wrap;/);
  assert.match(rule(".inspector"), /min-width: 0;/, "a long line never widens the pane past the window");
  const html = details({});
  assert.match(html, /<div class="pilotFolder"><span>Project folder<\/span><button[^>]*>Choose project folder<\/button>/);
});
