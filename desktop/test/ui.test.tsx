import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { register } from "node:module";
import { brotliDecompressSync } from "node:zlib";
import type { Data, Subagent } from "../src/api";
import { renderToStaticMarkup } from "react-dom/server";
import { ProjectMark, patterns, tones, toneName, Ring, Wave, Dots, Ping, Shimmer, reels } from "../src/icons";
import {
  Message,
  Steps,
  turnReply,
  storedText,
  title,
  shortCount,
  loadMarkdown,
  browserUrl,
  fileUrl,
  batch,
  group,
  parseStep,
  traceGroups,
  looked,
  stepRows,
  VIRTUAL_AFTER,
  Log,
  endsStream,
} from "../src/message";

const source = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
const threadSource = readFileSync(new URL("../src/thread.tsx", import.meta.url), "utf8");
const benchSource = readFileSync(new URL("../src/workbench.tsx", import.meta.url), "utf8");
const css = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8").replace(/\r\n/g, "\n");
// The declarations of the first rule whose selector is exactly `selector`.
const rule = (selector: string) => {
  const at = css.indexOf("\n" + selector + " {\n");
  assert.ok(at >= 0, selector);
  return css.slice(at, css.indexOf("\n}", at));
};
const px = (block: string, prop: string) => Number(block.match(new RegExp("\\n\\s*" + prop + ":\\s*(\\d+)px"))?.[1]);
// The block of a rule anywhere in the sheet, nested in an at-rule or not: from its selector line to its closing brace.
const block = (selector: string) => {
  const at = css.search(new RegExp("\\n\\s*" + selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + " \\{\\n"));
  assert.ok(at >= 0, selector);
  return css.slice(at, css.indexOf("}", at));
};

// The app loads the Markdown renderer after its first paint; these render replies once it has.
await loadMarkdown();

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
const thread = await import("../src/thread");
const picker = await import("../src/picker");
const bench = await import("../src/workbench");
const { said, keptSpeed } = await import("../src/api");

test("a stopped turn's exit ends its live reply, as done and error do", () => {
  // A Stop ends the turn with `exit` alone (no `done`): a live reply left open kept the thread Working and its Stop
  // button on screen after the turn had ended.
  assert.ok(endsStream({ type: "exit", termination: "stopped" }));
  assert.ok(endsStream({ type: "done", summary: "" }));
  assert.ok(endsStream({ type: "error", message: "x" }));
  assert.ok(!endsStream({ type: "text", delta: "hi" }));
  assert.ok(!endsStream({ type: "step" }));
  assert.ok(!endsStream(undefined));
});
test("short titles and usage", () => {
  assert.ok(title("Please " + "change this ".repeat(20)).length <= 56);
  assert.equal(shortCount(12500), "12.5K");
});
test("GFM and untrusted markup, only user prompts fold", () => {
  const body =
    "**result**\n\n|Path|\n|---|\n|a|\n\n<script>bad()</script>\n\n" +
    "hello ".repeat(300);
  const html = renderToStaticMarkup(<Message text={body} user={false} />);
  assert.match(html, /<strong>result<\/strong>/);
  assert.match(html, /<table>/);
  assert.doesNotMatch(html, /<script>|Show more/);
  assert.match(renderToStaticMarkup(<Message text={body} user />), /Show more/);
});

test("persisted agent events render markdown without the JSON envelope", () => {
  const delta = "**result**\n\n- one\n- two";
  const text = storedText({
    role: "assistant",
    kind: "text",
    body: JSON.stringify({ type: "text", delta }),
  });
  assert.equal(text, delta);
  assert.equal(
    storedText({ role: "user", kind: "text", body: '{"delta":"code"}' }),
    '{"delta":"code"}',
  );
});

test("live deltas supersede the partial store snapshot and stay contiguous when replayed", () => {
  const row = (delta: string) => ({
    role: "assistant",
    kind: "text",
    body: JSON.stringify({ type: "text", delta }),
  });
  const saved = [{ role: "user", body: "Hi" }, row("**one"), row(" two**")];
  assert.deepEqual(turnReply(saved, "**one two** three"), [
    "**one two** three",
  ]);
  assert.deepEqual(turnReply(saved, ""), ["**one two**"]);
  assert.deepEqual(turnReply([row("A"), { kind: "step" }, row("B")], ""), [
    "A",
    "B",
  ]);
});

import { Quota, Footer, PlanBreakdown, UsageList } from "../src/quota";
test("Usage popovers show reported and lapsed plans, with one quiet line when none report", () => {
  const missing = [
    { provider: "kiro", account_id: "a", windows: [], state: { why: "never_read" } },
    { provider: "codex", account_id: "b", account_label: "Unreported" },
  ];
  const limits = [
    ...missing,
    { provider: "codex", account_id: "c", windows: [{ label: "Session", used_pct: 0 }] },
    { provider: "claude", account_id: "d", weekly: { label: "Weekly", used_pct: 25 } },
    { provider: "gemini", account_id: "e", windows: [], state: { why: "lapsed" } },
  ];
  const popup = renderToStaticMarkup(<PlanBreakdown limits={limits} />);
  assert.doesNotMatch(popup, /Kiro|Unreported|Quota unavailable/);
  // Changed expectation: each window reads as what is left, so 0% used is 100% left and 25% used is 75% left.
  assert.match(popup, /Codex[^]*Session[^]*100% left[^]*Claude[^]*Weekly[^]*75% left[^]*Gemini[^]*Reset since the last reading/);
  const rail = renderToStaticMarkup(<Quota limits={limits} open={() => {}} />);
  assert.doesNotMatch(rail, /Kiro|Unreported|Quota unavailable/);
  assert.match(rail, /Gemini[^]*Reset since the last reading/);
  const quiet = renderToStaticMarkup(<PlanBreakdown limits={missing} />);
  assert.equal(quiet, '<p class="muted usageNone">No plan limits reported</p>');
  assert.match(renderToStaticMarkup(<UsageList limits={limits} open={() => {}} />), /class="wide usageOpen"[^]*Open Usage/);
});

test("plan meters distinguish unreported limits from measured zero and scope the footer", () => {
  const limits = [
    {
      account_id: "one",
      provider: "claude",
      windows: [
        { label: "Session", used_pct: 0 },
        { label: "Weekly", used_pct: 62, window_mins: 300, resets_at: Date.now() + 15121000 },
      ],
    },
    {
      account_id: "two",
      provider: "codex",
      windows: [{ label: "Session", used_pct: 84 }],
    },
  ];
  const open = () => {};
  // Changed expectation: a plan's reading is what is left (Weekly 62% used is 38% left), the primary number wherever a
  // plan limit shows. Context stays how full the window is: it is no plan's quota.
  const rail = renderToStaticMarkup(<Quota limits={limits} open={open} />);
  assert.match(rail, /aria-label="Usage[^"]*Session 100% left[^"]*Weekly 38% left/);
  assert.match(rail, /Session 16% left/);
  assert.doesNotMatch(rail, /% used/);
  assert.doesNotMatch(rail, /tokens/i);
  const footer = renderToStaticMarkup(
    <Footer
      limits={limits}
      provider="claude"
      detail={{ context_used: 25, context_max: 100 }}
      open={open}
    />,
  );
  assert.match(footer, /Context 25%/);
  // Each button now carries its own reading and accessible description.
  assert.match(footer, /class="footMeters"[^>]*data-provider="claude"[^>]*aria-label="[^"]*Claude[^"]*Weekly 38% left/);
  assert.match(footer, /class="footMeters context"[^>]*aria-label="Context 25%/);
  assert.match(footer, /<span class="gaugeReading">38% left<\/span>/);
  assert.match(footer, /<span class="gaugeReading"><span>Context<\/span>25%<\/span>/);
  assert.deepEqual([...footer.matchAll(/--fill:(\d+)%/g)].map(m => m[1]), ["38", "25"]);
  assert.match(footer, /Claude[^]*?38% left[^]*?4h 12m[^]*?Context[^]*?25%[^]*?25 \/ 100/);
  assert.match(rule(".gaugeReading"), /white-space: nowrap;/, "the reading never wraps");
  assert.doesNotMatch(footer, /usageRing|solidBar/);
  // The underline carries the reading without a surrounding box.
  // Changed expectation: the strip read at 11px, the smallest type in the window, under the one place a person looks
  // while writing; the branch, what is left and the context now read at 12px, the size of every other quiet line.
  assert.match(rule("footer"), /font-size: var\(--f12\);/);
  assert.match(rule("footer > button"), /font: 400 var\(--f12\)\/1\.3 var\(--sans\)/);
  assert.match(rule("footer > button"), /border-radius: var\(--r-xs\)/);
  assert.match(rule("footer > button:not(:disabled):is(:hover, :focus-visible)"), /background: var\(--s1\)/);
  assert.doesNotMatch(css, /footer \.branch\s*\{[^}]*font:/);
  assert.equal(px(rule(".gaugeFill"), "height"), 1);
  assert.doesNotMatch(rule(".gaugeFill"), /opacity:/, "the one-pixel meter needs the full foreground colour");
  assert.match(rule(".gaugeFill"), /width: var\(--fill\)/);
  assert.match(rule("footer .footMeters"), /background: transparent/);
  assert.match(rule("footer .footMeters"), /border: 0/);
  assert.match(rule(".gaugeReading"), /justify-content: center/);
  // Even pace on a bar of what is left: 16% of the window gone leaves 84%.
  assert.match(footer, /class="gaugePace" style="left:8[34]\.\d+%"/);
  assert.match(rule(".gaugePace"), /1px dotted/);
  assert.match(rule(".gaugeFill"), /color-mix\(in srgb, var\(--t2\) 90%/);
  assert.match(rule(".footMeters.context"), /--quota: var\(--mark-azure\)/);
  assert.match(css, /\.footMeters\[data-provider="claude"\],[^}]*--quota: var\(--u0\)/);
  assert.match(css, /\.footMeters\[data-provider="codex"\],[^}]*--quota: var\(--add-text\)/);
  const unavailable = renderToStaticMarkup(<Footer limits={[]} open={open} />);
  assert.doesNotMatch(unavailable, /gaugeFill|gaugePace|0%/);
  const custom = renderToStaticMarkup(<Footer limits={[]} provider="claude" open={open}
    detail={{ context_max: 200000, context_used: 36000, context_compact: 150000 }} />);
  assert.match(custom, /class="mark" style="left:75%"/);
  assert.match(custom, /36k \/ 200k/);
  assert.doesNotMatch(footer, /class="meter"|quotaGrid/);
  assert.doesNotMatch(footer, /16% left/, "the footer reads only its own provider");
  const unknown = renderToStaticMarkup(<Quota limits={[]} open={open} />);
  assert.match(unknown, /unavailable/i);
  assert.doesNotMatch(unknown, /0%/);
});

test("only live replies and unfinished steps carry motion", () => {
  for (const live of [true, false]) {
    const reply = renderToStaticMarkup(<Message user={false} text="Streaming" streaming={live} />);
    const steps = renderToStaticMarkup(<Steps rows={["Reading"]} seconds={3} active={live} />);
    assert.equal(reply.includes("streaming"), live);
    assert.equal(steps.includes("shimmer"), live);
    assert.equal(steps.includes("Worked for"), !live);
  }
});

test("a streaming reply re-parses only its last block, and its blocks draw what the whole reply draws", async () => {
  const { blocks, createBlockParser, default: Reply } = await import("../src/markdown");
  const Markdown = (await import("react-markdown")).default;
  const gfm = (await import("remark-gfm")).default;
  const whole = (text: string) =>
    renderToStaticMarkup(<Markdown skipHtml remarkPlugins={[gfm]} components={{
      pre: ({ children }) => <div className="code"><pre>{children}</pre></div>,
      a: ({ href, children }) => <a href={href} title={href}>{children}</a>,
    }}>{text}</Markdown>);
  const samples = [
    "Intro with **bold** and `code`.\n\n## Part 1\n\n- one\n- two\n\n- loose three\n\n1. first\n\n2. second\n\nAfter the list.",
    "```ts\nconst a = 1\n\n\nconst b = 2\n```\n\nText after the fence.\n\n~~~\nx\n\ny\n~~~",
    "Para\n\n    indented code\n\n    more indented\n\n> quote one\n\n> quote two\n\n|A|B|\n|-|-|\n|1|2|",
    "See [the docs][d] here.\n\nMore text.\n\n[d]: https://example.com",
    "- item\n\n  continued in the item\n\nNext paragraph\n* * *\nEnd",
  ];
  const parse = createBlockParser();
  for (const text of samples) {
    for (let n = 0; n <= text.length; n++) {
      const partial = text.slice(0, n);
      assert.deepEqual(parse(partial), blocks(partial));
    }
    // The copy button aside, the only difference is the newline text between two top-level blocks, which draws nothing.
    const strip = (h: string) => h.replace(/<button[^>]*>.*?<\/button>/g, "").replace(/>\n</g, "><");
    assert.equal(strip(renderToStaticMarkup(<Reply text={text} />)), strip(whole(text)), text);
  }
  // While a reply streams, every block but the last is the same string from one frame to the next.
  const reply = samples[0] + "\n\n" + samples[1];
  let last: string[] = [];
  for (let n = 1; n <= reply.length; n++) {
    const now = blocks(reply.slice(0, n));
    for (let k = 0; k < Math.min(last.length, now.length) - 1; k++) assert.equal(now[k], last[k]);
    last = now;
  }
  assert.equal(last.length, 6, "the reply splits into its blocks");
});

test("the address bar adds the scheme a person would mean", () => {
  assert.equal(browserUrl("localhost:4321"), "http://localhost:4321");
  assert.equal(browserUrl("127.0.0.1:8080/docs"), "http://127.0.0.1:8080/docs");
  assert.equal(browserUrl(":3000"), "http://localhost:3000");
  assert.equal(browserUrl("5173"), "http://localhost:5173");
  assert.equal(browserUrl("192.168.1.20:8000"), "http://192.168.1.20:8000");
  assert.equal(browserUrl("example.com/a"), "https://example.com/a");
  assert.equal(browserUrl("http://example.com"), "http://example.com");
  assert.equal(browserUrl("  "), "");
});

test("a picture a step read resolves to a local file and never to a network share", () => {
  assert.equal(fileUrl("C:\\Users\\me\\imgs\\s 0.png"), "file:///C:/Users/me/imgs/s%200.png");
  assert.equal(fileUrl("imgs/a#chart.png", "C:\\proj\\app"), "file:///C:/proj/app/imgs/a%23chart.png");
  assert.equal(fileUrl("/tmp/pic.png"), "file:///tmp/pic.png");
  assert.equal(fileUrl("\\\\server\\share\\x.png"), undefined);
  assert.equal(fileUrl("//server/share/x.png", "C:/p"), undefined);
  assert.equal(fileUrl("relative.png"), undefined);
  const live = renderToStaticMarkup(<Steps rows={["Read  imgs/s0.png"]} seconds={1} active root="C:/site" />);
  assert.match(live, /<img class="stepPicture" src="file:\/\/\/C:\/site\/imgs\/s0.png"/);
  const text = renderToStaticMarkup(<Steps rows={["Read  notes.md"]} seconds={1} active root="C:/site" />);
  assert.doesNotMatch(text, /<img/);
});

// Completed commands have a separate disclosure from reads. Errors must still break either group.
test("reads and commands have separate counted lines while edits and failures stand alone", () => {
  const steps = group(["Read  a.ts", "Searched  src", "Read  b.ts", "Read  c.ts", "Ran  npm test", "Ran  npm run build",
    "Edited  a.ts  +2 -1", "Edited  b.ts  +1 -0", "Read  d.ts"].map(parseStep));
  const items = batch(steps);
  assert.deepEqual(items.map((i) => ("steps" in i ? "fold " + i.steps.length : i.verb)),
    ["fold 4", "fold 2", "Edited", "Edited", "Read"], "one read alone keeps its line");
  assert.equal(looked((items[0] as { steps: typeof steps }).steps), "Read 3 files and searched once");
  assert.equal(looked((items[1] as { steps: typeof steps }).steps), "Ran 2 commands");
  const commands = ["Ran  one", "Ran  two", "Ran  three"].map(parseStep);
  commands[1].failed = true;
  assert.deepEqual(batch(commands), commands);
  // A failed read stands alone, and splits the reads around it.
  const failed = batch(group([{ text: "Read  a.ts" }, { text: "Read  gone.ts", failed: true }, { text: "Read  b.ts" }]
    .map((r) => ({ ...parseStep(r.text), failed: r.failed }))));
  assert.equal(failed.length, 3);
  assert.ok(failed.every((i) => !("steps" in i)));
  // A thought never folds into a run of looking.
  assert.equal(batch(group(["Read  a", "Thinking about it.", "Read  b"].map(parseStep))).length, 3);
  const done = renderToStaticMarkup(<Steps rows={[{ text: "Ran  cargo test", failed: true }]} seconds={2} />);
  assert.match(done, /Worked for 2s/);
  assert.equal(stepRows([
    { role: "assistant", kind: "step", body: JSON.stringify({ type: "step", label: "Ran", target: "cargo test", status: "failed" }) },
    { role: "assistant", kind: "step", body: JSON.stringify({ type: "step", label: "Read", target: "a.ts", status: "done" }) },
    { role: "assistant", kind: "error", body: "exit 1" },
  ]).map((r) => typeof r === "string" ? r : r.failed).join(), "true,false,true");
});

test("failed delegation and tool previews fit the row and keep the full error", () => {
  const error = "Antigravity has no model helium. Use one of: " + "gemini-4-neon-high, ".repeat(20).trim();
  for (const label of ["Delegated to antigravity", "Ran"]) {
    const row = renderToStaticMarkup(<Steps active seconds={1}
      rows={[{ text: label + "  " + error + "  " + "W".repeat(35), failed: true }]} />);
    assert.match(row, /data-failed="true" type="button" aria-expanded="false"/);
    assert.ok(row.includes(`<span class="what truncate" title="${error}">${error}</span>`));
  }
  const preview = rule(".steps .what");
  for (const style of ["min-width: 0", "overflow: hidden", "text-overflow: ellipsis", "white-space: nowrap"])
    assert.ok(preview.includes(style), style);
  assert.match(rule(".steps .stepDetail"), /white-space: pre-wrap;\s+overflow-wrap: anywhere/);
  assert.match(rule(".steps .aside:has(.truncate)"), /max-width: 35%/);
});

test("a repeated command is one line with how many of its runs failed", () => {
  const [step] = group([{ text: "Ran  cargo test", failed: true }, { text: "Ran  cargo test" }, { text: "Ran  cargo test" }]
    .map((r) => ({ ...parseStep(r.text), failed: r.failed, failures: r.failed ? 1 : undefined })));
  assert.equal(step.n, 3);
  assert.equal(step.failures, 1);
  const row = renderToStaticMarkup(<Steps rows={["Edited  x  +1 -0", { text: "Ran  cargo test", failed: true },
    "Ran  cargo test", "Ran  cargo test"]} seconds={1} active />);
  assert.match(row, /data-failed="true"/);
  assert.match(row, /<em>3 times<\/em><em class="bad">1 failed<\/em>/);
  assert.match(block(".steps .step[data-failed] .verb,\n.steps .aside .bad"), /color: var\(--del-text\)/);
});

test("large replies window history even in a dozen turns and keep the latest turn and its scroll anchor", () => {
  const draw = (size: number) => {
    const messages = Array.from({ length: 12 }, (_, i) => [
      { id: 2 * i, role: "user", kind: "text", body: "Prompt " + i, created_at: i },
      { id: 2 * i + 1, role: "agent", kind: "text", body: "word ".repeat(size), created_at: i },
    ]).flat();
    return renderToStaticMarkup(
      <thread.Transcript messages={messages} live="" working={false} artifacts={[]} open={() => {}} />,
    );
  };
  const short = draw(1), long = draw(500);
  assert.match(short, /Prompt 0</);
  assert.doesNotMatch(short, /longList/);
  assert.ok(long.includes("longList") && !long.includes("Prompt 0<"));
  assert.match(long, /data-turn="22"/);
  assert.match(long, /Prompt 11</);
});

test("a turn of thousands of steps draws only the lines in view, in a list of its full height", () => {
  const rows = Array.from({ length: 400 }, (_, i) => (i % 2 ? "Ran  step " + i : "Edited  f" + i + ".ts  +1 -0"));
  const html = renderToStaticMarkup(<Steps rows={rows} seconds={600} />);
  assert.match(html, /Worked for 10m 0s/);
  assert.ok(VIRTUAL_AFTER <= 100);
  assert.match(block(".longList"), /height: var\(--total\)/);
  assert.match(block(".longList > .longRow"), /transform: translateY\(var\(--at\)\)/);
});

test("a long run's Traces draw only the lines in view, in a timeline of its full height; a short run draws them all", async () => {
  const row = (id: number, kind: string, body: string, at: number) =>
    ({ id, kind, role: kind === "user" ? "user" : "assistant", body, created_at: at });
  const run = (steps: number) =>
    [row(1, "user", "Fix it", 0), ...Array.from({ length: steps }, (_, i) => row(i + 2, "step", "Ran  step " + i, 1000 + 100 * i))];
  const spans = (html: string) => html.match(/<details class="span"/g)?.length ?? 0;
  const short = renderToStaticMarkup(<bench.Traces rows={run(5)} />);
  assert.match(short, /<div class="traceList"><div class="traceHead">/);
  assert.equal(spans(short), 5);
  const { loadVirtual } = await import("../src/message");
  const long = run(400);
  const early = renderToStaticMarkup(<bench.Traces rows={long} />);
  assert.ok(spans(early) < VIRTUAL_AFTER, "before the virtualizer is in, the first lines only: " + spans(early));
  await loadVirtual();
  const html = renderToStaticMarkup(<bench.Traces rows={long} />);
  assert.match(html, /<div class="traceList longList" style="--total:10426px">/, "the turn's head and 400 spans at 26px");
  assert.ok(spans(html) < VIRTUAL_AFTER, "no more lines than are in view: " + spans(html));
});

test("a live thought streams its latest words under the line", () => {
  const html = renderToStaticMarkup(<Steps rows={["Weighing the layout.\n\nThe overview should dock below."]} seconds={2} active />);
  assert.match(html, /class="liveThought">Weighing the layout\.\n\nThe overview should dock below\.</);
  assert.match(html, /shimmer/);
});

test("a trace span lasts until the next one in its turn", () => {
  const row = (id: number, kind: string, body: string, at: number) => ({ id, kind, role: kind === "user" ? "user" : "assistant", body, created_at: at });
  const [g] = traceGroups([
    row(1, "user", "Fix it", 1000),
    row(2, "step", "Ran  npm test", 1500),
    row(3, "error", "exit 1", 4000),
    row(4, "text", "Done.", 6000),
  ]);
  assert.deepEqual(g.spans.map((s) => [s.label, s.at, s.end, !!s.error]), [
    ["Ran", 1500, 4000, false],
    ["Error", 4000, 6000, true],
    ["Reply", 6000, 6000, false],
  ]);
});

test("a web link in a reply keeps its address for the Browser tool", () => {
  const html = renderToStaticMarkup(<Message user={false} text="The dev server is running at http://localhost:4321." />);
  assert.match(html, /<a href="http:\/\/localhost:4321" title="http:\/\/localhost:4321">http:\/\/localhost:4321<\/a>/);
});

const none = () => {};
const access = {
  provider: "claude",
  selected: "plan",
  default: "default",
  modes: [
    { id: "default", label: "Ask", detail: "Asks before it edits or runs anything", kind: "ask" },
    { id: "plan", label: "Plan", detail: "Reads and plans, changes nothing", kind: "plan" },
    { id: "bypassPermissions", label: "Bypass", detail: "Never asks", kind: "full" },
  ],
};

test("the chat lists a thread's files only when it has a folder, and rereads them only when something could change them", () => {
  const at = (o: Partial<Parameters<typeof app.fileListing>[0]>) =>
    app.fileListing({ thread: "7", workspace: "/w", project: "/p", picking: false, changed: 0, ...o });
  assert.ok(at({}), "a thread with a folder lists its files");
  assert.equal(at({ workspace: "" }), null, "a folderless thread is never asked for files");
  assert.equal(at({ workspace: "", picking: true }), null);
  assert.ok(at({ thread: undefined, workspace: undefined, picking: true }), "Search or @ lists the project's files");
  assert.equal(at({ thread: undefined, workspace: undefined }), null);
  // The read key moves with the folder, a picker opening and the count of changed files, and with nothing else.
  assert.equal(at({}), at({}));
  for (const moved of [{ workspace: "/v" }, { picking: true }, { changed: 1 }, { thread: "8" }])
    assert.notEqual(at(moved), at({}), JSON.stringify(moved));
  // A reread that lists the same files keeps the first list, so the chips' index is built once.
  const first = ["a.ts", "b.ts"];
  assert.equal(app.steadyList(first, ["a.ts", "b.ts"]), first);
  const next = ["a.ts", "c.ts"];
  assert.equal(app.steadyList(first, next), next);
  assert.equal(app.steadyList(undefined, next), next);
  assert.equal(app.steadyList(first, undefined), undefined);
  // The files read never follows the global revision, which ticks on every event of a live run.
  const main = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  // A guest of a shared coding thread lists the host's files the same way, through the session (via).
  assert.match(main, /useQuery<string\[\]>\(listing \? via\("files", scope\) : "", scope, listed\.current\.n\)/);
});

test("the permission mode sits beside effort's bolt in the picker, and opens the provider's modes there", () => {
  const head = renderToStaticMarkup(
    <picker.PickHead level="High" model="Opus" mode={access.modes[1]} modes={false} showModes={none} list={none} />,
  );
  assert.match(
    head,
    /^<div class="pickHead"><span class="pickLead"><span class="pickIcon" aria-hidden="true"><svg[^]*?<\/svg><\/span><button[^>]*class="pickMode" data-kind="plan" aria-label="Permissions: Plan" aria-pressed="false"/,
  );
  assert.match(head, /class="modeGlyph" data-kind="plan"/);
  assert.match(head, /title="Plan \(Shift\+Tab\)"/);
  // Reset is off at the recommended level; with no modes (a CLI without them, or a chat) only the bolt shows.
  assert.match(head, /<button class="pickReset"[^>]*disabled=""/);
  const bare = renderToStaticMarkup(<picker.PickHead level="High" model="Opus" modes={false} showModes={none} list={none} />);
  assert.doesNotMatch(bare, /class="pickMode"|Permissions/);
  const slots = renderToStaticMarkup(<picker.ModeSlots access={access} current={access.modes[1]} pick={none} step={none} />);
  assert.match(slots, /^<div class="modeSlots" role="radiogroup" aria-label="Permissions">/);
  assert.deepEqual([...slots.matchAll(/role="radio" data-kind="(\w+)" aria-checked="(\w+)"/g)].map((m) => m[1] + ":" + m[2]),
    ["ask:false", "plan:true", "full:false"]);
  assert.deepEqual([...slots.matchAll(/<span class="truncate">([^<]+)<\/span>/g)].map((m) => m[1]), ["Ask", "Plan", "Bypass"]);
});

test("effort stops name the actual request even when a provider adds a level", () => {
  for (const names of [["Low", "Medium", "High", "X-high", "Max"], ["Minimal", "Low", "Medium", "High", "X-high", "Max", "Ultra"]]) {
    const levels = names.map((name) => name.toLowerCase().replace("-", ""));
    const slider = renderToStaticMarkup(<picker.Effort levels={levels} value="xhigh" pick={none} />);
    assert.deepEqual([...slider.matchAll(/role="radio" aria-checked="\w+" aria-label="([^"]+)"/g)].map((m) => m[1]), names);
    assert.match(slider, /aria-checked="true" aria-label="X-high"/);
    assert.equal(picker.effortKey("End", 0, levels.length), levels.length - 1);
  }
});

test("speed offers Default and only the speeds the model's CLI advertises, each saying what it costs", () => {
  const fast = { id: "fast", name: "Fast", desc: "Faster replies, billed at a higher rate" };
  const rows = renderToStaticMarkup(<picker.Speeds speeds={[fast]} value="" pick={none} />);
  assert.match(rows, /role="radiogroup" aria-label="Speed"/);
  assert.deepEqual([...rows.matchAll(/role="radio" aria-checked="(true|false)"/g)].map((m) => m[1]), ["true", "false"]);
  assert.match(rows, />Default<\/span>/);
  assert.match(rows, />Fast<\/span><small class="truncate">Faster replies, billed at a higher rate<\/small>/);
  const picked = renderToStaticMarkup(<picker.Speeds speeds={[fast]} value="fast" pick={none} />);
  assert.deepEqual([...picked.matchAll(/aria-checked="(true|false)"/g)].map((m) => m[1]), ["false", "true"]);
  // A pick is the model's own: another model, or one whose CLI stopped advertising it, reads as Default.
  const opus = { id: "opus", name: "Opus", efforts: [], speeds: [fast] };
  const sonnet = { id: "sonnet", name: "Sonnet", efforts: [] };
  const claude = { id: "claude", name: "Claude Code", plan: "", models: [opus, sonnet] } as never;
  const defaults = { default: null, efforts: {}, speeds: { "claude/opus": "fast", "claude/sonnet": "fast" } };
  assert.equal(keptSpeed(defaults, claude, opus), "fast");
  assert.equal(keptSpeed(defaults, claude, sonnet), "");
  assert.equal(keptSpeed(undefined, claude, opus), "");
  assert.ok(rule(".menu .speedSlots .item"), "speed rows are menu items");
});

test("the model list shows each provider's plan left once, in its heading, and no bar without a reading", () => {
  const now = Date.now(), hour = 3600000;
  const model = (id: string) => ({ id, name: id, efforts: [] });
  const providers = [
    { id: "claude", name: "Claude Code", plan: "", models: [model("opus"), model("sonnet")] },
    { id: "codex", name: "Codex", plan: "", models: [model("gpt")] },
    { id: "gemini", name: "Gemini", plan: "", models: [model("pro")] },
  ] as never;
  const limits = [
    { provider: "claude", account_id: "work", plan: "Max plan",
      session: { id: "five_hour", label: "5h", used_pct: 38, window_mins: 300, resets_at: now + 2 * hour },
      weekly: { id: "weekly", label: "Weekly", used_pct: 21, window_mins: 10080, resets_at: now + 72 * hour } },
    // Another Claude account is not the one this thread runs on.
    { provider: "claude", account_id: "home", session: { id: "five_hour", used_pct: 90, window_mins: 300, resets_at: now + hour } },
    { provider: "codex", account_id: "c", session: { id: "five_hour", used_pct: 80.4, window_mins: 300, resets_at: now + 4 * hour } },
    // A reading the engine marks unknown is no reading: no bar, never 0%.
    { provider: "gemini", account_id: "g", state: { state: "unknown" },
      session: { id: "five_hour", used_pct: 10, window_mins: 300, resets_at: now + hour } },
  ];
  const sub = (id?: string) => (id === "claude" ? { id: "work", plan: "Max plan" } : undefined);
  const list = renderToStaticMarkup(
    <picker.ModelPicker providers={providers} effort="" selectModel={none} close={none} sub={sub} limits={limits} />,
  );
  const heads = [...list.matchAll(/<h4>([^]*?)<\/h4>/g)].map((m) => m[1]);
  assert.equal(heads.length, 3);
  assert.equal([...list.matchAll(/class="quotaBar"/g)].length, 2, "one bar per provider that reported, never per model");
  assert.doesNotMatch(list.slice(list.indexOf("modelRow")), /<\/h4>[^]*?class="modelRow"[^]*?quotaBar[^]*?<\/button>/);
  // Claude's thread account: its tightest window, 38% used, leaves 62%, behind an even pace (2 of 5 hours left).
  assert.match(heads[0], /^Claude Code<small>Max plan<\/small><span class="planLeft is-under" title="5h: 62% left\. Behind pace">/);
  assert.match(heads[0], /<span class="quotaBar" data-provider="claude" role="meter"[^>]*aria-valuenow="62"/);
  assert.match(heads[0], /--fill:0\.62/);
  assert.match(heads[0], /<b class="quotaPace" style="left:(40|39\.99\d*)%" title="Even pace leaves 40%"/);
  assert.match(heads[0], /<span class="planLeftFigure">62% left<\/span>/);
  // Codex runs ahead of pace: the figure turns amber.
  assert.match(heads[1], /class="planLeft is-ahead"[^]*data-provider="codex"[^]*>20% left</);
  assert.doesNotMatch(heads[2], /planLeft|quotaBar/);
  // On another computer the plans are that computer's: no bar from this one's readings.
  const away = renderToStaticMarkup(
    <picker.ModelPicker providers={providers} effort="" selectModel={none} close={none} sub={sub} />,
  );
  assert.doesNotMatch(away, /planLeft|quotaBar/);
  assert.match(rule(".planLeft .quotaBar"), /width: 56px/);
  assert.match(css, /\.planLeft:is\(\.is-ahead, \.is-out\) \.planLeftFigure \{\n\s*color: var\(--warn\);/);
});

test("a Run on row says whether the computer is online, what runs there now and how much of its memory is in use", () => {
  const now = new Date(2026, 11, 20, 18, 0).getTime();
  const caps = (total: number, free: number) => ({ os: "linux", ram_total_mb: total, ram_free_mb: free });
  const row = (machine: any, more: Record<string, unknown> = {}) =>
    renderToStaticMarkup(<picker.ComputerRow label={machine.name} machine={machine} now={now} {...more} />);
  const work = { thread_id: "t1", title: "Review PR #482", status: "Working", pilot: null };
  const birch = row({ name: "Birch", online: true, capabilities: caps(16384, 9830), running: [work] }, { live: true });
  assert.match(birch, /<small class="truncate"><span class="computerLine"><span class="computerState online">Online<\/span>/);
  // What runs there: a live Ring and the thread's title.
  assert.match(birch, /<span class="computerRun"><span class="spin spn-ring"[^]*?<span class="truncate">Review PR #482<\/span><\/span>/);
  // Its memory: the reading over a neutral bar, never a provider's colour.
  assert.match(birch, /<span class="computerMemory" title="Memory in use"><span>6\.4 of 16 GB<\/span><span class="memoryBar" style="--fill:0\.4"><i><\/i><\/span><\/span>/);
  assert.doesNotMatch(birch, /data-provider|disabled/);
  // A Ring moves only where the menu lets it: past three live ones, and for a run not working, it rests.
  assert.match(row({ name: "Birch", online: true, running: [work] }), /<span class="spin rest"/);
  assert.match(row({ name: "Birch", online: true, running: [{ ...work, status: "Waiting" }] }, { live: true }), /<span class="spin rest"/);
  // A second run reads as a count beside the first.
  assert.match(row({ name: "Birch", online: true, running: [work, { ...work, title: "Docs" }] }), />Review PR #482<\/span><span>\+1<\/span>/);
  // Past 85% in use the reading and its bar turn amber.
  const busy = row({ name: "Build box", online: true, capabilities: caps(65536, 5734), running: [] });
  assert.match(busy, /<span class="computerMemory" title="Memory in use, nearly full" data-warn="true"><span>58\.4 of 64 GB<\/span>/);
  assert.match(busy, /<span>Nothing running<\/span>/);
  // A computer that never sent its total, or sent no card, shows no bar: never a guessed reading. Not knowing what
  // runs there says nothing about it.
  for (const capabilities of [{ os: "linux", ram_free_mb: 2048 }, { os: "linux", ram_total_mb: 16384, ram_free_mb: 0 }, null]) {
    const older = row({ name: "Elm", online: true, capabilities });
    assert.doesNotMatch(older, /computerMemory|memoryBar|Nothing running/);
    assert.match(older, />Online<\/span><\/span><\/small>/);
  }
  // Offline: still listed, dimmed by being disabled, cannot be chosen, and no stale memory reading.
  const pine = row({ name: "Pine", online: false, seen_at: now - 3 * 3600000, capabilities: caps(32768, 30000) });
  assert.match(pine, /<button type="button" class="item" aria-label="Pine" disabled=""/);
  assert.match(pine, /<span class="computerState">Offline since 3:00 PM<\/span><\/span>/);
  assert.doesNotMatch(pine, /Online|computerMemory|Nothing running/);
  // A row that must say which checkout, or why it cannot be chosen, says that in place of its state.
  const path = row({ name: "Birch", online: true, capabilities: caps(16384, 9830), running: [work] }, { hint: "D:/Work/checkout" });
  assert.match(path, /<small class="truncate">D:\/Work\/checkout<\/small>/);
  assert.doesNotMatch(path, /computerLine/);
  assert.match(path, /6\.4 of 16 GB/);
  assert.match(rule(".computerState.online"), /color: var\(--add-text\);/);
  assert.match(rule(".memoryBar"), /height: 4px;/);
  assert.match(rule(".memoryBar > i"), /background: var\(--t2\);/);
  assert.match(rule(".computerMemory[data-warn] .memoryBar > i"), /background: var\(--warn\);/);
  // The chosen row's check takes its place at the end, so the other rows keep that room and the bars line up.
  assert.match(rule(".computers .item:not([data-current]) > .computerMemory"), /margin-right: 24px;/);
});

test("the effort slider is a tall pill track under a round knob that overhangs it above and below", () => {
  const slider = renderToStaticMarkup(<picker.Effort levels={["low", "medium", "high"]} value="medium" pick={none} />);
  assert.match(slider, /role="radiogroup" aria-label="Effort"/);
  assert.match(slider, /--i:1;--n:3/);
  assert.equal([...slider.matchAll(/role="radio"/g)].length, 3);
  assert.match(slider, /<span class="knob" aria-hidden="true"><\/span>/);
  const track = rule(".effortTrack");
  const [height, knob] = [px(track, "height"), px(track, "--knob-size")];
  assert.ok(height >= 26 && height <= 28, "track " + height);
  assert.ok(knob >= 32 && knob <= 34 && knob > height, "knob " + knob);
});

test("the effort slider glides on the compositor under one fade and an even, quiet ripple of dots, the same at every level", () => {
  // Choppy: the knob moved by `left` and the fill by `width`, a layout per frame and per pointer move.
  const levels = ["low", "medium", "high", "xhigh", "max"];
  // Every level looks the same but for how far the fill reaches: no level carries a look of its own.
  for (const value of levels)
    assert.doesNotMatch(renderToStaticMarkup(<picker.Effort levels={levels} value={value} pick={none} />), /data-tone/);
  assert.doesNotMatch(css, /data-tone/);
  const slider = renderToStaticMarkup(<picker.Effort levels={levels} value="high" pick={none} />);
  assert.match(slider, /<span class="fill" aria-hidden="true"><i><\/i><\/span>/);
  // A press reads its stop from where the knob's centre rests, half a knob in from each end of a 300px track.
  const knob = px(rule(".effortTrack"), "--knob-size");
  const centre = (i: number) => knob / 2 + ((300 - knob) * i) / (levels.length - 1);
  assert.deepEqual(levels.map((_, i) => Math.round(picker.effortStop(20 + centre(i), 20, 300, knob, levels.length))), [0, 1, 2, 3, 4]);
  assert.equal(picker.effortStop(0, 20, 300, knob, 5), 0);
  assert.equal(picker.effortStop(999, 20, 300, knob, 5), 4);
  assert.match(css, /\n  --settle: cubic-bezier\(0\.22, 1, 0\.36, 1\);/);
  const layers = [".effortTrack .knob", ".effortTrack .fill > i", ".effortTrack .fill > i::before", ".effortTrack .fill > i::after"];
  for (const selector of layers) {
    const block = rule(selector);
    assert.match(block, /\n\s*transform: translateX?\(/, selector);
    // Too quick: --settle leaves at four and a half times its average speed, so a landing read as a snap. The
    // critically damped spring leaves at under one and a half and still never overshoots.
    assert.match(block, /\n\s*transition: transform var\(--t-sheet\) var\(--soft\)/, selector);
    assert.doesNotMatch(block, /--settle|--spring/, selector);
    assert.doesNotMatch(block, /\n\s*(left|width|right|margin-left):[^;]*--at/, selector + " never lays out per frame");
  }
  // Pressed, the knob keeps its size: a scale that switched on with no glide was a twitch on every press.
  assert.doesNotMatch(css, /\.effortTrack\[data-drag\][^{]*\{[^}]*scale\(/);
  assert.doesNotMatch(rule(".effortTrack .knob"), /scale\(/);
  // With reduced motion the global prefers-reduced-motion rule cuts all transitions and animations (including the slider layers and ripple).
  const reduce = css.match(/@media \(prefers-reduced-motion: reduce\) \{\n((?:  .*\n|\n)*?)\}/g)?.find((m) => m.includes("*, *::before, *::after"));
  assert.ok(reduce, "global reduced-motion rule covers slider transitions and ripple");
  assert.match(reduce, /transition: none !important;/);
  assert.match(reduce, /animation: none !important;/);
  // Nothing slides past the track's ends: the knob is the round knob itself, one knob wide, and slides by the track's
  // own width (container units), so a stop that takes focus never scrolls the picker sideways under the pointer.
  assert.match(rule(".effortTrack"), /\n\s*container-type: inline-size;/);
  const knobLayer = rule(".effortTrack .knob");
  assert.match(knobLayer, /\n\s*width: var\(--knob-size\);\n\s*height: var\(--knob-size\);\n\s*border-radius: 50%;/);
  assert.match(knobLayer, /\n\s*transform: translate\(calc\(\(100cqw - var\(--dot\)\) \* var\(--at\)\), -50%\);/);
  assert.match(rule(".effortTrack .fill"), /\n\s*overflow: hidden;/);
  // A drag follows the pointer 1:1: every layer drops its glide, each named on its own (a pseudo-element inside :is()
  // voids the whole rule).
  for (const selector of layers)
    assert.match(css, new RegExp("\\.effortTrack\\[data-drag\\] " + selector.slice(".effortTrack ".length).replace(/[.>:()]/g, (c) => "\\" + c) + "[,\\s]"), selector);
  assert.doesNotMatch(css, /:is\([^)]*::/, "no pseudo-element inside :is()");
  // One fade at every level, fixed to the track and revealed as effort rises: rose into violet into indigo, never an
  // orange or a red.
  assert.match(rule(".effortTrack .fill > i::before"),
    /\n\s*background: linear-gradient\(in oklch 90deg, var\(--effort-start\), var\(--effort-mid\) 60%, var\(--effort-end\)\);/);
  assert.match(css, /\n  --effort-start: var\(--mark-rose\);\n  --effort-mid: var\(--mark-violet\);\n  --effort-end: var\(--mark-indigo\);/);
  const sliderCss = css.slice(css.indexOf("\n.effortTrack {"), css.indexOf("\n.menu .effortTrack button {"));
  assert.doesNotMatch(sliderCss, /ember|amber|--warn|--del|--bad|--effort-(low|medium|high|max)/, "no orange or red on the slider");
  // The grain is an even grid of small round dots, one every three cells on whole device pixels, in the surface's own
  // ink. Ripples roll through it by easing each dot's strength between a faint trough and a soft crest: no dot
  // switches on or off, so no wave has a ragged edge, and the dots never stand out from the fill.
  // Changed expectation: the dots and the ripple were the track's own rule (a --dots mask over a ripple of the ground).
  // The track now draws the app's one grain (theme.css "The grain", worked out dot by dot in grain.test.tsx): its dots
  // drawn in the ground at 34%, every one lit, and its ripple a mask that eases them. The same promises are read from
  // the rules the track shares with .grain.
  assert.doesNotMatch(css, /--bayer|contrast\(|--crest/);
  assert.match(css, /\n  --dots: radial-gradient\(circle at center, black calc\(0\.6 \* var\(--cell\)\), transparent calc\(1\.1 \* var\(--cell\)\)\);/);
  const grainLayer = rule(".effortTrack .fill > i::after");
  assert.match(grainLayer, /\n\s*--pitch: 3;\n\s*--amount: 0\.5;\n\s*--ink: color-mix\(in srgb, var\(--bg\) 34%, transparent\);/);
  const shared = [...css.matchAll(/\n\.effortTrack \.fill > i::after,\n\.grain(?:\[data-running\])? \{\n([^}]*)\n\}/g)].map((m) => m[1]).join("\n");
  assert.match(shared, /\n\s*--span: calc\(var\(--pitch\) \* var\(--cell\)\);/);
  assert.match(shared, /\n\s*background-size: calc\(4 \* var\(--span\)\) calc\(4 \* var\(--span\)\);/);
  const wave = shared.match(/\n\s*mask-image: repeating-radial-gradient\(circle at [^,]+, (.+)\);/)![1];
  const depth = Function("return " + grainLayer.match(/\n\s*--depth: calc\(([\d\s/]+)\);/)![1])();
  const strengths = [...wave.matchAll(/(?:black|color-mix\(in srgb, black calc\(((?:[^()]|\([^()]*\))*)\), transparent\)) (?:var|calc)\(/g)]
    .map((m) => Math.round(34 * (m[1] ? Function("return " + m[1].replace(/var\(--depth\)/g, String(depth)).replace(/%/g, " / 100"))() : 1)));
  assert.ok(strengths.length >= 3, wave);
  const [trough, crest] = [Math.min(...strengths), Math.max(...strengths)];
  assert.ok(trough > 0, "the grid never vanishes in a trough");
  assert.ok(crest <= 40, "a crest stays soft: " + crest + "%");
  assert.match(shared, /\n\s*animation: ripple [\d.]+s linear infinite;/);
  assert.match(css, /@keyframes ripple \{\n  to \{\n    --ripple: 24px;/);
  assert.doesNotMatch(grainLayer + shared, /filter|blend/);
  // Crisp at any scale: a dot is a whole number of device pixels, and the fill rests on whole pixels.
  assert.deepEqual([1, 1.25, 1.5, 2, 3].map(app.ditherCell), ["1px", "0.8px", "1.3333px", "1px", "1px"]);
  for (const selector of [".effortTrack .fill > i", ".effortTrack .fill > i::before", ".effortTrack .fill > i::after"])
    assert.match(rule(selector), /\n\s*transform: translateX\(round\(to-zero, /, selector);
});

// A track 300px wide at x 20 with a 34px knob and five stops: stop `s` rests at x(s), 66.5px apart.
const effortTrack = () => {
  const slid: string[] = [];
  const near: (number | undefined)[] = [];
  const frames: ((t: number) => void)[] = [];
  const box = { measured: 0, dragging: false, now: 0 };
  const track = {
    getBoundingClientRect: () => (box.measured++, { left: 20, width: 300 }),
    style: { setProperty: (name: string, value: string) => void slid.push(name + "=" + value) },
    toggleAttribute: (name: string, on: boolean) => (assert.equal(name, "data-drag"), (box.dragging = on)),
  };
  const drag = picker.effortDrag((stop) => near.push(stop), (f) => frames.push(f));
  // Runs the frames that are due, `n` at a time `ms` apart.
  const pump = (n = 1, ms = 16) => {
    for (let k = 0; k < n; k++) frames.splice(0).forEach((f) => f((box.now += ms)));
  };
  const i = () => Number(slid.at(-1)!.slice("--i=".length));
  return { slid, near, frames, box, track, drag, pump, i, x: (s: number) => 20 + 17 + 66.5 * s };
};

test("a drag of the effort knob measures the track once and slides it one frame at a time, eased toward the pointer", () => {
  // Jittery at 120Hz: every pointer move read the track's box and style (a forced layout) and re-rendered the slider.
  // Then every move wrote --i and the knob tracked the hand's tremor 1:1, and a press teleported the knob.
  const { slid, near, frames, box, track, drag, pump, i, x } = effortTrack();
  drag.down(track, x(4), 5, 34, 0);
  assert.equal(box.measured, 1, "measured once, on the press");
  assert.ok(box.dragging, "the drag turns the CSS glide off at once");
  for (let px = x(4); px > x(4) - 6; px -= 0.5) drag.move(px);
  assert.equal(slid.length, 0, "moves only aim: nothing is written until a frame");
  assert.equal(frames.length, 1, "many moves in a frame queue one frame");
  pump();
  assert.equal(slid.length, 1, "one write per frame");
  assert.ok(i() > 0.5 && i() < 3, "a press far from the knob glides there, never jumps: " + i());
  const seen = [i()];
  for (let k = 0; k < 6; k++) pump(), seen.push(i());
  assert.ok(seen.every((v, k) => k === 0 || v > seen[k - 1]), "it eases toward the pointer and never past it: " + seen);
  pump(40);
  assert.ok(Math.abs(i() - (4 - 5.5 / 66.5)) < 0.003, "it catches the pointer: " + i());
  assert.equal(frames.length, 0, "and stops asking for frames once it has");
  assert.deepEqual(near, [4], "the lit stop is told once, when it changes");
  assert.equal(box.measured, 1);
  assert.equal(drag.up(), 4, "let go, it lands on the lit stop");
  assert.equal(slid.at(-1), "--i=4");
  assert.equal(box.dragging, false, "the glide comes back for the landing");
  assert.equal(near.at(-1), undefined, "and the drag is over");
  const after = slid.length;
  drag.move(60);
  pump(3);
  assert.equal(slid.length, after, "a move with no press does nothing");
  assert.equal(drag.up(), undefined);
});

test("the effort knob's lit stop changes only past the midpoint, so a hand resting there never flickers it", () => {
  const { slid, near, track, drag, pump, x } = effortTrack();
  drag.down(track, x(1), 5, 34, 1);
  // A hand resting on the midpoint between medium and high trembles a few pixels either side of it.
  const mid = (x(1) + x(2)) / 2;
  for (let k = 0; k < 400; k++) drag.move(mid + 5 * Math.sin(k * 1.7)), k % 4 || pump();
  assert.deepEqual(near, [], "no flicker at the midpoint");
  drag.move(x(1.65));
  assert.deepEqual(near, [2], "well past it, the next stop lights");
  for (let k = 0; k < 400; k++) drag.move(mid + 5 * Math.sin(k * 1.3)), k % 4 || pump();
  assert.deepEqual(near, [2], "and stays lit back at the midpoint");
  drag.move(x(1.35));
  assert.deepEqual(near, [2, 1], "well back, the first one lights again");
  pump(40);
  assert.equal(drag.up(), 1);
  assert.equal(slid.at(-1), "--i=1", "the knob lands on the stop that was lit");
  // A frame queued before the release writes nothing after it.
  drag.down(track, x(3), 5, 34, 1);
  const before = slid.length;
  assert.equal(drag.up(), 3);
  pump(3);
  assert.equal(slid.length, before + 1, "only the landing is written");
});

test("a click, a drag and a cancel each land the effort knob on the right stop", () => {
  const { slid, near, box, track, drag, pump, i, x } = effortTrack();
  // A quick click lands on the stop clicked, though the eased knob has not reached it yet.
  drag.down(track, x(3), 5, 34, 0);
  pump();
  assert.ok(i() < 3);
  assert.equal(drag.up(), 3, "a click on high picks high");
  assert.equal(slid.at(-1), "--i=3");
  // A slow drag from medium to the last stop picks the last stop.
  drag.down(track, x(1), 5, 34, 1);
  for (let px = x(1); px <= x(4) + 30; px += 2) drag.move(px), pump();
  assert.equal(drag.up(), 4, "dragged to max, max");
  // Past either end the knob stays on the track.
  drag.down(track, -200, 5, 34, 2);
  pump(40);
  assert.equal(i(), 0);
  assert.equal(drag.up(), 0);
  // A cancelled drag goes back to the level it had, with the glide back on.
  drag.down(track, x(4), 5, 34, 1);
  pump(2);
  drag.cancel(1);
  assert.equal(slid.at(-1), "--i=1");
  assert.equal(box.dragging, false);
  assert.equal(near.at(-1), undefined);
  assert.equal(box.measured, 4);
});

test("the effort knob's ease is the same at any frame rate, and reduced motion follows the pointer exactly", () => {
  // What is left of the way to the pointer 48ms after the first frame.
  const left = (ms: number) => {
    const t = effortTrack();
    t.drag.down(t.track, t.x(4), 5, 34, 0);
    t.pump(1, ms);
    const first = t.i();
    t.pump(48 / ms, ms);
    return (4 - t.i()) / (4 - first);
  };
  assert.ok(left(16) > 0.2 && left(16) < 0.6, "48ms in, part of the way is still to go: " + left(16));
  assert.ok(Math.abs(left(16) - left(8)) < 0.001, "60Hz " + left(16) + " and 120Hz " + left(8) + " are as far along");
  assert.ok(Math.abs(left(16) - left(4)) < 0.001, "and 240Hz " + left(4));
  const still = effortTrack();
  still.drag.down(still.track, still.x(4), 5, 34, 0, true);
  still.pump();
  assert.equal(still.i(), 4, "with reduced motion the first frame is where the pointer is");
});

test("the effort slider steps by arrow keys, Home and End, and stays inside its stops", () => {
  const keys = ["ArrowRight", "ArrowUp", "ArrowLeft", "ArrowDown", "Home", "End"];
  assert.deepEqual(keys.map((k) => picker.effortKey(k, 2, 5)), [3, 3, 1, 1, 0, 4]);
  assert.deepEqual(keys.map((k) => picker.effortKey(k, 0, 5)), [1, 1, 0, 0, 0, 4]);
  assert.deepEqual(keys.map((k) => picker.effortKey(k, 4, 5)), [4, 4, 3, 3, 0, 4]);
  assert.equal(picker.effortKey("Tab", 2, 5), undefined, "other keys pass through");
  assert.equal(picker.effortKey("a", 2, 5), undefined);
});

test("the effort slider hands its pointer to the drag, with the level it starts from and the reduced-motion setting", () => {
  // At rest the slider carries no drag mark; the drag sets and clears it itself, in the same step as the landing.
  assert.doesNotMatch(renderToStaticMarkup(<picker.Effort levels={["low", "high"]} value="low" pick={none} />), /data-drag/);
  // The slider hands its moves to that drag and keeps layout reads out of them.
  const pickers = readFileSync(new URL("../src/picker.tsx", import.meta.url), "utf8");
  const effort = pickers.slice(pickers.indexOf("export function Effort("), pickers.indexOf("\n// A model and its effort as one choice"));
  const move = effort.slice(effort.indexOf("onPointerMove="), effort.indexOf("onPointerUp="));
  assert.match(move, /drag\.current!\.move\(/);
  assert.doesNotMatch(move, /getBoundingClientRect|getComputedStyle|useState|move\(stop/);
  const press = effort.slice(effort.indexOf("onPointerDown="), effort.indexOf("onPointerMove="));
  assert.match(press, /drag\.current!\.down\([^;]*, at, matchMedia\("\(prefers-reduced-motion: reduce\)"\)\.matches\)/);
  assert.doesNotMatch(effort, /data-drag=/, "React never holds the drag mark, so a landing never waits on a render");
  assert.match(effort, /effortKey\(e\.key, at, levels\.length\)/);
  // Each moving layer keeps its own compositor layer, so a drag never repaints the track.
  for (const selector of [".effortTrack .knob", ".effortTrack .fill > i", ".effortTrack .fill > i::before", ".effortTrack .fill > i::after"])
    assert.match(rule(selector), /\n\s*will-change: transform;/, selector);
});

test("the rail's usage is a ring per plan showing weekly quota before session quota", () => {
  const limits = [
    { account_id: "one", provider: "claude", windows: [{ label: "Session", used_pct: 95 }, { label: "Weekly", used_pct: 62 }] },
    { account_id: "two", provider: "codex", windows: [{ label: "Session", used_pct: 84 }] },
    { account_id: "three", provider: "antigravity", windows: [{ label: "Daily", used_pct: 12.5 }] },
  ];
  const rail = renderToStaticMarkup(<Quota limits={limits} open={none} />);
  assert.doesNotMatch(rail, /class="meter"/);
  assert.doesNotMatch(rail, /railBar/);
  assert.match(rail, /class="railRings"[^>]*aria-hidden="true"/);
  assert.deepEqual([...rail.matchAll(/stroke-dasharray="([\d.]+) 100"/g)].map(m => m[1]), ["38", "16", "88"]);
  assert.deepEqual([...rail.matchAll(/pathLength="100"[^>]*r="(\d+)"/g)].map(m => m[1]), ["16", "11", "6"]);
  const one = renderToStaticMarkup(<Quota limits={limits.slice(1, 2)} open={none} />);
  // All text belongs in the popover or the accessible name, even for a single plan.
  for (const html of [one, rail]) {
    assert.match(html, /<button[^>]*aria-haspopup="dialog"[^>]*><svg[^]*<\/svg><\/button>/);
    assert.doesNotMatch(html, /data-high|railLeft|class="fig"|role="tooltip"/);
  }
  assert.match(one, /aria-label="Usage[^"]*Codex[^"]*Session 16% left/);
  assert.deepEqual([...rail.matchAll(/<g class="usageInk" data-provider="([^"]+)"/g)].map(m => m[1]), ["claude", "codex", "antigravity"]);
  for (const size of ["width", "height"])
    assert.ok(rule(".rail .railRings").includes(size + ": calc(2 * var(--space-12))"));
  assert.match(rule(".railRings circle"), /stroke: var\(--s3\)/);
  assert.match(rule(".railRings [stroke-dasharray]"), /stroke: var\(--quota\)/);
  for (const [selector] of css.matchAll(/\.quotaBar\[data-provider[^\]]*\]/g)) {
    assert.ok(css.includes(selector.replace(".quotaBar", ".usageInk") + ",\n" + selector.replace(".quotaBar", ".footMeters") + ",\n" + selector));
  }
});

test("the rail popover details every account, including those beyond the three rings", () => {
  const now = Date.now();
  const limits = ["claude", "codex", "antigravity", "gemini@local"].map((provider, i) => ({
    account_id: String(i), account_label: "Studio " + i, plan: "Pro", provider,
    state: { state: "fresh", observed_at: now },
    windows: [
      { label: "Session", used_pct: 84, window_mins: 300, resets_at: now + 7220000 },
      { label: "Weekly", used_pct: 20, resets_at: now + 173000000 },
    ],
  }));
  const rail = renderToStaticMarkup(<Quota limits={limits} open={none} />);
  const card = renderToStaticMarkup(<UsageList limits={limits} open={none} rail />);
  const sections = card.split('<section ').slice(1);
  assert.equal(sections.length, limits.length);
  assert.equal(rail.match(/pathLength="100"/g)?.length, 3);
  sections.forEach((section, i) => {
    const provider = limits[i].provider.split("@")[0];
    assert.ok(rail.includes("Studio " + i));
    assert.doesNotMatch(section, /usageInk|<time|Updated |(?:Above|Behind|On) pace|>Resets in /);
    assert.match(section, new RegExp(provider + "[^]*Studio " + i + "[^]*Pro", "i"));
    assert.equal(section.match(/role="meter"/g)?.length, 2);
    assert.equal(section.split('class="quotaBar" data-provider="' + provider + '"').length - 1, 2);
    assert.match(section, /Weekly[^]*80% left[^]*>2d 0h<[^]*Session[^]*16% left[^]*>2h 0m</);
    assert.equal(section.match(/>2d 0h<\/small>/g)?.length, 1);
  });
  assert.match(card, /Open Usage/);
});

test("on macOS the traffic lights sit in a strip of their own above the rail, left of the sidebar's title", () => {
  const main = readFileSync(new URL("../main.cjs", import.meta.url), "utf8");
  const preload = readFileSync(new URL("../preload.cjs", import.meta.url), "utf8");
  assert.match(preload, /platform: process\.platform/);
  assert.equal(app.platformName("darwin"), "macos");
  assert.equal(app.platformName("win32"), "windows");
  assert.equal(app.platformName("linux"), "linux");
  assert.match(main, /titleBarStyle: mac \? "hiddenInset" : "hidden"/);
  const [, x, y] = main.match(/trafficLightPosition: \{ x: (\d+), y: (\d+) \}/)!.map(Number);
  // Three 12px lights 8px apart.
  const [right, bottom] = [x + 3 * 12 + 2 * 8, y + 12];
  const strip = Number(css.match(/\n  --mac-bar: (\d+)px;/)?.[1]);
  assert.ok(strip >= bottom + 12, `the strip (${strip}px) clears the lights (${bottom}px)`);
  assert.match(rule(':root[data-platform="macos"] .rail'), /\n\s*padding-top: var\(--mac-bar\);/);
  assert.match(rule(':root[data-platform="macos"] .rail::before'), /-webkit-app-region: drag;/);
  // Nothing in the strip parts the lights. The rail's 1px border falls between the second and third light, so the
  // strip reaches past it and wears the colour beside it: the sidebar's, or with no sidebar, the window's.
  const edge = px(rule(".rail"), "width") - 1;
  assert.ok(edge > x + 2 * 12 + 8 && edge < x + 2 * 12 + 2 * 8, `control: the border (${edge}px) falls between the lights`);
  const top = rule(':root[data-platform="macos"] .rail::before');
  assert.match(top, /\n\s*inset: 0 -1px auto 0;/, "the drag strip reaches past the rail's divider");
  const bg = (block: string) => block.match(/\n\s*background: (var\(--[\w-]+\));/)?.[1];
  assert.equal(bg(top), bg(rule(".rail,\n.sidebar")), "beside the sidebar the strip is the sidebar's colour");
  const alone = rule(':root[data-platform="macos"] .shell:not(:has(.sidebar)) .rail::before');
  assert.equal(bg(alone), bg(rule("body")), "beside the header the strip is the window's colour");
  // The sidebar's title starts past the lights: the rail, its border, the sidebar's padding and the title's own.
  const [rail, side] = [px(rule(".rail"), "width") + 1, px(rule(".sidebar"), "padding") || 10];
  const title = rail + side + px(rule(':root[data-platform="macos"] .sidebar > .line'), "padding-left");
  assert.ok(title >= right + 12, `the title (${title}px) clears the lights (${right}px)`);
  // With no sidebar the main header's first button clears them too; it keeps no gap for Windows' controls.
  const bare = rule(':root[data-platform="macos"] .shell:not(:has(.sidebar)) header');
  assert.ok(rail + px(bare, "padding-left") >= right + 8, "header " + bare);
  assert.match(rule(':root[data-platform="macos"] header'), /\n\s*padding-right: 12px;/);
  // Windows and Linux keep the rail and header they had: every macOS rule is scoped to it.
  assert.match(rule(".rail"), /\n\s*padding: 10px 0 12px;/);
  assert.match(rule("header"), /\n\s*padding: 0 152px 0 12px;/);
});

test("on macOS the rail draws its divider only below the traffic lights, even if the drag strip is clipped", () => {
  const rail = ':root[data-platform="macos"] .rail';
  assert.match(rule(".rail,\n.sidebar"), /border-right: 1px solid var\(--line\);/);
  assert.match(rule(rail), /border-right: 0;/);
  const divider = rule(rail + "::after");
  assert.match(divider, /position: absolute;/);
  assert.match(divider, /inset: var\(--mac-bar\) 0 0 auto;/);
  assert.match(divider, /border-right: 1px solid var\(--line\);/);
});

test("on macOS the workspace icon clears the strip without shifting the other rail buttons", () => {
  const icon = rule(':root[data-platform="macos"] .rail button.identity');
  assert.match(icon, /margin-top: var\(--space-6\);/);
  assert.match(icon, /margin-bottom: var\(--space-4\);/);
  assert.equal(px(rule(":root"), "--space-6") + px(rule(":root"), "--space-4"), px(rule(".rail button.identity"), "margin-bottom"));
});

test("on macOS the sidebar edge clears the lights while expanding from zero", () => {
  // aria-valuenow already reports the expanded size while the edge is still at the rail.
  const mac = ':root[data-platform="macos"]';
  const edge = rule(`${mac} .split[data-snapping] > .edge,\n${mac} .split > .edge[aria-valuenow="0"]`);
  assert.match(edge, /clip-path: inset\(var\(--mac-bar\) 0 0\);/);
  const strip = rule(`${mac} .shell:has(.split[data-snapping]) .rail::before`);
  assert.match(strip, /right: -28px;/);
  assert.match(strip, /z-index: 5;/);
});

test("on macOS a sidebar folded to nothing leaves the lights' strip as clear as no sidebar does", () => {
  // Folded to 0 px the sidebar stays in the page, so the no-sidebar rules missed it: the panes' 1px edge ran up through
  // the strip between the second and third light, and the header's first button sat under the third. The panels library
  // gives the sidebar's edge the folded size as its aria-valuenow, 0.
  const main = readFileSync(new URL("../main.cjs", import.meta.url), "utf8");
  const x = Number(main.match(/trafficLightPosition: \{ x: (\d+), y: \d+ \}/)?.[1]);
  const right = x + 3 * 12 + 2 * 8;
  const edge = px(rule(".rail"), "width");
  assert.ok(edge > x + 2 * 12 + 8 && edge < x + 2 * 12 + 2 * 8, `control: the folded edge (${edge}px) falls between the lights`);
  assert.match(source, /<P\.Group className="split"[^>]*>\s*\{sidebar && \(\s*<P\.Panel key="side"[^>]*collapsible collapsedSize=\{0\}/);
  assert.match(source, /<P\.Separator key="edge" className="edge"/);
  const panels = readFileSync(new URL("../node_modules/react-resizable-panels/dist/react-resizable-panels.js", import.meta.url), "utf8");
  assert.match(panels, /"aria-valuenow": \w+\.valueNow/);
  // Folded reads as no sidebar: each rule names both, so the two cannot drift apart.
  const folded = ':root[data-platform="macos"] .shell:has(.split > .edge[aria-valuenow="0"])';
  const bare = ':root[data-platform="macos"] .shell:not(:has(.sidebar))';
  const strip = rule(`${folded} .rail::before,\n${bare} .rail::before`);
  const bg = (block: string) => block.match(/\n\s*background: (var\(--[\w-]+\));/)?.[1];
  assert.equal(bg(strip), bg(rule("body")), "the strip wears the header's colour");
  const header = rule(`${folded} header,\n${bare} header`);
  assert.ok(edge + 1 + px(header, "padding-left") >= right + 8, "the header's first button clears the lights: " + header);
  // The edge itself starts at the strip's foot, so nothing parts the lights.
  assert.match(rule(':root[data-platform="macos"] .split > .edge[aria-valuenow="0"]'), /\n\s*clip-path: inset\(var\(--mac-bar\) 0 0\);/);
});

test("the transcript column is exactly as wide as the composer, and the strip under it lines up with its buttons", () => {
  // The transcript reserves a scrollbar gutter on both edges; it reaches out past them so its column, not its gutters,
  // spans the composer's width.
  const transcript = rule(".transcript");
  // One responsive inset keeps the scrollbar visible when the window crosses either breakpoint.
  // Side threads render directly in Workbench, outside .chat. Keep their original 12px plus the gutter.
  assert.equal(px(rule(".bench"), "--chat-inset"), 18);
  assert.equal(px(rule(".chat"), "--chat-inset"), 28);
  assert.match(rule(".chat"), /\n\s*padding: 0 var\(--chat-inset\) 10px;/);
  assert.match(transcript, /scrollbar-gutter: stable both-edges/);
  assert.match(transcript, /margin-inline: calc\(-1 \* var\(--chat-inset\)\);/);
  const gutter = Number(transcript.match(/padding: 28px calc\(var\(--chat-inset\) - (\d+)px\) 48px;/)?.[1]);
  assert.equal(gutter, px(rule("::-webkit-scrollbar"), "width"), "the column is the composer's width");
  assert.match(css, /@media \(max-width: 1150px\)\s*{[^@]*?\.chat\s*{\s*--chat-inset: 16px;/);
  assert.match(css, /@media \(max-width: 1000px\)\s*{[^@]*?\.chat\s*{\s*--chat-inset: 14px;/);
  // One inset: the composer's buttons sit --cz-in from its edge, and the strip's first glyph and last figure the same.
  assert.ok(px(rule(".composerArea"), "--cz-in") > 0);
  assert.match(rule(".chat:not(.new) .composer"), /\n\s*padding: var\(--cz-in\);/);
  assert.match(rule(".composeBar"), /\n\s*padding: 0 var\(--cz-in\);/);
  const strip = rule("footer");
  assert.match(strip, /\n\s*padding: 0;/, "the strip adds no inset of its own");
  // Keep the last meter aligned with the send control.
  assert.match(rule("footer .footMeters:last-child"), /margin-right: var\(--cz-in\)/);
  assert.match(rule("footer > button"), /\n\s*padding: 0 var\(--cz-in\);/);
  const gap = px(strip, "margin-top");
  assert.equal(gap, 8, "leave breathing room between the input and footer");
});

test("the reply sets on whole-pixel lines, and a step that settles rises in on the compositor", () => {
  const reply = rule("article");
  const lineHeight = Number(reply.match(/\n\s*line-height:\s*([\d.]+);/)?.[1]);
  const size = px(reply, "font-size");
  assert.ok(size >= 14 && size <= 15, "reply size " + size);
  assert.ok(lineHeight >= 1.55 && lineHeight <= 1.6, "line height " + lineHeight);
  assert.ok(Number.isInteger(size * lineHeight), size * lineHeight + "px lines");
  // Changed expectation: a live run's settled lines were its last step alone, beside the live line; every settled line
  // is now in the run's list, so each rises in there as it lands, and the live line does not.
  assert.match(rule(".steps.live > .stepList > :is(.step, .stack, .said, .thought)"), /animation: enter var\(--t-menu\) var\(--easeout\)/);
  const live = renderToStaticMarkup(<Steps rows={["Ran  ls", "Ran  cargo test"]} seconds={1} active />);
  // The expanded disclosure now precedes the same direct child list. The active line still sits outside it.
  assert.match(live, /^<div class="steps live" aria-live="polite"><button type="button" class="head" aria-expanded="true"><svg [^]*?<\/svg><span>Steps<\/span><span class="tally truncate">Ran 2 commands<\/span><\/button><div class="stepList"><div class="step" data-kind="run">/);
  assert.match(live, /<\/div><\/div><div class="step now" data-kind="run">/, "the live line stands outside the list");
  const enter = css.slice(css.indexOf("@keyframes enter {"), css.indexOf("\n}", css.indexOf("@keyframes enter {")));
  assert.deepEqual([...enter.matchAll(/\n\s*([a-z-]+):/g)].map((m) => m[1]).sort(), ["opacity", "transform"]);
});

test("where the chat has no room beside it, Overview is a drawer that slides away when shut; its figures roll", () => {
  const changes = [
    { name: "src/navigation.ts", add: 2, del: 1 },
    { name: "src/navigation.test.ts", add: 3, del: 0 },
  ];
  const plans = [{ provider: "claude", windows: [{ label: "Session", used_pct: 12 }, { label: "Weekly", used_pct: 62 }] }];
  const props = {
    thread: {}, machine: "This computer", branch: "feature/titles", changes: changes as any, agents: [], pending: [],
    plans, detail: { context_used: 25, context_max: 100 }, open: none, close: none,
  };
  const beside = renderToStaticMarkup(<bench.Overview {...props} />);
  assert.match(beside, /^<aside class="overview enter" aria-label="Overview">/);
  assert.match(beside, /title="Minimize overview"/);
  const shut = renderToStaticMarkup(<bench.Overview {...props} drawer={{ open: false, hover: none }} />);
  assert.match(shut, /^<aside class="overview" aria-label="Overview" data-drawer="shut" inert=""/, "a shut drawer takes no focus");
  const open = renderToStaticMarkup(<bench.Overview {...props} drawer={{ open: true, hover: none }} />);
  assert.match(open, /^<aside class="overview" aria-label="Overview" data-drawer="open">/);
  assert.match(open, /title="Close overview"/);
  // Changed expectation: the computer's name was first found in the Environment card. A sentence above the cards now
  // names the computer too ("2 files changed on This computer."), so the order is read inside the card.
  const environment = open.slice(open.indexOf("<span>Environment</span>"));
  assert.ok(environment.indexOf("feature/titles") < environment.indexOf("This computer"), "the branch leads the environment");
  // Changed expectation: plan windows read as what is left (12% used is 88% left), and every meter here, the context
  // window's too, is one solid bar instead of a grid of squares.
  assert.match(open, /Window[^]*?25%[^]*?Session[^]*?88% left[^]*?Weekly[^]*?38% left/);
  for (const panel of [beside, open]) {
    assert.match(panel, /Plan Usage[^]*?>Claude</);
    assert.equal(panel.match(/class="quotaBar" data-provider="claude"/g)?.length, 2);
    assert.match(panel, /<span class="quotaBar contextBar" aria-hidden="true" style="--fill:0.25"><i><\/i><\/span>/);
    // The bare class "context" is the footer's context gauge alone, which the capture finds by it.
    assert.doesNotMatch(panel, /class=\x22(?:[^\x22]* )?context[ \x22]/);
    assert.doesNotMatch(panel, /class="meter"|class="on"/);
  }
  assert.match(rule(".overview[data-drawer]"), /transition: transform var\(--t-drawer\) var\(--drawer\)/);
  const away = rule('.overview[data-drawer="shut"]');
  assert.match(away, /transform: translateX\(calc\(100% \+ 16px\)\)/);
  assert.match(away, /visibility 0s var\(--t-drawer\)/, "hidden only once it has slid away");
  assert.match(css, /--drawer: cubic-bezier\(0\.32, 0\.72, 0, 1\);/);
  assert.doesNotMatch(css, /\.ovBar|:has\(\.overview\)/, "nothing narrows or moves the column for Overview");
  assert.match(rule(".usageRow > :last-child"), /tabular-nums/);
});

// Changed expectation: the plan meter was a grid of squares (.quotaGrid); it is one bar now (.quotaBar), in the same inks.
test("quota bars use each provider's theme ink even above pace", () => {
  assert.match(rule(".quotaBar"), /--quota: var\(--u1\)/);
  for (const [provider, token] of [["claude", "u0"], ["codex", "add-text"], ["gemini", "mark-azure"], ["antigravity", "mark-cyan"]]) {
    assert.ok(rule('.quotaBar[data-provider="' + provider + '"]').includes("--quota: var(--" + token + ")"));
  }
});

test("sixteen distinct project marks and ten tones, each a token with its own light and dark ink", () => {
  assert.deepEqual(patterns, ["ring", "diamond", "hex", "triangle", "grid", "slash", "node", "orbit",
    "cube", "bolt", "compass", "layers", "spark", "prism", "wave", "bracket"]);
  const drawn = patterns.map((p) => renderToStaticMarkup(<ProjectMark pattern={p} tone={tones[0]} />).replace(/ data-kind="\w+"/, ""));
  assert.equal(new Set(drawn).size, 16);
  assert.ok(tones.length >= 8 && tones.length <= 10);
  const light = css.slice(css.indexOf("\n:root {"), css.indexOf("\n}", css.indexOf("\n:root {")));
  const dark = rule(':root[data-theme="dark"]');
  for (const theme of [light, dark]) {
    const inks = tones.map((t) => theme.match(new RegExp("\\n\\s*" + t + ":\\s*(#[0-9a-f]{6});"))?.[1]);
    assert.ok(inks.every(Boolean), "every tone has an ink in both themes");
    assert.equal(new Set(inks).size, tones.length, "no two tones share an ink");
  }
  assert.equal(toneName("--mark-azure"), "Azure");
  assert.match(renderToStaticMarkup(<ProjectMark pattern="bracket" tone="--mark-jade" />), /style="--mark:var\(--mark-jade\)"/);
});

test("the live glyphs are dot-matrix reels: whole-pixel dots, distinct frames, at most 12.5 frames a second", () => {
  for (const [name, reel] of Object.entries(reels)) {
    assert.ok(reel.frames.length >= 6, name);
    assert.ok(reel.frames.every((f) => f.length === 16 && f.every((v) => v >= 0.14 && v <= 1)), name + " dims to a ghost, never off");
    assert.equal(new Set(reel.frames.map((f) => f.join())).size, reel.frames.length, name + " has no repeated frame");
    assert.ok(reel.tick >= 80, name + " steps every " + reel.tick + "ms");
  }
  const ring = renderToStaticMarkup(<Ring />);
  assert.match(ring, /^<span class="spin spn-ring" aria-hidden="true"><i class="reel"><svg viewBox="0 0 14 168" shape-rendering="crispEdges"/);
  const dots = [...ring.matchAll(/<rect x="(\d+)" y="(\d+)" width="2" height="2"/g)].map((m) => [+m[1], +m[2]]);
  assert.equal(dots.length, 16 * reels.orbit.frames.length);
  assert.ok(dots.every(([x, y]) => x % 4 === 0 && (y % 14) % 4 === 0 && x <= 12), "every dot on the 4px grid");
  for (const [Glyph, kind] of [[Wave, "wave"], [Dots, "dots"], [Ping, "ping"]] as const)
    assert.match(renderToStaticMarkup(<Glyph />), new RegExp('^<span class="spin ' + kind + '"'));
  assert.match(renderToStaticMarkup(<Ring still />), /^<span class="spin rest"/);
  const reel = block(".spin > i.reel > svg");
  assert.match(reel, /width: 14px/);
  assert.match(block(".spin"), /overflow: hidden/);
});

// The sweep glides (it was 30 steps, held still in low power, and a long turn read as stalled): it runs on the loop's
// own timing, linear at full motion and on the shared 20 fps grid in low power.
// Changed expectation: the band was two windows over copies of the words, slid by transforms; on a Retina screen the
// copies sat a fraction of a pixel off the words and read as a jagged double. The words are now drawn once, in a
// gradient of neutral ink clipped to them, and the band glides through by the gradient's position.
// The words happening now are the line to read: even at the band's lowest ink they stay at AAA contrast with room to
// spare, in light and dark, and held still under reduced motion they take the full ink.
test("the running line reads at 10:1 and its faintest thought at 4.5:1 or more in light and dark", () => {
  const theme = (name: "light" | "dark") => {
    const at = name === "light" ? css.indexOf(":root {") : css.indexOf(':root[data-theme="dark"] {');
    const body = css.slice(at, css.indexOf("\n}", at));
    return (token: string) => body.match(new RegExp("\\n\\s*" + token + ": #([0-9a-f]{6});"))![1];
  };
  const rgb = (hex: string) => [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16));
  const lum = (c: number[]) => c.map((v) => v / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4))
    .reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
  const ratio = (a: number[], b: number[]) => {
    const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
    return (hi + 0.05) / (lo + 0.05);
  };
  const ebb = block(".shimmer").match(/--ebb: color-mix\(in srgb, var\(--t1\) (\d+)%, var\(--t2\)\);/);
  assert.ok(ebb, "the low ink of the band is a mix of the two inks");
  const share = Number(ebb[1]) / 100;
  const thought = block(".steps .liveThought");
  assert.match(thought, /color: var\(--t2\);/);
  const fade = thought.match(/mask-image: linear-gradient\(color-mix\(in srgb, currentColor (\d+)%, transparent\), currentColor 2lh\);/);
  assert.ok(fade, "even the oldest visible thought starts with readable ink");
  const alpha = Number(fade[1]) / 100;
  for (const name of ["light", "dark"] as const) {
    const ink = theme(name);
    const [t1, t2, bg] = ["--t1", "--t2", "--bg"].map((t) => rgb(ink(t)));
    const low = t1.map((v, i) => Math.round(v * share + t2[i] * (1 - share)));
    assert.ok(ratio(low, bg) >= 10, name + ": the lowest ink reads at " + ratio(low, bg).toFixed(1) + ":1");
    const oldest = t2.map((v, i) => Math.round(v * alpha + bg[i] * (1 - alpha)));
    assert.ok(ratio(oldest, bg) >= 4.5, name + ": oldest thought reads at " + ratio(oldest, bg).toFixed(1) + ":1");
    assert.ok(ratio(t1, bg) >= 15, name + ": the peak and the still words read at full ink");
  }
});

test("the shimmer is one soft band of neutral ink gliding through the words over 2.4s, drawn once, in low power too", () => {
  const html = renderToStaticMarkup(<Shimmer text="Working" />);
  assert.equal(html, '<span class="shimmer">Working</span>', "the words are said and drawn once");
  assert.equal(renderToStaticMarkup(<Shimmer text="Running" className="verb" />), '<span class="verb shimmer">Running</span>');
  const shimmer = block(".shimmer");
  assert.match(shimmer, /--sweep: 2400ms/);
  assert.match(shimmer, /color: var\(--t1\)/, "held still, the words take the peak ink");
  // Changed expectation: either side of the band the words fell to --t2, so the line happening now read fainter than
  // the settled lines above it. They fall only halfway from --t1 to --t2 (the next test measures it).
  assert.match(shimmer, /--ebb: color-mix\(in srgb, var\(--t1\) 50%, var\(--t2\)\);/);
  assert.match(css, /@media \(prefers-reduced-motion: no-preference\) \{\n  \.shimmer \{\n    -webkit-text-fill-color: transparent;\n    background: linear-gradient\(110deg, var\(--ebb\) 30%, var\(--t1\) 50%, var\(--ebb\) 70%\) 0 0 \/ 300% 100%;\n    background-clip: text;/);
  assert.doesNotMatch(css, /\.glint|data-text/, "no copies of the words");
  assert.doesNotMatch(css, /\[data-motion="full"\] \.shimmer/, "low power keeps the band moving");
  // Changed expectation: the sweep ran as a script animation, which `animation: none` (the perf probe's control) cannot
  // stop. It is a CSS animation: left to right, linear at full motion, on the shared 20 fps grid in low power (48 steps
  // over 2.4s), and absent under reduced motion.
  const source = readFileSync(new URL("../src/icons.tsx", import.meta.url), "utf8");
  const shimmerSrc = source.slice(source.indexOf("export function Shimmer"), source.indexOf("\n}\n", source.indexOf("export function Shimmer")));
  assert.doesNotMatch(shimmerSrc, /useEffect|animate|loop\(/, "no script animation");
  assert.match(css, /@media \(prefers-reduced-motion: no-preference\) \{\n  \.shimmer \{[^}]*\n    animation: sweep var\(--sweep\) linear infinite;/);
  assert.match(css, /@keyframes sweep \{\n  from \{\n    background-position: 100% 0;\n  \}\n  to \{\n    background-position: 0% 0;/);
  assert.match(css, /\n  :root\[data-motion="low"\] \.shimmer \{\n    animation-timing-function: steps\(48\);/);
  const band = css.slice(css.indexOf("/* The one line happening now shimmers"), css.indexOf(".paint0 {"));
  assert.doesNotMatch(band, /--sky|--plan|--avatar|#[0-9a-f]{3,6}\b|hsl|oklch/i, "no hue in the band");
});

// An endless animation on anything but transform and opacity repaints on the main thread every frame for as long as
// it runs. Two paint by design and only while their part is in use: the shimmer's band while a line works, and the
// effort track's grain while its picker is open.
test("every endless animation in the sheet runs on the compositor, save the two that paint only while in use", () => {
  const frames = new Map([...css.matchAll(/\n@keyframes ([\w-]+) \{([\s\S]*?)\n\}/g)].map((m) => [m[1], [...m[2].matchAll(/\n\s*([\w-]+):/g)].map((p) => p[1])]));
  const endless = [...new Set([...css.matchAll(/animation:\s*([\w-]+)[^;]*\binfinite\b/g)].map((m) => m[1]))];
  assert.ok(endless.includes("updateSweep") && endless.includes("sweep"), "the scan finds the sheet's endless animations");
  const painted = endless.filter((name) => {
    assert.ok(frames.has(name), name);
    return frames.get(name)!.some((prop) => prop !== "transform" && prop !== "opacity");
  });
  assert.deepEqual(painted.sort(), ["ripple", "sweep"]);
});

// The two packaged faces ship as WOFF2, at well under half the TrueType bytes: the same tables and glyphs, checked by
// a round trip when they were made. Each file's glyph count (maxp) and weight axis (fvar), from its Brotli stream.
const woff2 = (buf: Buffer) => {
  assert.equal(buf.toString("latin1", 0, 4), "wOF2");
  let at = 48;
  const base128 = () => {
    for (let v = 0; ; ) {
      const b = buf[at++];
      v = v * 128 + (b & 127);
      if (!(b & 128)) return v;
    }
  };
  const tables = new Map<string, [number, number]>();
  let offset = 0;
  for (let i = buf.readUInt16BE(12); i > 0; i--) {
    const flags = buf[at++];
    const known: Record<number, string> = { 4: "maxp", 10: "glyf", 11: "loca", 47: "fvar" };
    const tag = (flags & 63) === 63 ? buf.toString("latin1", at, (at += 4)) : (known[flags & 63] ?? String(flags & 63));
    let length = base128();
    // glyf and loca are transformed at version 0, every other table at any version but 0.
    if ((tag === "glyf" || tag === "loca") === (flags >> 6 === 0)) length = base128();
    tables.set(tag, [offset, length]);
    offset += length;
  }
  const data = brotliDecompressSync(buf.subarray(at, at + buf.readUInt32BE(20)));
  assert.equal(data.length, offset, "every table accounted for");
  const table = (tag: string) => data.subarray(tables.get(tag)![0], tables.get(tag)![0] + tables.get(tag)![1]);
  const fvar = table("fvar");
  const axis = fvar.readUInt16BE(4);
  return { glyphs: table("maxp").readUInt16BE(4), wght: [fvar.toString("latin1", axis, axis + 4), fvar.readInt32BE(axis + 4) / 65536, fvar.readInt32BE(axis + 12) / 65536] };
};

test("the packaged faces are WOFF2 with their weight axis and every glyph, for the sheet and a visual's frame", () => {
  const fonts = new URL("../src/fonts/", import.meta.url);
  assert.deepEqual(readdirSync(fonts).sort(), ["Geist.woff2", "GeistMono.woff2"], "no TrueType copy rides along");
  for (const [file, family, glyphs, wght] of [
    ["Geist.woff2", "Geist", 975, ["wght", 400, 600]],
    ["GeistMono.woff2", '"Geist Mono"', 1159, ["wght", 100, 900]],
  ] as const) {
    assert.deepEqual(woff2(readFileSync(new URL(file, fonts))), { glyphs, wght }, file);
    const face = `@font-face {\n  font-weight: 100 900;\n  font-style: normal;\n  font-family: ${family};\n  font-display: block;\n  src: url("./fonts/${file}") format("woff2");\n}`;
    assert.ok(css.includes(face), face);
  }
  const frame = readFileSync(new URL("../src/genui_fonts.ts", import.meta.url), "utf8");
  assert.match(frame, /import geist from "\.\/fonts\/Geist\.woff2\?inline";\nimport mono from "\.\/fonts\/GeistMono\.woff2\?inline";/);
});

test("a loop that steps itself keeps its steps in low power, and others step on the shared 50ms grid", async () => {
  const { loop, setMotion } = await import("../src/motion");
  const made: Data[] = [];
  const target = { animate: (_: unknown, timing: Data) => (made.push(timing), { startTime: 0, cancel() {}, effect: { updateTiming() {} } }) };
  g.document = { documentElement: { dataset: {} }, timeline: { currentTime: 0 } };
  try {
    for (const low of [false, true]) {
      setMotion(low);
      const stop = loop([
        { target: target as unknown as Element, keyframes: [], duration: 960, easing: "steps(12)" },
        { target: target as unknown as Element, keyframes: [], duration: 1000 },
      ]);
      const [reel, plain] = made.splice(0);
      assert.equal(reel.easing, "steps(12)");
      assert.equal(plain.easing, low ? "steps(20)" : "linear");
      stop();
    }
  } finally {
    delete g.document;
  }
});

test("a row's state comes from the live run and when the thread was last seen, never from a stored flag", () => {
  const t = (status: string, last_at_ms = 2000) => ({ status, last_at_ms });
  assert.equal(app.rowState(t("Done"), true, 0), "NeedsYou", "a question outranks everything");
  assert.equal(app.rowState(t("Working"), false, 9999), "Working", "a live run shows however recently it was seen");
  assert.equal(app.rowState(t("Waiting"), false, 9999), "Waiting");
  for (const end of ["Done", "Failed", "Stopped"]) {
    assert.equal(app.rowState(t(end), false, 1000), end, end + " after the last look");
    assert.equal(app.rowState(t(end), false, 2000), "Idle", end + " already seen");
    assert.equal(app.rowState(t(end), false, 1000, true), "Idle", "the open thread is being seen");
  }
  assert.equal(app.rowState({ status: "Done" }, false), "Idle", "no time, nothing new");
  const now = 1_800_000_000_000;
  assert.deepEqual(
    [30e3, 9 * 60e3, 2 * 3600e3 + 1, 26 * 3600e3].map((back) => app.ago(now - back, now)),
    ["now", "9m", "2h", "1d"],
  );
  assert.equal(app.ago(undefined, now), "now");
});

test("a notice stays two seconds and a quarter-second a word, at most fifteen", async () => {
  const { toastTime, Toasts, loadToasts } = await import("../src/message");
  assert.equal(toastTime("Settled", "Fix the login bug"), 2000 + 240 * 5);
  assert.equal(toastTime("Archived", undefined), 2240);
  assert.equal(toastTime("word ".repeat(200)), 15000);
  assert.equal(renderToStaticMarkup(<Toasts theme="dark" />), "", "nothing draws before the toaster has loaded");
  await loadToasts();
  assert.match(renderToStaticMarkup(<Toasts theme="dark" />), /^<section aria-label="Notifications/);
  for (const name of [".toast", ".toastIcon", ".toast button.toastAction"])
    assert.match(rule(name), /var\(--/, name + " wears the kit's tokens");
  // A notice's action is the kit's washed row action (message.tsx toaster: "sq row toastAction"), so its tokens are
  // that rule's; .toastAction itself only places it in the card's foot.
  assert.match(rule("button.sq.row"), /var\(--/, "the washed row action wears the kit's tokens");
});

test("@ mentions and Looking Glass rank as cmdk ranks, and match plainly until its scorer is in", async () => {
  const paths = ["docs/navigation.md", "src/navigation.ts", "src/nav/vitals.ts", "README.md"];
  const words = (p: string) => [p.split("/").at(-1)!, p];
  assert.deepEqual(app.ranked(paths, "navigation", words), ["docs/navigation.md", "src/navigation.ts"]);
  assert.deepEqual(app.ranked(paths, "navts", words), [], "no letters-in-order match before the scorer is in");
  assert.equal(app.ranked(paths, " ", words), paths, "nothing typed keeps the list's order");
  const { loadScore } = await import("../src/roster");
  await loadScore();
  const fuzzy = app.ranked(paths, "navts", words);
  assert.equal(fuzzy[0], "src/navigation.ts", "letters in order rank the closest name first: " + fuzzy);
  assert.ok(!fuzzy.includes("README.md"));
  assert.match(block(".search [cmdk-item][data-selected=\"true\"]"), /background: var\(--s1\)/);
});

test("a turn shows one chip per file it made, and two files sharing a title say their file names", async () => {
  const { artifactsByTurn, chipLabel } = await import("../src/message");
  const a = (id: number, title: string, path: string, turn_id: number | null = 5) => ({ id, turn_id, title, path, kind: "file" });
  const turns = artifactsByTurn([
    a(1, "next", "site/next.html"),
    a(2, "Drive", "src/drive/Drive.tsx"),
    a(3, "next", "site/next.html"),
    a(4, "Drive", "src/drive/Drive.tsx"),
    a(5, "next", "src/next.tsx"),
    a(6, "Loose", "x.md", null),
    a(7, "next", "site/next.html", 9),
  ]);
  const five = turns.get(5)!;
  assert.deepEqual(five.map((x) => x.id), [3, 4, 5], "a file written again is its newest version, in its first place");
  assert.deepEqual(five.map((x) => chipLabel(x, five)), ["next.html", "Drive.tsx", "next.tsx"]);
  assert.deepEqual(turns.get(9)!.map((x) => chipLabel(x, turns.get(9)!)), ["next.html"], "another turn keeps its own chip");
  assert.equal([...turns.keys()].length, 2, "an artifact of no turn makes no chip");
  const prose = [a(8, "Launch report", "out/report.html"), a(9, "Launch report", "out/report-v2.html")];
  assert.deepEqual(prose.map((x) => chipLabel(x, prose)), ["report.html", "report-v2.html"], "a shared prose title says its file names");
});

test("an artifact launcher says its file's type: the file name it wrote, or its kind's suffix on a bare name", async () => {
  const { chipLabel } = await import("../src/message");
  const a = (title: string, path: string, kind: string, language?: string) =>
    ({ id: 1, turn_id: 5, title, path, kind, ...(language ? { language } : {}) });
  const cases: [ReturnType<typeof a>, string, string][] = [
    // A file the agent wrote is titled by its stem (core artifact_event): the launcher shows its whole name.
    [a("environment", "environment.html", "html", "html"), "environment.html", "a written page"],
    [a("scene", "game/scene.html", "html", "html"), "scene.html", "a page in a folder"],
    [a("scene.html", "scene.html", "html", "html"), "scene.html", "a title that has its suffix gets no second one"],
    [a("diagram", "docs/diagram.svg", "code", "text"), "diagram.svg", "a drawn SVG"],
    [a("notes", "notes.md", "markdown", "markdown"), "notes.md", "Markdown"],
    [a("paper", "paper.pdf", "file"), "paper.pdf", "a PDF"],
    [a("home", "shots/home.PNG", "file"), "home.PNG", "a picture keeps its suffix as written"],
    [a("archive.tar", "dist/archive.tar.gz", "file"), "archive.tar.gz", "a double suffix"],
    // A published artifact has no path: a bare name takes its kind's suffix once.
    [a("environment", "", "html", "html"), "environment.html", "a published page"],
    [a("scene.html", "", "html", "html"), "scene.html", "never scene.html.html"],
    [a("SCENE.HTML", "", "html", "html"), "SCENE.HTML", "whatever its case"],
    [a("flow", "", "code", "svg"), "flow.svg", "a published drawing"],
    [a("notes", "", "markdown", "markdown"), "notes.md", "published Markdown"],
    [a("rollout", "", "code", "csv"), "rollout.csv", "a published table"],
    [a("report", "", "code", "json"), "report.json", "published JSON"],
    // A title in words, a page of blocks and a folder stay as they are.
    [a("Launch report", "", "html", "html"), "Launch report", "a title in words"],
    [a("Micro-drone RL starter brief", "brief.html", "html", "html"), "Micro-drone RL starter brief", "a title in words over its file"],
    [a("Brief", "", "page", "page"), "Brief", "a page of blocks stays bare"],
    [a("Output", "out/", "file"), "Output", "a folder by its trailing slash"],
    [a("out", "out", "folder"), "out", "a folder"],
    [a("", "site/index.html", "html"), "index.html", "no title"],
  ];
  for (const [item, label, why] of cases) assert.equal(chipLabel(item, [item]), label, why);
});

test("the live line says what the turn is doing now and how long it has run, ticking", async () => {
  const { liveVerb, Working } = await import("../src/message");
  const step = (label: string) => ({ role: "agent", kind: "step", body: JSON.stringify({ type: "step", label }) });
  const said = { role: "agent", kind: "text", body: JSON.stringify({ type: "text", delta: "Done." }) };
  const user = { role: "user", kind: "text", body: "Go" };
  assert.equal(liveVerb([user]), "Thinking", "nothing yet");
  assert.equal(liveVerb([user, step("Read  src/a.ts")]), "Reading");
  assert.equal(liveVerb([user, said, step("Ran  npm test")]), "Running", "a step after the reply's words");
  assert.equal(liveVerb([user, step("Edited  a.ts"), said]), "Writing");
  assert.equal(liveVerb([user, { role: "agent", kind: "thinking", body: "{}" }]), "Thinking");
  assert.equal(liveVerb([step("Read  old.ts"), user]), "Thinking", "an earlier turn's step is not this one's");
  const html = renderToStaticMarkup(<Working since={Date.now() - 112_000} verb="Reading" />);
  assert.match(html, /^<div class="working">/);
  assert.match(html, /Reading/);
  assert.match(html, /<span class="elapsed num">1m 52s<\/span>/);
});

test("a provider's older models are the ones a major release behind its newest; names with no version stay", () => {
  const m = (id: string, label: string) => ({ id, name: id, label, efforts: [] });
  const claude = [
    m("default", "Opus 5.5 (default)"), m("opus", "Opus"), m("fable", "Fable"),
    m("claude-opus-4-8", "Opus 4.8"), m("claude-sonnet-4-6[1m]", "Sonnet 4.6 1M"), m("claude-haiku-4-5", "Haiku 4.5"),
  ];
  assert.deepEqual([...app.olderModels(claude)], ["claude-opus-4-8", "claude-sonnet-4-6[1m]", "claude-haiku-4-5"]);
  const codex = [m("gpt-6.1-sol", "GPT-6.1 Sol"), m("gpt-6-luna", "GPT-6 Luna")];
  assert.equal(app.olderModels(codex).size, 0, "6.1 and 6 are one generation");
  assert.equal(app.olderModels([m("auto", "Cursor Auto")]).size, 0);
  assert.match(css, /\.menu\.picker \{\n  animation: pick var\(--fast\) var\(--easeout\);/, "the picker opens in 120ms, ease-out");
  assert.doesNotMatch(css.slice(css.indexOf("@keyframes pick")).split("}\n}")[0], /blur/, "with no blur");
});

test("the Browser's native page steps aside while any menu, list, dialog or mask is open, for every page at once", () => {
  assert.equal(bench.OVERLAYS, '.menu:not(.suggest), .mask, [role="dialog"], [role="listbox"], [cmdk-dialog]');
  let open = false;
  let fire = () => {};
  const observed: unknown[] = [];
  g.document = { body: {}, querySelector: (s: string) => (s === bench.OVERLAYS && open ? {} : null) };
  g.MutationObserver = class {
    constructor(f: () => void) { fire = f; }
    observe(target: unknown) { observed.push(target); }
    disconnect() {}
  };
  try {
    const heard = [0, 0];
    const stops = [0, 1].map((i) => bench.watchOverlay(() => heard[i]++));
    assert.equal(observed.length, 1, "one watch for every page");
    assert.equal(bench.overlayOpen(), false);
    open = true;
    fire();
    assert.equal(bench.overlayOpen(), true);
    assert.deepEqual(heard, [1, 1], "both pages hear a menu open");
    open = false;
    fire();
    assert.deepEqual(heard, [2, 2]);
    stops.forEach((s) => s());
  } finally {
    delete g.document;
    delete g.MutationObserver;
  }
});

test("what the agent says between its steps reads inside the work log, and only its last words stand as the reply", async () => {
  const { workLog, Log } = await import("../src/message");
  let id = 0;
  const said = (delta: string) => ({ id: ++id, role: "assistant", kind: "text", body: JSON.stringify({ type: "text", delta }), created_at: id * 1000 });
  const step = (label: string, target: string) =>
    ({ id: ++id, role: "assistant", kind: "step", body: JSON.stringify({ type: "step", label, target }), created_at: id * 1000 });
  const turn = [
    { id: ++id, role: "user", kind: "text", body: "Build the landing page", created_at: 0 },
    said("Setting up: new worktree off main."),
    step("Ran", "git worktree add"),
    said("Now the entry page and the main component."),
    step("Edited", "site/next.tsx"),
    said("Build is clean. Running the site test suite."),
    step("Ran", "npm test"),
    said("I've built the new landing page."),
  ] as unknown as Data[];
  const narration = ["Setting up: new worktree off main.", "Now the entry page and the main component.",
    "Build is clean. Running the site test suite."];
  const { log, reply } = workLog(turn, "");
  assert.deepEqual(reply, ["I've built the new landing page."], "only the final reply stands in the transcript");
  const closed = renderToStaticMarkup(<Steps rows={log} seconds={112} />);
  assert.match(closed, /Worked for 1m 52s/);
  assert.match(closed, /Edited 1 file, ran 2 commands/);
  for (const words of narration) assert.ok(!closed.includes(words), "folded away: " + words);
  const opened = renderToStaticMarkup(<Log rows={log} />);
  const at = [...narration, "npm test"].map((words) => opened.indexOf(words));
  assert.ok(at.every((n) => n >= 0), "every narration opens out of the log: " + at);
  assert.ok(opened.indexOf("git worktree add") < at[1] && opened.indexOf("site/next.tsx") < at[2], "in its place among the steps");
  assert.deepEqual([...at].sort((a, b) => a - b), at, "in the order it was said");
  assert.ok(!opened.includes("I've built"), "the reply is not repeated in the log");
  // While the turn runs, its words sit in the live block in order among its steps, never in the transcript.
  // Changed expectation: older words folded with the older steps, so the person lost what the agent said a moment
  // ago. Every word said so far stays in view until the turn ends.
  const running = workLog(turn.slice(0, -1), "", { active: true });
  assert.deepEqual(running.reply, []);
  const live = renderToStaticMarkup(<Steps rows={running.log} seconds={9} active />);
  const spoken = narration.map((words) => live.indexOf(words));
  assert.ok(spoken.every((n) => n >= 0), "every word said so far is in view: " + spoken);
  assert.deepEqual([...spoken].sort((a, b) => a - b), spoken, "in the order it was said");
  assert.ok(live.indexOf("git worktree add") < spoken[1] && live.indexOf("site/next.tsx") < spoken[2], "in its place among the steps");
  // Words streaming after the last step are the reply, even before the store has them.
  assert.deepEqual(workLog(turn.slice(0, -1), narration.join("") + "I've built", { active: true }).reply, ["I've built"]);
  // A finished turn that ended on a step keeps its last words as the reply.
  assert.deepEqual(workLog(turn.slice(0, -1), "").reply, ["Build is clean. Running the site test suite."]);
  // A channel keeps every reply in the open.
  assert.equal(workLog(turn, "", { channel: true }).reply.length, 4);
  // Narration should keep the same contrast as the reply, even inside the expanded fold.
  assert.doesNotMatch(block(".steps .said"), /color:/);
  assert.doesNotMatch(block(".steps .said article"), /color:|font-size:/);
});

test("a published drawing or page of blocks is stored as code, and still gets its launcher and glyph", async () => {
  // The engine keeps a published SVG, CSV or JSON as kind "code" with no path (core artifacts.rs publish), and a drawn
  // .svg file as kind "code" with its path. Skipping every "code" row hid their launchers.
  const { artifactsByTurn, ArtifactChip } = await import("../src/message");
  const icons = await import("../src/icons");
  const a = (id: number, title: string, path: string, language: string) => ({ id, turn_id: 5, title, path, kind: "code", language });
  const turn = artifactsByTurn([
    a(1, "Flow", "", "svg"),
    a(2, "Launch report", "", "json"),
    a(3, "Rollout table", "", "csv"),
    a(4, "logo", "assets/logo.svg", "text"),
    a(5, "Drive", "src/drive/Drive.tsx", "tsx"),
    a(6, "package", "package.json", "json"),
  ]).get(5)!;
  assert.deepEqual(turn.map((x) => x.id), [1, 2, 3, 4], "edited code files still make none");
  const glyph = (Icon: React.ComponentType) => renderToStaticMarkup(<Icon />);
  const chip = (x: (typeof turn)[number]) => renderToStaticMarkup(<ArtifactChip artifact={x} label={x.title} onOpen={() => {}} />);
  assert.ok(chip(turn[0]).includes(glyph(icons.ImageGlyph)), "a published SVG is a drawing");
  assert.ok(chip(turn[1]).includes(glyph(icons.Artifact)), "published JSON is a document of blocks");
  assert.ok(chip(turn[2]).includes(glyph(icons.Artifact)), "published CSV is a table");
  assert.ok(chip(turn[3]).includes(glyph(icons.ImageGlyph)), "a drawn .svg file");
  // A drawing opens as a page in Browser, never as Markdown text. The opener moved out of the launch chunk into
  // turn_files.tsx, which main.tsx loads when a chip is clicked.
  const opener = readFileSync(new URL("../src/turn_files.tsx", import.meta.url), "utf8");
  assert.match(opener, /a\.kind === "html" \|\| a\.language === "html" \|\| artifactGlyph\(a\) === ImageGlyph/);
});

test("each artifact launcher wears its kind's glyph before its title, and sits close under the reply", async () => {
  const { ArtifactChip } = await import("../src/message");
  const icons = await import("../src/icons");
  const a = (title: string, path: string, kind: string, language?: string) =>
    ({ id: 1, turn_id: 5, title, path, kind, ...(language ? { language } : {}) });
  const glyph = (Icon: React.ComponentType) => renderToStaticMarkup(<Icon />);
  const cases: [ReturnType<typeof a>, React.ComponentType, string][] = [
    [a("Micro-drone RL starter brief", "brief.html", "html"), icons.Globe, "an HTML file"],
    [a("Landing", "", "page"), icons.Globe, "a page"],
    [a("Landing", "site/index.htm", "file"), icons.Globe, "an .htm path"],
    [a("Flow", "flow.svg", "svg"), icons.ImageGlyph, "an SVG"],
    [a("Shot", "shots/home.PNG", "file"), icons.ImageGlyph, "a picture by its path"],
    [a("Map", "", "diagram"), icons.ImageGlyph, "a diagram"],
    [a("Board", "", "canvas"), icons.ImageGlyph, "a canvas"],
    [a("Output", "out/", "file"), icons.FolderOpen, "a folder by its trailing slash"],
    [a("Output", "out", "folder"), icons.FolderOpen, "a folder"],
    [a("Patch", "fix.diff", "diff"), icons.FileCode2, "a diff"],
    [a("Script", "train.py", "file"), icons.FileCode2, "a script"],
    [a("Config", "", "file", "json"), icons.FileCode2, "JSON by its language"],
    [a("Notes", "notes.md", "markdown"), icons.Artifact, "Markdown"],
    [a("Brief", "", "blocks"), icons.Artifact, "a block document"],
    [a("Paper", "paper.pdf", "file"), icons.Artifact, "a PDF"],
    [a("Something", "", ""), icons.Artifact, "anything else"],
  ];
  const all = [icons.Globe, icons.ImageGlyph, icons.FolderOpen, icons.FileCode2, icons.Artifact].map(glyph);
  for (const [item, Icon, why] of cases) {
    const html = renderToStaticMarkup(<ArtifactChip artifact={item} label={item.title} onOpen={() => {}} />);
    assert.ok(html.startsWith('<button class="artifactChip">' + glyph(Icon)), why + ": " + html);
    assert.ok(html.endsWith(item.title + "</button>"), why + " keeps its title");
    assert.equal(all.filter((g) => html.includes(g)).length, 1, why + " wears one glyph");
  }
  // The glyph is the text's colour at a glyph's size; the two actions share one pill.
  const svg = rule(".artifactChip > svg");
  assert.match(svg, /\n\s*width: 16px;\n\s*height: 16px;/);
  assert.match(svg, /\n\s*flex: none;/);
  assert.match(svg, /\n\s*color: var\(--t2\);/);
  // A reply's own bottom padding and its last paragraph's margin stacked 28px above the launchers; above a launcher the
  // reply keeps 12px.
  const above = rule("article:has(+ .artifactChipRow)");
  assert.match(above, /\n\s*padding-bottom: var\(--space-12\);/);
  assert.match(rule("article:has(+ .artifactChipRow) > :last-child"), /\n\s*margin-bottom: 0;/);
  assert.doesNotMatch(css, /\u00b7/, "no middle dots");
});

test("a code file a turn edited makes no chip: Files changed already lists it, so only pages and docs do", async () => {
  const { artifactsByTurn } = await import("../src/message");
  const a = (id: number, title: string, path: string, kind: string) => ({ id, turn_id: 5, title, path, kind });
  const turn = artifactsByTurn([
    a(1, "next", "site/next.tsx", "code"),
    a(2, "Drive", "src/drive/Drive.tsx", "code"),
    a(3, "next", "site/next.html", "html"),
    a(4, "Notes", "docs/notes.md", "markdown"),
    a(5, "Chart", "", "svg"),
  ]).get(5)!;
  assert.deepEqual(turn.map((x) => x.id), [3, 4, 5]);
  assert.equal(artifactsByTurn([a(1, "next", "site/next.tsx", "code")]).size, 0, "a turn of code edits has no chip row");
});

test("a thought in the work log wears the brain, and a live thought's older lines decay as it streams", () => {
  const brain = /<path d="M248,124a56\.11/;
  const done = renderToStaticMarkup(<Steps rows={["Weighing the layout.", "Read  a.ts", "Weighing it again."]} seconds={4} />);
  const opened = renderToStaticMarkup(<Log rows={["Weighing the layout."]} />);
  assert.match(opened, brain, "a finished thought's row");
  assert.doesNotMatch(done, brain, "the closed log draws no rows");
  const live = renderToStaticMarkup(<Steps rows={["Weighing the layout."]} seconds={1} active />);
  assert.match(live, /class="liveThought"/);
  // Scaling the fade to the paragraph washed out even a single line. Anchor it to the full window instead.
  const thought = block(".steps .liveThought");
  // A fixed pixel cap sliced through the oldest visible line at the current line height.
  assert.match(thought, /--thought-height: 12lh;/);
  assert.match(thought, /max-height: var\(--thought-height\);/);
  assert.match(thought, /mask-size: 100% var\(--thought-height\);/);
  assert.match(thought, /mask-position: bottom;/);
});
// Changed contract: agents' access to the preview starts off, in the engine and on the switch, until the person turns it
// on (fail closed). Was "... and shares with agents by default", which asserted the switch drawn on before the engine
// had answered.
test("the build preview bar marks the chosen width, counts the console's errors first, and starts with agents shut out", () => {
  const bar = (viewport: "desktop" | "tablet" | "phone", counts: { errors: number; warnings: number; total: number }) =>
    renderToStaticMarkup(
      <bench.PreviewBar go={() => {}} viewport={viewport} choose={() => {}} counts={counts} drawer={false} toggle={() => {}} />,
    );
  const phone = bar("phone", { errors: 2, warnings: 5, total: 9 });
  assert.match(phone, /title="Phone, 390 wide" aria-label="Phone, 390 wide" aria-pressed="true"/);
  assert.match(phone, /title="Desktop" aria-label="Desktop" aria-pressed="false"/);
  assert.match(phone, /<b class="red">2<\/b>/);
  assert.match(phone, /aria-pressed="false" title="Agents cannot inspect this preview"/);
  // No project script found yet: nothing to run.
  assert.doesNotMatch(phone, /Run preview|Stop preview/);
  assert.match(bar("desktop", { errors: 0, warnings: 3, total: 3 }), /<b class="warn">3<\/b>/);
  assert.doesNotMatch(bar("desktop", { errors: 0, warnings: 0, total: 4 }), /<b /);
  // An open console takes its room from the page, below it.
  assert.match(rule(".viewport:has(+ .consoleDrawer)"), /margin-bottom: 0/);
});
test("the share switch shows what the engine holds: a failed ask keeps the state it had and says why", async () => {
  const fails = async () => {
    throw Error("Engine unavailable");
  };
  // Turning sharing on fails: it stays off, never shown on while agents are refused.
  assert.deepEqual(await bench.shareWith(true, false, fails), { shared: false, error: "Could not change agents' access: Engine unavailable" });
  // Turning it off fails: it still shows on, so the person knows agents may still look.
  assert.deepEqual(await bench.shareWith(false, true, fails), { shared: true, error: "Could not change agents' access: Engine unavailable" });
  // The engine's answer wins over what was asked, and anything but a plain yes is off.
  assert.deepEqual(await bench.shareWith(true, false, async () => ({ shared: false })), { shared: false });
  assert.deepEqual(await bench.shareWith(true, false, async () => ({ shared: true })), { shared: true });
  assert.deepEqual(await bench.shareWith(true, false, async () => ({})), { shared: false });
  assert.deepEqual(await bench.shareWith(true, false, async () => null as never), { shared: false });
});
test("when the preview cannot be read the bar asks the engine to shut agents out, and never says off unless it is", async () => {
  const asked: boolean[] = [];
  // The engine answers: off, as it says.
  assert.deepEqual(await bench.shutAgentsOut(async (on) => (asked.push(on), { shared: false })), { shared: false });
  assert.deepEqual(asked, [false]);
  // The engine cannot be reached either: it may still be sharing, so the switch shows on, with why.
  const unknown = await bench.shutAgentsOut(async () => {
    throw Error("Engine unavailable");
  });
  assert.deepEqual(unknown, { shared: true, error: "Could not change agents' access: Engine unavailable" });
  const src = readFileSync(new URL("../src/workbench.tsx", import.meta.url), "utf8");
  assert.match(src, /setDev\(null\);\n\s*const done = await shutAgentsOut\(/, "a failed read shuts agents out through the engine");
  // An agent's look always shows its badge: the engine only lets one through while sharing is on.
  assert.match(src, /\{looking \? \(\n\s*<span className="agentBadge"/);
  assert.doesNotMatch(src, /looking && shared/);
});
test("Stop marks the dev server stopped only once the engine stopped it", async () => {
  const ready = { state: "ready" as const, url: "http://localhost:5173/" };
  assert.deepEqual(await bench.stopServer(ready, async () => null), { server: { state: "stopped" } });
  const failed = await bench.stopServer(ready, async () => {
    throw Error("Access is denied");
  });
  assert.deepEqual(failed, { server: ready, error: "Could not stop the dev server: Access is denied" });
});
test("a preview that did not load shows why and a Retry over the page, not a blank pane", () => {
  const html = renderToStaticMarkup(
    <bench.LoadFailed failure={{ url: "http://localhost:5173/", description: "ERR_CONNECTION_REFUSED" }} retry={() => {}} />,
  );
  // Not role="alert": the app draws an alert as a toast at the window's foot, and this belongs over the page.
  assert.match(html, /^<div class="previewFailed" aria-live="assertive">/);
  assert.match(html, /localhost:5173 did not load/);
  assert.match(html, /ERR_CONNECTION_REFUSED/);
  assert.match(html, /<button type="button"><svg[^]*<span>Retry<\/span><\/button><\/div>$/);
  assert.match(rule(".previewFailed"), /\n\s*background: var\(--bg\);/);
  // The Browser draws it in the page's place whenever the host reports a failed load.
  const bench_ = readFileSync(new URL("../src/workbench.tsx", import.meta.url), "utf8");
  assert.match(bench_, /ev\.topic === "preview\.failed"/);
  assert.match(bench_, /\{failed && html == null && \(\n\s*<LoadFailed /);
});

test("a sign-in page that wants a passkey says the preview cannot, and opens the page it began on in the browser", () => {
  const opened: string[] = [];
  const note = (from: string) => bench.SignInNote({
    signin: { url: "https://accounts.google.com/v3/signin/challenge/pk", from }, open: (href: string) => opened.push(href),
  });
  const html = renderToStaticMarkup(note("http://localhost:3000/"));
  assert.match(html, /^<div class="previewNote" role="status">/);
  assert.match(html, /accounts\.google\.com may ask for a passkey, which the preview cannot use\. Sign in with your own browser instead\./);
  assert.match(html, /<span>Open in browser<\/span>/);
  assert.match(rule(".previewNote"), /\n\s*background: var\(--bg\);/);
  // The button opens the app's own page, never the sign-in's address with its one-time state.
  const click = (note("http://localhost:3000/") as any).props.children[1].props.onClick;
  click();
  (note("") as any).props.children[1].props.onClick();
  assert.deepEqual(opened, ["http://localhost:3000/", "https://accounts.google.com/v3/signin/challenge/pk"]);
  const bench_ = readFileSync(new URL("../src/workbench.tsx", import.meta.url), "utf8");
  assert.match(bench_, /ev\.topic === "preview\.signin"/);
});

test("a side thread takes a follow-up in place, sent to that side thread on the model it already runs", () => {
  assert.deepEqual(app.sideSend("7", "  try the other store "),
    { thread_id: "7", worktree: false, model: "", effort: "", text: "try the other store" });
  const box = renderToStaticMarkup(<bench.SideComposer title="Fix the flaky test" running send={async () => {}} />);
  // Changed expectation: it was a box of its own, squarer than the chat's with a square send, and read as another
  // control. It now wears the chat composer's own box and round send, with nothing under it.
  assert.match(box, /^<form class="composer sideComposer"/);
  assert.match(box, /aria-label="Message Fix the flaky test"/);
  assert.match(box, /placeholder="Message side thread..."/);
  // An empty running composer puts Stop in the send slot.
  assert.match(box, /class="primary send" title="Stop"/);
  assert.match(box, /class="add" title="Attach files"/);
  assert.match(renderToStaticMarkup(<bench.SideComposer title="x" running={false} send={async () => {}} />),
    /<button type="submit" class="primary send" aria-label="Send" disabled="">/);
  assert.doesNotMatch(box, /footer|branch/i, "no strip under it");
  assert.match(renderToStaticMarkup(<bench.SideComposer title="x" running={false} send={async () => {}} />),
    /placeholder="Send a follow-up..."/);
  // The fill, edge and focus are .composer's own (light and dark); the corners, inset and send match the chat's.
  const side = rule(".sideComposer"), chat = rule(".chat:not(.new) .composer");
  assert.equal(side.match(/\n\s*border-radius: ([^;]+);/)?.[1], chat.match(/\n\s*border-radius: ([^;]+);/)?.[1]);
  assert.match(side, /\n\s*padding: var\(--cz-in\);/);
  assert.match(rule(".composerArea"), new RegExp("\\n\\s*" + side.match(/\n\s*(--cz-in: [^;]+;)/)![1].replace(/[()]/g, "\\$&")));
  assert.doesNotMatch(side, /background|box-shadow/, "it takes the composer's own");
  const send = rule(".sideComposer .send"), chatSend = rule(".composeBar .add,\n.composeBar .send");
  for (const prop of ["width", "height"]) assert.equal(px(send, prop), px(chatSend, prop), prop);
  assert.match(send, /\n\s*border-radius: 50%;/);
  assert.equal(px(rule(".sideComposer textarea"), "min-height"), px(rule(".chat:not(.new) .composer textarea"), "min-height"));
});

test("Overview docks only where the chat stays centred beside it, and floats over a veiled chat below it", () => {
  // Changed expectation: Overview used to dock from 1064px of workspace and move the column left of it, so opening it
  // pulled the thread and the composer off the pane's centre. The chat stays centred on its pane: Overview docks only
  // where the 744px column, its 28px gutters and a 264px Overview fit on each side of the centred column (1328px), and
  // is a drawer over the chat below that. The column still never narrows.
  assert.equal(app.overviewFits(1327), false);
  assert.equal(app.overviewFits(1328), true);
  assert.equal(app.overviewFits(1440 - 304 - 2), false, "the default 1440px window with the default sidebar draws it");
  assert.match(rule(".chat[data-beside]"), /\n\s*padding-inline: calc\(var\(--chat-inset\) \+ var\(--ow\)\);/,
    "the column clears it and keeps the pane's centre");
  assert.doesNotMatch(css, /\.beside|100cqi - 2 \* var\(--ow\)/, "nothing narrows the column for Overview");
  assert.match(rule('.overview[data-drawer="open"]'), /\n\s*box-shadow: var\(--pop-shadow\), 0 0 0 100vmax var\(--veil\);/);
  assert.match(css, /\n\s*--veil: color-mix\(in srgb, var\(--bg2\) 55%, transparent\);/);
  // Its sections are flat cards of their own, apart, with no rules or hairlines between them.
  const section = rule(".overview .ovSection");
  assert.match(section, /\n\s*border-radius: var\(--r-xs\);/);
  assert.match(section, /\n\s*background: color-mix\(in srgb, var\(--s1\) 70%, transparent\);/);
  assert.match(section, /\n\s*margin-bottom: 12px;/);
  assert.doesNotMatch(section, /box-shadow|border:/);
  assert.doesNotMatch(css, /\.ovSection \+ \.ovSection \{[^}]*border-top/);
});

test("a press on the Overview button opens or shuts the drawer at once, whatever a hover timed before it", (t) => {
  // A hover peeks after a rest. A peek timed before a press used to land after it: shut with a press, the drawer came
  // back as a peek.
  t.mock.timers.enable({ apis: ["setTimeout"] });
  let drawer: "" | "peek" | "open" = "";
  const moves = app.drawerMoves((next) => (drawer = next(drawer)), { current: 0 });
  moves.press(true);
  assert.equal(drawer, "open");
  moves.peek(false);
  moves.peek(true);
  moves.press(false);
  t.mock.timers.tick(1000);
  assert.equal(drawer, "", "the pointer left and came back, then pressed to shut: it stays shut");
  moves.peek(true);
  t.mock.timers.tick(300);
  assert.equal(drawer, "peek", "a rest on the button peeks");
  moves.press(true);
  moves.peek(false);
  t.mock.timers.tick(1000);
  assert.equal(drawer, "open", "leaving does not shut a drawer pressed open");
  moves.press(false);
  assert.equal(drawer, "");
});

// The launcher now has two actions. The shared pill keeps a chevron from floating between files.
test("artifact launchers wrap as split pills with a divider and independent hover states", () => {
  const group = rule(".artifactChipGroup");
  assert.match(group, /border-radius: var\(--pill\);/);
  assert.match(group, /background: var\(--s1\);/);
  assert.match(group, /border: var\(--hairline\) solid var\(--line\);/);
  assert.doesNotMatch(group, /box-shadow/);
  assert.match(rule(".artifactChipRow"), /flex-wrap: wrap;/);
  assert.match(rule(".artifactChipGroup > .artAct"), /border-left: var\(--hairline\) solid var\(--line\);/);
  assert.match(rule(".artifactChip"), /padding: var\(--space-10\) var\(--space-16\);/);
  assert.match(rule(".artifactChipGroup > button:hover"), /background: var\(--s2\);/);
});

test("approvals, the files card and the waiting line are flat square cards, never pills", () => {
  // As the site's actions and Tesla's: an opaque fill, no border, 4px corners, generous padding.
  for (const card of [".changed,\n.approval", ".waitingOn"]) {
    const r = rule(card);
    assert.match(r, /\n\s*border-radius: var\(--r-xs\);/, card);
    assert.match(r, /\n\s*background: var\(--s1\);/, card);
    assert.match(r, /\n\s*border: 0;/, card);
    assert.doesNotMatch(r, /box-shadow/, card);
  }
  // Pop-ups wear no coloured side bar, and a launcher no clip glyph: it wears its kind's glyph (the test above).
  assert.doesNotMatch(css, /inset 2px 0 0 var\(--plan\)/);
  const main = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(main, /Paperclip/);
  assert.doesNotMatch(css, /\n\.transcript \.changed \{[^}]*(border-radius|background)/, "the files card takes the shared card");
});

test("Overview marks remote subagents and leaves local ones unmarked", () => {
  const agents = [{ id: "7", title: "Check the build", machine_name: "Studio", running: true }, { id: "8", title: "Review", done: true }];
  const html = renderToStaticMarkup(<bench.Overview thread={{}} machine="This computer" branch="main" changes={[]} agents={agents}
    pending={[]} plans={[]} open={none} close={none} />);
  assert.equal(html.match(/class="machineBadge"/g)?.length, 1);
  assert.match(html, />Studio</);
  for (const selector of [".machineBadge", ".machineBadge svg", ".overview .ovRow:has(.machineBadge)", ".waitingOn:has(.machineBadge)"]) {
    assert.match(block(selector), /var\(--/);
    assert.doesNotMatch(block(selector), /\dpx\b/);
  }
});

test("Overview names each subagent's model first, then what it works on", () => {
  const agents = [{ id: "7", title: "Fix the flaky test", model: "Opus", running: true }, { id: "8", title: "", model: "Haiku", done: true }];
  const html = renderToStaticMarkup(<bench.Overview thread={{}} machine="This computer" branch="main" changes={[]} agents={agents}
    pending={[]} plans={[]} open={none} close={none} />);
  assert.match(html, /<span class="ovModel">Opus<\/span>Fix the flaky test/);
  assert.match(html, />Haiku</, "a subagent with no title is its model");
  assert.match(rule(".ovModel"), /var\(--mono\)/);
});

const overview = (props: Data = {}) => renderToStaticMarkup(<bench.Overview thread={{}} machine="Build Box" branch="feature/titles"
  changes={[]} agents={[]} pending={[]} plans={[]} open={none} close={none} {...props} />);
// One Overview section by its title: from its heading to the end of its card.
const card = (html: string, title: string) => {
  const at = html.indexOf("<h4><span>" + title + "</span>");
  return at < 0 ? "" : html.slice(at, html.indexOf("</section>", at));
};

test("Overview's Plan Usage is the one plan the thread draws on, never another account's", () => {
  const limits = [
    { provider: "claude", account_id: "work", account_label: "Work", windows: [{ label: "Session", used_pct: 10 }] },
    { provider: "claude", account_id: "home", account_label: "Home", windows: [{ label: "Session", used_pct: 40 }] },
    { provider: "codex", account_id: "cx", account_label: "Lab", windows: [{ label: "Weekly", used_pct: 5 }] },
  ];
  const accounts = [
    { provider: "claude", accounts: [{ id: "work", is_default: true }, { id: "home" }] },
    { provider: "codex", accounts: [{ id: "cx", is_default: true }] },
  ];
  const ids = (plans: Data[]) => plans.map((a) => a.account_id);
  assert.deepEqual(ids(bench.threadPlans(limits, accounts, "claude", "home")), ["home"], "the account the thread is pinned to");
  assert.deepEqual(ids(bench.threadPlans(limits, accounts, "claude")), ["work"], "unpinned, the provider's default");
  assert.deepEqual(ids(bench.threadPlans(limits, accounts, "claude", "cx")), ["work"],
    "a pin on another provider's account: this provider's default, as a failover run takes it");
  assert.deepEqual(bench.threadPlans(limits, accounts, undefined, "home"), [], "no provider, no plan");
  assert.deepEqual(bench.threadPlans(limits, [], "claude", "home"), [],
    "no account known here (another computer runs the thread): none, not this computer's plans");
  assert.deepEqual(bench.threadPlans(limits.slice(1), accounts, "claude"), [], "its account reports no limit: none, not the next one");
  // The open thread's Overview gets every plan, this computer's accounts unless another computer runs the thread, and
  // the thread's provider; it asks for the thread's pin itself and draws only threadPlans' answer.
  assert.match(source, /limits=\{limits\}\s*accounts=\{remote \? \[\] : accounts\}\s*provider=\{planner\}/);
  assert.match(benchSource, /useQuery<\{ account_id: string \} \| null>\(accounts\.length \? "accounts_pinned" : "", \{ thread: props\.thread\.id \}\)/);
  assert.match(benchSource, /plans=\{threadPlans\(limits, accounts, provider, pin\?\.account_id\)\}/);
  // The plan's provider and account name the card; its windows follow with no line of their own above them.
  const one = overview({ plans: [limits[0]] });
  assert.match(card(one, "Plan Usage"), /^<h4><span>Plan Usage<\/span><span class="ovCount">Claude Work<\/span><\/h4>/);
  assert.equal(one.match(/class="quotaBar" data-provider="claude"/g)?.length, 1);
  assert.doesNotMatch(one, /usageWho|>Home<|>Lab</);
  assert.doesNotMatch(overview(), /Plan Usage/, "no plan for the thread: no card, rather than another plan");
});

test("Overview's Environment holds the change: the branch and its total, three files under it, then Review all", () => {
  const changes = ["a.ts", "b.ts", "c.ts", "d.ts", "e.ts"].map((n, i) => ({ name: "src/" + n, add: i + 1, del: 1 }));
  const html = overview({ thread: { pr_number: 12, pr_state: "open" }, changes });
  assert.equal(card(html, "Changed"), "", "no Changed card of its own");
  const env = card(html, "Environment");
  assert.match(env, /feature\/titles[^]*?>\+15<[^]*?>−5<[^]*?>a\.ts<[^]*?>\+1<[^]*?>b\.ts<[^]*?>c\.ts<[^]*?Review all 5[^]*?Build Box[^]*?#12/);
  assert.doesNotMatch(env, /d\.ts|e\.ts/, "three files, the rest behind Review all");
  const two = card(overview({ changes: changes.slice(0, 2) }), "Environment");
  assert.match(two, />a\.ts<[^]*?>b\.ts<[^]*?Build Box/);
  assert.doesNotMatch(two, /Review all/, "every file shows: the branch row already opens Changes");
  assert.match(card(overview(), "Environment"), /feature\/titles[^]*?Clean[^]*?Build Box/);
  // Lighter: each card hugs its rows, its heading no taller than the base one.
  assert.match(rule(".overview .ovSection"), /\n\s*padding: var\(--space-4\);/);
  assert.doesNotMatch(css, /\n\.overview \.ovSection h4 \{/);
});

test("Overview's Output lists what the thread keeps running: an address it serves, a command and its newest line", () => {
  const opened: Data[] = [], browsed: string[] = [];
  const servers = [
    { id: "app-7", label: "localhost:4321", address: "http://localhost:4321/", is_server: true, tool_target: "preview" },
    { id: "thread-7", label: "Update page titles", address: "local", is_server: false, tool_target: "claude" },
  ];
  const runs = [
    { id: 3, folder: "/w/Studio", name: "npm run dev", command: "npm run dev", kind: "dev", state: "running", code: null, started: 1, ended: null },
    { id: 2, folder: "/w/Studio", name: "npm test", command: "npm test", kind: "test", state: "succeeded", code: 0, started: 1, ended: 2 },
  ];
  const rows = bench.outputOf(servers, runs as any, { 3: "ready in 412 ms" }, (p) => opened.push(p), (u) => browsed.push(u));
  assert.deepEqual(rows.map(({ go, ...r }) => r), [
    { id: "app-7", name: "localhost:4321", server: true },
    { id: "run-3", name: "npm run dev", line: "ready in 412 ms", server: false },
  ], "addresses it serves, then commands still running; not the thread itself, not a run that ended");
  rows[0].go();
  rows[1].go();
  assert.deepEqual(browsed, ["http://localhost:4321/"], "an address opens in the Browser");
  assert.deepEqual(opened, [{ tool: "Terminal", run: 3 }], "a command opens its output in the Terminal");
  const html = overview({ running: rows, agents: [{ id: "8", title: "Review", done: true }] });
  const output = card(html, "Output");
  assert.match(output, /^<h4><span>Output<\/span><span class="ovCount">2<\/span><\/h4>/);
  assert.match(output, /<span class="ovLabel"><span class="mono">localhost:4321<\/span><\/span>/);
  assert.match(output, /<span class="ovLabel"><span class="mono">npm run dev<\/span><span class="ovLast">ready in 412 ms<\/span><\/span>/);
  assert.doesNotMatch(output, /class="[^"]*\bspin\b/, "nothing in Output moves");
  const order = ["Environment", "Output", "Agents", "Context"].map((t) => html.indexOf("<h4><span>" + t + "</span>"));
  assert.deepEqual([...order].sort((a, b) => a - b), order, "Output sits where Changed did, above Agents");
  assert.ok(order[0] >= 0);
  assert.equal(card(overview(), "Output"), "", "nothing running: no Output card");
  // A run's newest line, as a terminal would show it: colours and carriage-return redraws gone, blank lines skipped.
  assert.equal(bench.lastLine("\x1b[32m  VITE v6 ready\x1b[0m\r\n\n  GET /settings 200 in 18 ms\r\n \n"), "GET /settings 200 in 18 ms");
  assert.equal(bench.lastLine("building 50%\rbuilding 100%"), "building 100%");
  assert.equal(bench.lastLine(""), "");
  assert.match(block(".ovLast"), /var\(--mono\)/);
  assert.match(block(".ovLast"), /color: var\(--t3\)/);
});

test("Overview opens on one plain sentence about the thread, shown only where the panel has room for it", () => {
  const changes = [{ name: "src/a.ts", add: 1, del: 0 }, { name: "src/b.ts", add: 2, del: 0 }];
  assert.equal(bench.sumUp({ thread: { pr_number: 482, pr_state: "open" }, machine: "This computer", changes: [...changes, ...changes], agents: [] }),
    "4 files changed on This computer; PR #482 is open.");
  assert.equal(bench.sumUp({ thread: {}, machine: "Build Box", changes: changes.slice(1), agents: [{ running: true }, { running: true }, {}] }),
    "1 file changed on Build Box; 2 side threads running.");
  assert.equal(bench.sumUp({ thread: { pr_number: 9, pr_state: "merged" }, machine: "Build Box", changes: [], agents: [] }),
    "No files changed on Build Box; PR #9 is merged.");
  assert.match(overview({ changes }), /<div class="scroll"><p class="ovSay">2 files changed on Build Box\.<\/p>/);
  // Hidden unless the panel is tall enough: a container query on Overview's own size, no script measuring it.
  assert.match(rule(".overview"), /\n\s*container: overview \/ size;/);
  const say = rule(".ovSay");
  assert.match(say, /\n\s*display: none;/);
  assert.match(say, /\n\s*color: var\(--t2\);/);
  assert.match(css, /\n@container overview \(min-height: \d+px\) \{\n {2}\.ovSay \{\n {4}display: block;/);
});

test("an agent's questions pop up one at a time, each answer a flat tile, then go together", () => {
  const question = {
    item: { id: 3, thread_id: 7, label: "Question", tool: "AskUserQuestion" }, vendor: true, fields: [
      { id: "store", label: "Which store?", type: "pick", options: ["SQLite", "Postgres"] },
      { id: "extras", label: "Which extras?", type: "picks", options: ["Backups", "Metrics"] },
      { id: "name", label: "Name it" },
    ],
  };
  const html = renderToStaticMarkup(<thread.Approval question={question} refresh={none} />);
  assert.match(html, /^<form class="approval ask enter">/);
  assert.match(html, /<span class="askStep num">1 of 3<\/span>/);
  assert.match(html, /<fieldset><legend>Which store\?<\/legend><label class="askOption"><input required="" type="radio" name="store" value="SQLite"\/><span>SQLite<\/span><\/label>/);
  assert.match(html, /<fieldset hidden=""><legend>Which extras\?/, "later questions wait their turn");
  assert.match(html, /<button type="button" class="primary">Next<\/button>/);
  assert.doesNotMatch(html, />Back<|Send answers/);
  const one = renderToStaticMarkup(<thread.Approval question={{ ...question, fields: question.fields.slice(0, 1) }} refresh={none} />);
  assert.doesNotMatch(one, /askStep|>Next</);
  assert.match(one, /Send answers/);
  assert.match(rule(".ask .askOption"), /\n\s*border-radius: var\(--r-xs\);/);
  assert.match(rule(".approval button"), /\n\s*border-radius: var\(--r-xs\);/, "its actions are square too");
  assert.match(rule(".ask fieldset[hidden]"), /display: none/);
  assert.match(rule(".approval.ask"), /\n\s*box-shadow: var\(--pop-shadow\);/, "it floats over the composer");
});

test("a form a server or agent asks for says who asks and what, above its fields", () => {
  const fields = [{ id: "project", label: "Project", type: "text" }];
  const asked = { item: { id: 4, thread_id: 7, label: "Tracker: Which project?", tool: "elicitation" }, vendor: true, fields };
  assert.match(renderToStaticMarkup(<thread.Approval question={asked} refresh={none} />), /<b>Tracker: Which project\?<\/b>/);
  const other = { ...asked, item: { ...asked.item, label: "AskUserQuestion", tool: "AskUserQuestion" } };
  assert.match(renderToStaticMarkup(<thread.Approval question={other} refresh={none} />), /<b>Question<\/b>/);
});

test("a linked computer's question offers only Decline and a one-time Approve, with no raw input", () => {
  const local = { item: { id: "q1", thread_id: 7, label: "Run git fetch", tool: "Bash", input: { command: "git fetch" } }, vendor: false, once: null };
  const control = renderToStaticMarkup(<thread.Approval question={local} refresh={none} />);
  assert.match(control, />Always allow</, "control: a local question may be allowed always");
  assert.match(control, /<pre>/);
  const device = {
    item: { id: "device:dev-1:r1:ap1", thread_id: 7, label: "Delete stale.txt?", tool: "device", input: null },
    vendor: false, fields: null, once: "Asked on Home PC. Your answer covers this request only.",
    device: { key: "ab", name: "Home PC" },
  };
  const html = renderToStaticMarkup(<thread.Approval question={device} refresh={none} />);
  assert.match(html, /<b>Delete stale\.txt\?<\/b>/);
  assert.match(html, /<p>Asked on Home PC\. Your answer covers this request only\.<\/p>/);
  assert.doesNotMatch(html, /Always allow|<pre>/);
  assert.match(html, />Decline</);
  assert.match(html, />Approve</);
});

test("side threads open from a button in the thread's header, never a strip laid over the messages", () => {
  const one = renderToStaticMarkup(<bench.SideThreads agents={[{ id: "7", title: "Fix the tests", model: "opus", running: true }]}
    pending={[]} open={none} />);
  assert.match(one, /^<button[^>]*class="tb"[^>]*aria-expanded="false"[^>]*>.*1 side thread<\/button>$/);
  const two = renderToStaticMarkup(<bench.SideThreads agents={[{ id: "7" }, { id: "8" }]} pending={[]} open={none} />);
  assert.match(two, />2 side threads<\/button>$/);
  assert.equal(renderToStaticMarkup(<bench.SideThreads agents={[]} pending={[]} open={none} />), "");
  const app = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(app, /className="agents/, "no side-thread strip above the transcript");
  const header = app.slice(app.indexOf("<header>"), app.indexOf("</header>"));
  assert.match(header, /<SideThreads agents=\{children\}/);
});

test("an artifact made of blocks draws each block, never its JSON", async () => {
  const { blockPage, BlockView } = await import("../src/blocks");
  const payload = JSON.stringify({
    title: "Launch review",
    source: "docs/launch.md",
    blocks: [
      { kind: "image", data: { path: "shots/home.png", caption: "The home screen" } },
      { kind: "links", data: { items: [{ label: "Release notes", href: "https://example.test/notes" }, { label: "Settings", href: "sequence://settings/general" }] } },
      { kind: "heading", data: { text: "Numbers", level: 2 } },
      { kind: "text", data: { text: "Two **bold** words." } },
      { kind: "kv", data: { items: [{ k: "Build", v: "green" }] } },
      { kind: "table", data: { cols: ["Name", "State"], rows: [["api", "up"]] } },
      { kind: "mystery", data: { x: 1 } },
    ],
  });
  const page = blockPage(payload)!;
  assert.equal(page.title, "Launch review");
  assert.equal(page.blocks.length, 7);
  for (const text of [undefined, "", "# Notes", "{}", '{"blocks":"no"}', '{"blocks":[{"data":{}}]}', "{not json"])
    assert.equal(blockPage(text), undefined, String(text));
  const html = renderToStaticMarkup(<BlockView page={page} project="/work/app" />);
  assert.doesNotMatch(html, /&quot;kind&quot;|"kind"|&quot;blocks&quot;/, "no raw document");
  assert.match(html, /<h1[^>]*>Launch review<\/h1>/);
  assert.match(html, /docs\/launch\.md/);
  // The picture loads through the engine from the project; until then it holds its place, captioned.
  assert.match(html, /<figure class="blockImage">[^]*?Loading image[^]*?<figcaption>The home screen<\/figcaption><\/figure>/);
  // Web links are buttons that open in the browser; a link into the app is named, not dead text.
  assert.match(html, /<button[^>]*class="blockLink"[^>]*>[^]*?Release notes[^]*?example\.test/);
  assert.match(html, /Settings/);
  assert.match(html, /<h2[^>]*>Numbers<\/h2>/);
  assert.match(html, /<strong>bold<\/strong>/);
  assert.match(html, /<dt>Build<\/dt><dd>green<\/dd>/);
  assert.match(html, /<th>Name<\/th><th>State<\/th>[^]*<td>api<\/td><td>up<\/td>/);
  // A kind this view does not know folds its own data away, labelled.
  assert.match(html, /<details class="blockOther"><summary>mystery<\/summary>/);
  // A data: picture draws at once.
  const inline = renderToStaticMarkup(<BlockView project={undefined}
    page={{ blocks: [{ kind: "image", data: { path: "data:image/png;base64,iVBORw0KGgo=", caption: "dot" } }] }} />);
  assert.match(inline, /<img[^>]*src="data:image\/png;base64,iVBORw0KGgo="[^>]*alt="dot"/);
  // The drawer hands a block document to this view and anything else to the Markdown reply.
  const bench = readFileSync(new URL("../src/workbench.tsx", import.meta.url), "utf8");
  assert.match(bench, /blockPage\(panel\.markdown\)/);
});

test("a channel row and a Pilot row both show their tile, their name and the newest message", () => {
  const last = { thread_id: 7, message_id: 40, sender_name: "Maya", preview: "hi how are you guys", timestamp: Date.now() - 120e3, unread: 2 };
  const channel = renderToStaticMarkup(
    <app.Room face={<span className="chTile" />} name="general" last={last} quiet="No messages yet" open={false} />,
  );
  assert.match(channel, /class="chTile"/);
  assert.match(channel, /<b>general<\/b>/);
  assert.match(channel, /Maya: hi how are you guys/);
  assert.match(channel, /<time>2m<\/time>/, "when it was said");
  assert.match(channel, /class="dot"/, "an unread message shows the dot");
  const quiet = renderToStaticMarkup(<app.Room face={null} name="general" quiet="No messages yet" open={false} />);
  assert.match(quiet, /<small>No messages yet<\/small>/, "an empty channel says so quietly");
  assert.doesNotMatch(quiet, /class="dot"/);
  const pilot = renderToStaticMarkup(
    <app.Room face={null} name="Ada" last={{ ...last, sender_name: "Ada", preview: "Shipped the fix." }} quiet="Reviewer" open />,
  );
  assert.match(pilot, /Ada: Shipped the fix\./, "a Pilot row reads its DM the same way");
  assert.doesNotMatch(pilot, /class="dot"/, "the open row is being read");
  assert.match(renderToStaticMarkup(<app.Room face={null} name="Ada" quiet="Reviewer" open={false} />), />Reviewer</,
    "a Pilot with no messages shows its role");
  // The person's own line has no sender to repeat when the store has no name for it.
  assert.equal(said({ ...last, sender_name: "" }), "hi how are you guys");
});

test("channels, Pilots and coding threads tell the person the same way when something moves out of sight", () => {
  const room = (thread_id: number, timestamp: number, unread: number, message_id = 40) =>
    ({ thread_id, message_id, sender_name: "Maya", preview: "hi how are you guys", timestamp, unread });
  const row = (id: string, status: string, last_at_ms = 1) => ({ id, title: "Fix login", status, last_at_ms });
  const home = (at: number, unread: number, status: string, pilotAt = 1, last_at_ms = 1) => ({
    projects: [], spaces: [], pending: [],
    workbench: { threads: [row("3", status, last_at_ms)] },
    channels: [{ id: "n7", title: "general", last: room(7, at, unread) }],
    pilots: [{ id: "ada", name: "Ada", role: "Reviewer", agent: "claude", last: room(9, pilotAt, pilotAt > 1 ? 1 : 0) }],
  }) as any;
  const was = home(1, 0, "Working");
  assert.deepEqual(bench.news(was, was), [], "nothing moved");
  assert.deepEqual(bench.news(was, home(5, 1, "Working")), [
    { title: "#general", note: "Maya: hi how are you guys", page: "Thread", thread: "7", kind: "message" },
  ]);
  assert.deepEqual(bench.news(was, home(5, 1, "Working"), "7"), [], "the channel being read says nothing");
  assert.deepEqual(bench.news(was, home(5, 0, "Working")), [], "a line already seen, or the person's own, is no news");
  assert.deepEqual(bench.news(was, home(1, 0, "Working", 5)), [
    { title: "Ada", note: "Maya: hi how are you guys", page: "Pilots", thread: "9", kind: "message" },
  ]);
  const who = { "3": "Claude" };
  assert.deepEqual(bench.news(was, home(1, 0, "Done"), undefined, who), [
    { title: "Claude finished", note: "Fix login", page: "Thread", thread: "3", kind: "done" },
  ]);
  assert.deepEqual(bench.news(was, home(1, 0, "Failed")), [
    { title: "Agent failed", note: "Fix login", page: "Thread", thread: "3", kind: "failed" },
  ]);
  assert.deepEqual(bench.news(was, home(1, 0, "NeedsYou")), [
    { title: "Needs you", note: "Fix login", page: "Thread", thread: "3", kind: "ask" },
  ]);
  assert.deepEqual(bench.news(was, home(1, 0, "Done"), "3"), [], "the open thread is being watched");
  const done = home(1, 0, "Done");
  assert.deepEqual(bench.news(done, home(1, 0, "Done", 1, 9)).length, 1, "a finished thread that ran again says so again");
  assert.deepEqual(bench.news(done, done), [], "a thread that stays finished says it once");
});

test("news is an OS notification in plain words for the window to raise while it is away; in the window only an ask is a notice", () => {
  const pilot = (preview: string, timestamp: number, unread: number) => ({
    projects: [], spaces: [], pending: [], channels: [], workbench: { threads: [] },
    pilots: [{ id: "ada", name: "Ada", role: "Reviewer", agent: "claude",
      last: { thread_id: 9, message_id: timestamp, sender_name: "Ada", preview, timestamp, unread } }],
  }) as any;
  const sent: unknown[] = [];
  g.nova.notify = async (n: unknown) => sent.push(n);
  try {
    bench.tell(pilot("hi", 1, 0), pilot("**Shipped** the `fix`\n\n- tests pass", 5, 1), undefined, {}, none);
  } finally {
    delete g.nova.notify;
  }
  assert.deepEqual(sent, [{ title: "Ada", body: "Shipped the fix tests pass", page: "Pilots", thread: "9" }]);
  // A message shows on its own row with its unread mark: in the window only a thread that needs the person is a notice.
  assert.match(readFileSync(new URL("../src/workbench.tsx", import.meta.url), "utf8"),
    /window\.nova\.notify\?\.\(osNotice\(n\)\)\.catch\(\(\) => \{\}\);\s*if \(n\.kind !== "ask"\) continue;/);
});

test("a Pilot reply that streams in as several rows and then folds raises one toast", () => {
  const pilot = (last: object | null) => ({
    projects: [], spaces: [], pending: [], channels: [], workbench: { threads: [] },
    pilots: [{ id: "ada", name: "Ada", role: "Reviewer", agent: "claude", last }],
  }) as any;
  const reply = (message_id: number, preview: string) =>
    ({ thread_id: 9, message_id, sender_name: "Ada", preview, timestamp: 5000, unread: 1 });
  // What home says on each refresh: the person's question, then the reply's rows as they stream, then its fold. The
  // reply keeps the time it started; only its newest row moves.
  const reads = [
    pilot({ thread_id: 9, message_id: 3, sender_name: "You", preview: "How did it go?", timestamp: 4000, unread: 0 }),
    pilot(reply(10, "The title")),
    pilot(reply(11, "The title change is in")),
    pilot(reply(12, "The title change is in place.")),
    pilot(reply(13, "The title change is in place.")),
  ];
  const toasts = reads.slice(1).flatMap((now, i) => bench.news(reads[i], now));
  assert.deepEqual(toasts, [{ title: "Ada", note: "Ada: The title", page: "Pilots", thread: "9", kind: "message" }]);
});

test("the open channel or Pilot is marked seen up to the row its screen showed, on every newer row", () => {
  const app = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  // The `last` on screen goes as is: thread_mark_seen reads its thread_id and message_id, so a row that came after
  // that read stays unread.
  assert.match(app, /rpc\("thread_mark_seen", reading\)/);
  // Keyed on the newest row, which every streamed row moves; a count or a start time can stand still while rows land.
  assert.match(app, /current\?\.last_at_ms, reading\?\.message_id\]\)/);
});

test("an open thread's composer shows the agent and model it runs on, never the pick made for New thread", () => {
  const global = { provider: "claude", model: "opus", effort: "high" };
  const runsOn = { agent: "codex", model: "gpt-6", effort: "low" };
  assert.deepEqual(app.threadPick(runsOn, undefined, global), { provider: "codex", model: "gpt-6", effort: "low" });
  // A pick made inside the thread wins until the thread runs on it.
  const kept = { provider: "claude", model: "sonnet" };
  assert.equal(app.threadPick(runsOn, kept, global), kept);
  // A thread that names no model runs the app's default for that agent, or that agent's own first model.
  assert.equal(app.threadPick({ agent: "claude", model: "" }, undefined, global), global);
  assert.deepEqual(app.threadPick({ agent: "codex", model: "" }, undefined, global), { provider: "codex", model: "", effort: undefined });
  // Before the thread has loaded nothing says what it runs on yet; the send waits for it (canSend needs detail).
  assert.equal(app.threadPick(undefined, undefined, global), global);
  // The pick applies to the thread it was made in only (it is one pick, not a list kept per thread).
  // Synced threads use the owner's selection with the same per-thread override and no local default.
  assert.match(source, /const threadChoice = kept\?\.thread === thread \? kept\?\.pick : undefined;/);
  assert.match(source, /copied \? threadPick\(hostModels\?\.current \?\? undefined, threadChoice\) :/);
  assert.match(source, /lands === "thread" \? threadPick\(seat, threadChoice, models\.data\?\.defaults\.default\) : pick/);
});

// Dogfooding: a Pilot decides on its own when a message becomes a task (delegate, agent_spawn), so its chat and a
// channel no longer carry a Task switch that started a separate coding thread from the composer.
test("a Pilot's chat and a channel have no Task switch: every send goes to the chat", () => {
  assert.doesNotMatch(source, /Start task|start_pilot_task|setTask|className="task"/);
  assert.doesNotMatch(css, /\.task\b/);
  // The composer's grid has no empty column left where the switch sat.
  assert.match(rule(".chat:not(.new) .composer"), /grid-template-columns: auto minmax\(0, 1fr\) auto auto;/);
});

test("a model picked inside a thread stays with that thread and only New thread rewrites the default", () => {
  // Changed contract: with the Task switch gone a thread's own send always lands in it, so pickScope takes no task flag.
  assert.equal(app.pickScope("12", false), "thread");
  assert.equal(app.pickScope(undefined, true), "default");
  assert.equal(app.pickScope(undefined, false), "draft");
  assert.equal(source.match(/call\("default"/g)?.length, 1);
  assert.match(source, /if \(lands === "thread"\) return pin\(\{ thread, pick: next \}\);/);
  assert.match(source, /if \(effort && lands === "default"\)\s*call\("default"/);
});

test("a provider switch hands off on send, including a provider offered by the selected computer", () => {
  // The host catalog replaces the old restriction to the first agent on a linked thread.
  const send = source.match(/\n  async function send\(\) \{[^]*?\n  \}\n/)?.[0];
  assert.ok(send, "the composer's send");
  assert.doesNotMatch(send, /handoff_preview|warn\(\{|switchNote/);
  assert.match(send, /provider: copied \? threadChoice\?\.provider : provider\.id/);
  assert.doesNotMatch(source, /Sending moves this thread|\bwarning=\{/);
});

test("a turn waiting on its side threads keeps Stop on the composer", () => {
  assert.ok(app.inTurn("Waiting"));
  assert.ok(app.inTurn("Working"));
  assert.ok(!app.inTurn("Done"));
  assert.ok(!app.inTurn(undefined));
  // The composer's running state now goes through threadRunning (a Pilot's DM has no row in the list); it still reads
  // the thread's row status through inTurn, so a turn waiting on side threads keeps Stop.
  assert.ok(app.threadRunning("7", { status: "Waiting" }));
  assert.match(source, /const running = threadRunning\(thread, \{\s*status: current\?\.status,/);
});

test("a chosen computer offers only its own providers in the model picker", () => {
  const list = [{ id: "claude" }, { id: "codex" }, { id: "gemini" }];
  assert.deepEqual(app.offered(list, [{ id: "codex" }]).map((p) => p.id), ["codex"]);
  // An explicitly advertised empty list offers none; undefined (this computer or unknown) offers all.
  assert.deepEqual(app.offered(list, []), []);
  assert.equal(app.offered(list, undefined), list);
  // Hosts use their own offers against the catalog. Send and the model picker share this same list.
  assert.match(source, /providers=\{choices\} model=\{model\}/);
  assert.match(source, /if \(remote\) return \(hostModels\?\.providers \|\| \[\]\)/);
});

test("the plan gauges under an open thread follow that thread's own agent", () => {
  assert.equal(app.planOf([{ provider: "codex", window: "weekly", used_permille: 120 }], "claude"), "codex");
  assert.equal(app.planOf([], "claude"), "claude");
  assert.equal(app.planOf(undefined, "claude"), "claude");
  assert.match(source, /planOf\(thread \? detail\.data\?\.detail\.limits : undefined, provider\?\.id\)/);
  assert.match(source, /provider=\{planner\}\s*account=\{account\}/);
});

test("sidebar threads keep their agent's mark and the composer model button shows text only", async () => {
  assert.equal(renderToStaticMarkup(<app.Glyph id="codex" />), "");
  await app.loadLogo();
  assert.match(renderToStaticMarkup(<app.Glyph id="codex@ab12cd34" />), /data-logo="codex"/);
  assert.equal(renderToStaticMarkup(<app.Glyph />), "");
  // Restore the visible computer from v0.3.8, keeping folder clutter and the later hosted outline out.
  const body = source.slice(source.indexOf("function row(t: Thread & Data)"));
  const row = body.slice(0, body.indexOf("\n    return (\n      <section"));
  assert.ok(row.includes('className="threadRow"'), "the row's source");
  for (const clutter of ["<FolderOpen", "title={folder}", "data-hosted"])
    assert.ok(!row.includes(clutter), "the sidebar row draws no " + clutter);
  assert.doesNotMatch(css, /\.threadRow\[data-hosted\]/);
  const bottom = row.match(/<span className="rowMeta">\s*(<OwnerIcon[^]*?)<\/span>\s*<\/button>/)?.[1];
  assert.ok(bottom, "the row's bottom line starts with its computer");
  assert.match(bottom, /<OwnerIcon \/>\s*<span className="truncate">\{[^}]*t\.machine_name/);
  assert.match(bottom, /<Glyph id=\{t\.agent\} \/>\s*$/);
  assert.equal(bottom.match(/<Glyph/g)?.length, 1);
  const mark = rule(".rowMeta .glyph");
  assert.match(mark, /\n\s*margin-left: auto;/);
  assert.match(mark, /\n\s*flex: none;/);
  const model = source.match(/<button\s+className="model"[^]*?<\/button>/)?.[0];
  assert.ok(model);
  assert.match(model, /\{modelName\}/);
  assert.doesNotMatch(model, /<Glyph/);
});

test("failover, provider switches, handoffs and model changes each draw one line in the transcript", async () => {
  const sw = await import("../src/switches");
  const row = (id: number, kind: string, body: object | string, role = "agent") =>
    ({ id, kind, role, created_at: id, body: typeof body === "string" ? body : JSON.stringify(body) });
  const rows = [
    row(1, "text", "go on", "user"),
    row(2, "failover", { type: "failover", from: "claude", to: "codex", note: "Claude hit its limit. Continuing on Codex." }),
    row(3, "provider_switch", { type: "provider_switch", from: "claude", to: "codex", reason: "limit" }),
    row(4, "provider_switch", { type: "provider_switch", from: "codex", to: "gemini", reason: "rate_limit" }),
    row(5, "model_change", { type: "model_change", from: { agent: "gemini", model: "a" }, to: { agent: "gemini", model: "gemini-3-pro", effort: "high" } }),
    row(6, "context_handoff", { type: "context_handoff", run: "r1", from: [{ agent: "gemini" }], to: { agent: "claude", model: "opus" }, state: "pending" }),
    row(7, "text", "next", "user"),
    row(8, "context_handoff_state", { type: "context_handoff_state", run: "r1", state: "delivered" }),
    row(9, "context_handoff", { type: "context_handoff", run: "r2", from: [{ agent: "claude" }], to: { agent: "codex" }, state: "pending" }),
    row(10, "context_handoff_state", { type: "context_handoff_state", run: "r2", state: "failed", reason: "The app closed." }),
    row(11, "context_handoff", { type: "context_handoff", run: "r3", from: [{ agent: "claude" }], to: { agent: "codex" }, state: "failed" }),
    row(12, "context_handoff_again", { type: "context_handoff_again", run: "r3" }),
    row(13, "model_change", "not json"),
  ];
  assert.deepEqual([...sw.switchLines(rows)].map(([id, l]) => [id, l.text, !!l.failed]), [
    [2, "Claude hit its limit. Continuing on Codex.", false],
    // The switch that repeats its failover's hop is said once.
    [4, "Switched to Gemini after a rate limit", false],
    [5, "Switched to Gemini gemini-3-pro high", false],
    // A handoff reads at its newest state; one sent again is not drawn.
    [6, "Handed off to Claude opus", false],
    [9, "Handoff to Codex failed: The app closed.", true],
    // A row that does not parse, or names no agent it went to, draws nothing.
  ]);
  const turn = rows.slice(0, 6);
  const inside = renderToStaticMarkup(<sw.default turn={turn} all={rows} />);
  const closing = renderToStaticMarkup(<sw.default turn={turn} all={rows} late />);
  assert.equal(inside.match(/class="switchLine" role="separator"/g)?.length, 2);
  assert.match(inside, /Continuing on Codex/);
  assert.doesNotMatch(inside, /Handed off/);
  assert.equal(closing.match(/class="switchLine"/g)?.length, 2);
  assert.match(closing, /Switched to Gemini gemini-3-pro high.*Handed off to Claude opus/);
  assert.doesNotMatch(inside + closing, /\u00b7/);
  assert.match(threadSource, /<Switches turn=\{turn\} all=\{shown\} \/>/);
  assert.match(threadSource, /<Switches turn=\{turn\} all=\{shown\} late \/>/);
});

test("a pick made in a thread goes once it is sent and when the person leaves the thread", () => {
  // One pick for one thread: reopening a thread after a failover finished reads what it runs on now.
  assert.doesNotMatch(source, /useState<Record<string, Data>>\(\{\}\)/);
  const go = source.slice(source.indexOf("function go(page: string"), source.indexOf("function go(page: string") + 300);
  assert.match(go, /pin\(undefined\);/);
  // The send's new-thread branch no longer names a Task switch (gone with it): the pick still goes right before it.
  assert.match(source, /pin\(undefined\);\s*if \(!thread\)/);
});

// A switch used to be confirmed above the composer, keyed by thread, agent, model and last move, after a preview that
// could answer late. The pick is the answer now, so neither the key nor the late preview has anything to guard.
test("a switch is never confirmed, so no confirmation key or late preview remains", () => {
  assert.ok(!("handKey" in app));
  assert.doesNotMatch(source, /\bhandKey\b|\bhanding\b|\bwarn\(|const was = place\.current\.visit;/);
});

test("New thread on a computer that runs none of the picked agents says so and does not send", () => {
  const here = [{ id: "claude" }, { id: "codex" }];
  assert.equal(app.offerNote(here, "claude", undefined, "Studio"), undefined);
  assert.equal(app.offerNote(here, "claude", [{ id: "claude" }], "Studio"), undefined);
  assert.equal(app.offerNote(here, "claude", [{ id: "codex" }], "Studio"), "Studio does not run Claude. Pick another model.");
  assert.equal(app.offerNote(here, "claude", [{ id: "kiro" }], "Studio"),
    "Studio runs none of the agents set up here. Choose another computer.");
  assert.equal(app.offerNote(here, "claude", [], "Studio"),
    "Studio runs none of the agents set up here. Choose another computer.");
  // A remote follow-up needs the saved key even after a different new-thread destination was picked.
  assert.match(source, /const remoteKey = thread \? current\?\.machine_key : machine === "local" \? undefined : machine;/);
  // Only an existing copy may use its confirmed thread route. A new thread still requires an active machine.
  assert.match(source, /const chosen = copied && remoteKey && thread\s+\? copyOwner\(machines, remoteKey, thread, !detail\.error && link\.status\?\.bound \? hostState : undefined\)\s+: remoteKey \? machines\.find\(m => !m\.this && m\.key === remoteKey && \(!m\.connection \|\| m\.state === "Active"\)\) : undefined;/);
  // Readiness now also requires the loaded detail to match this thread before dispatch.
  assert.match(source, /const ready = [^\n]+ && \(!thread \|\| !!detail\.data\);/);
  // A synced reply needs an online host instead of a local model. Other coding prompts still require a pick.
  assert.match(source, /: !chosen\.online \? hostName \+ " is offline\."\s+: copied \? undefined\s+: !choices\.length/);
  assert.match(source, /const canSend = writable && ready && hasDraft && \(!!channel \|\| \(\(copied \|\| !!model\) && !unoffered\)\) &&\s+\(!thread \|\| detail\.data\?\.detail\.thread_id === thread\);/);
  assert.match(source, /if \(!canSend\) return;[\s\S]+?await call\(channel \? "post" : "message"[\s\S]+?if \(!copied && !model\) return;[\s\S]+?call<string>\("send"/);
});

test("a provider switch in a later turn is drawn even when an earlier failover took the same hop", async () => {
  const sw = await import("../src/switches");
  const row = (id: number, kind: string, body: object | string, role = "agent") =>
    ({ id, kind, role, body: typeof body === "string" ? body : JSON.stringify(body) });
  const rows = [
    row(1, "failover", { type: "failover", from: "claude", to: "codex", note: "Claude hit its limit." }),
    row(2, "text", "next", "user"),
    row(3, "text", { type: "text", delta: "ok" }),
    row(4, "provider_switch", { type: "provider_switch", from: "claude", to: "codex", reason: "crash" }),
  ];
  assert.deepEqual([...sw.switchLines(rows).keys()], [1, 4]);
});

test("a failed handoff that was sent again draws neither its divider nor its message copy and errors", () => {
  const row = (id: number, kind: string, body: object | string, role = "agent") =>
    ({ id, kind, role, body: typeof body === "string" ? body : JSON.stringify(body) });
  const rows = [
    row(1, "text", "first", "user"),
    row(2, "context_handoff", { type: "context_handoff", run: "r1", from: [{ agent: "claude" }], to: { agent: "gemini" }, state: "failed", reason: "x" }),
    row(3, "text", "do it", "user"),
    row(4, "error", { type: "error", message: "Gemini CLI did not start" }),
    row(5, "context_handoff_again", { type: "context_handoff_again", run: "r1" }),
    row(6, "context_handoff", { type: "context_handoff", run: "r2", from: [{ agent: "claude" }], to: { agent: "gemini" }, state: "pending" }),
    row(7, "text", "do it", "user"),
  ];
  assert.deepEqual(thread.dropResent(rows).map((r) => r.id), [1, 5, 6, 7]);
  const plain = rows.slice(0, 4);
  assert.equal(thread.dropResent(plain), plain);
  assert.match(threadSource, /const shown = useMemo\(\(\) => dropResent\(messages\), \[messages\]\);/);
});

const atlas = { workspace: "atlas", folder: "/a/atlas", repo: "git:example.com/origin/atlas" };
const fork = { ...atlas, folder: "/b/atlas", repo: "git:example.com/fork/atlas" };
const synced = { ...atlas, folder: "", copy: true };
const cube = { pattern: "cube", tone: "--mark-azure" };
const ring = { pattern: "ring", tone: "--mark-rose" };

test("shared project folders merge across hosts without borrowing execution settings", () => {
  const pc = { workspace: "Comet", folder: "C:\\dev\\Comet", repo: "path:pc", machine_key: "pc", agent: "codex", model: "a" };
  const mac = { workspace: "comet", folder: "/Users/example/comet", repo: "path:mac", machine_key: "", agent: "claude", model: "b" };
  for (const rows of [[pc, mac], [mac, pc]]) {
    const styles = { marks: { "name:comet": cube }, names: { "name:comet": "Comet Studio" } };
    const resolve = app.projectMarks(rows, [], { "path:mac": ring }, styles);
    assert.deepEqual(resolve(pc), resolve(mac));
    assert.deepEqual(resolve(pc), { key: "name:comet", mark: cube });
    const label = app.groupLabels(rows, styles);
    assert.deepEqual(rows.map(label), ["Comet Studio", "Comet Studio"]);
    assert.equal(new Set(rows.map(app.groupLabels(rows))).size, 1);
    assert.deepEqual([pc, mac].map(t => [t.machine_key, t.agent, t.model]), [["pc", "codex", "a"], ["", "claude", "b"]]);
    const choices = app.projectChoices([{ name: "comet", path: mac.folder }], [
      { key: "pc", name: "PC", projects: [{ name: "Comet", path: pc.folder, remote: null }] },
    ], styles);
    assert.deepEqual(choices.map(c => [c.label, c.path]), [["Comet Studio", mac.folder]]);
  }
});

test("the picker uses the same case and mark key on either side, even before a folder has a remote", () => {
  const pc = { name: "Comet", path: "C:\\dev\\Comet", remote: null };
  const mac = { name: "comet", path: "/work/comet", remote: null };
  const peer = (project: typeof pc) => [{ key: "other", name: "Other", projects: [project] }];
  for (const [here, there] of [[pc, mac], [mac, pc]]) {
    const choices = app.projectChoices([here], peer(there));
    assert.deepEqual(choices.map(p => [p.label, p.styleKey, p.path]), [["Comet", "name:comet", here.path]]);
  }
  const remote = "github.com/team/comet";
  const since = app.projectChoices([mac], [{ key: "pc", name: "PC", projects: [{ ...pc, remote }] }]);
  assert.deepEqual(since.map(p => [p.styleKey, p.path, p.origin]), [["git:" + remote, mac.path, undefined]]);
});

test("an unambiguous Git checkout inherits the folder appearance picked before linking", () => {
  const local = { workspace: "comet", folder: "/work/comet", repo: "git:github.com/team/comet" };
  const copy = { workspace: "Comet", folder: "", repo: "path:pc", copy: true, machine_key: "pc" };
  const styles = { marks: { "name:comet": cube }, names: { "name:comet": "Comet Studio" } };
  const unreported = { ...copy, copy: false, machine_key: "", folder: "/else/comet" };
  const apart = app.projectMarks([local, unreported], [], {});
  assert.notEqual(apart(local).key, apart(unreported).key);
  const rows = [local, copy];
  const read = app.projectMarks(rows, [], {}, styles);
  assert.deepEqual(read(local), { key: local.repo, mark: cube });
  assert.deepEqual(read(copy), read(local));
  assert.deepEqual(rows.map(app.groupLabels(rows, styles)), ["Comet Studio", "Comet Studio"]);
  const fork = { ...local, repo: "git:github.com/other/comet" };
  assert.equal(app.groupLabels([...rows, fork], styles)(fork), "other/comet");
  const explicit = { marks: { ...styles.marks, [local.repo]: ring } };
  assert.deepEqual(app.projectMarks(rows, [], {}, explicit)(copy).mark, ring);
});

test("project marks separate same-name folders even before a repository is known", () => {
  const a = { workspace: "atlas", folder: "/a/atlas" };
  const b = { workspace: "atlas", folder: "/b/atlas" };
  const auto = app.projectMarks([a, b], [], {});
  assert.notDeepEqual(auto(a).mark, auto(b).mark);
  assert.equal(auto(a).key, "folder:/a/atlas");
  const read = app.projectMarks([a, b], [], { [auto(a).key]: cube, [auto(b).key]: ring });
  assert.deepEqual(read(a.folder).mark, cube);
  assert.deepEqual(read(b.folder).mark, ring);
});

test("project marks follow the origin and its copy, with an independent fork and exact local selection", () => {
  const rows = [fork, synced, atlas];
  const auto = app.projectMarks(rows, [], {});
  assert.deepEqual(auto(atlas), auto(synced));
  assert.notDeepEqual(auto(atlas).mark, auto(fork).mark);
  const read = app.projectMarks(rows, [], { [atlas.repo]: cube, [fork.repo]: ring });
  assert.deepEqual(read(atlas.folder), { key: atlas.repo, mark: cube });
  assert.deepEqual(read(synced), read(atlas));
  assert.deepEqual(read(fork.folder), { key: fork.repo, mark: ring });
  assert.equal(read("/c/atlas").key, "folder:/c/atlas");
  const local = { ...atlas, repo: "path:abc", folder: "C:\\work\\atlas" };
  // The raw key still identifies a checkout. Only the display key follows its name across computers.
  assert.equal(app.sidebarKey(local), local.repo);
  assert.equal(app.projectMarks([local], [], {})(local.folder).key, "name:atlas");
  const copyOnly = app.projectMarks([{ ...synced, folder: atlas.folder }], [], {});
  assert.equal(copyOnly(atlas.folder).key, "folder:/a/atlas");
});

test("a folder hash only identifies a project on its own computer", () => {
  const here = { ...atlas, repo: "path:abc" };
  const there = { ...synced, workspace: "different", repo: here.repo, machine_key: "desk" };
  const third = { ...there, workspace: "third", machine_key: "laptop" };
  const mark = app.projectMarks([here, there, third], [], { [here.repo]: cube });
  assert.notEqual(app.sidebarKey(here), app.sidebarKey(there));
  assert.notEqual(app.sidebarKey(there), app.sidebarKey(third));
  assert.notEqual(mark(here).key, mark(there).key);
  assert.notEqual(mark(there).key, mark(third).key);
  assert.equal(mark(there).key, mark({ ...there }).key);
  assert.deepEqual(mark(here).mark, cube);
});

test("a repository only on linked computers is one choice that starts on the first computer with it", () => {
  const comet = (path: string) => ({ name: "comet", path, remote: "github.com/team/comet" });
  const choices = app.projectChoices([{ name: "Studio", path: "/studio", remote: null }], [
    { key: "birch", name: "Birch", projects: [comet("D:/Work/comet"), comet("D:/Work/comet-2"), { name: "loose", path: "D:/loose", remote: null }] },
    { key: "pine", name: "Pine", projects: [comet("/home/pine/comet")] },
    { key: "slow", name: "Slow" },
  ]);
  assert.deepEqual(choices.map(c => [c.label, c.hint]), [["Studio", undefined], ["comet", "Birch, Pine"]]);
  assert.deepEqual(choices[1].hosts, [{ key: "birch", path: "D:/Work/comet" }, { key: "pine", path: "/home/pine/comet" }]);
  assert.equal(choices[1].origin, "github.com/team/comet");
  assert.equal(choices[1].path, undefined, "no checkout here");
});

test("a repository on this computer and two linked ones is one choice, this computer's", () => {
  const atlas = { name: "atlas", path: "/a/atlas", remote: "github.com/team/atlas" };
  const choices = app.projectChoices([atlas], [
    { key: "birch", name: "Birch", projects: [{ ...atlas, path: "D:/atlas" }] },
    { key: "pine", name: "Pine", projects: [{ ...atlas, path: "/pine/atlas" }] },
  ]);
  assert.deepEqual(choices.map(c => [c.label, c.path, c.hosts.length]), [["atlas", "/a/atlas", 0]]);
});

test("a repository is labelled by its name, with its owner only beside another repository of that name", () => {
  const sub = "gitlab.com/group/sub/atlas";
  const alone = app.projectChoices([], [{ key: "birch", name: "Birch", projects: [{ name: "x", path: "/x", remote: sub }] }]);
  assert.equal(alone[0].label, "atlas");
  const both = app.projectChoices([{ name: "x", path: "/x", remote: sub }],
    [{ key: "birch", name: "Birch", projects: [{ name: "y", path: "/y", remote: "github.com/team/atlas" }] }]);
  assert.deepEqual(both.map(c => c.label), ["group/sub/atlas", "team/atlas"]);
  // Contract change: one row per repository. Two checkouts of it here are one choice that starts in the one used most
  // recently (earlier this expected a row per checkout); the computer step offers the other.
  const two = app.projectChoices([{ name: "a", path: "/a", remote: sub, used: 1 }, { name: "b", path: "/b", remote: sub, used: 2 }], []);
  assert.deepEqual(two.map(c => [c.label, c.hint, c.path, c.paths]), [["atlas", undefined, "/b", ["/b", "/a"]]], "two checkouts of one repository");

  const row = (repo: string, extra = {}) => ({ workspace: "atlas", folder: "/w", repo, ...extra });
  assert.equal(app.groupLabels([row("git:" + sub)])(row("git:" + sub)), "atlas");
  const label = app.groupLabels([row("git:" + sub), row("git:github.com/team/atlas")]);
  assert.equal(label(row("git:" + sub)), "group/sub/atlas");
  assert.equal(label(row("git:github.com/team/atlas")), "team/atlas");
});

test("a thread started on a linked computer's checkout groups with the repository here", () => {
  const here = { workspace: "atlas", folder: "/a/atlas", repo: "git:github.com/team/atlas" };
  const there = { ...here, folder: "D:/Work/atlas", machine_key: "birch", thread_uid: "u1" };
  const marks = app.projectMarks([here, there], [], {});
  assert.equal(marks(there).key, marks(here).key);
  assert.equal(app.groupLabels([here, there])(there), "atlas");
});

test("project marks read legacy names only for a single identity, including unthreaded projects", () => {
  const saved = Object.freeze({ atlas: cube });
  const unique = app.projectMarks([atlas, synced], [{ path: atlas.folder }], saved);
  assert.deepEqual(unique(atlas), { key: atlas.repo, mark: cube });
  assert.deepEqual(unique(atlas.folder), unique(synced));
  assert.deepEqual(app.projectMarks([atlas], [], { ...saved, [atlas.repo]: ring })(atlas).mark, ring);
  const rows = [atlas, fork];
  const auto = app.projectMarks(rows, [], {});
  const ambiguous = app.projectMarks(rows, [], saved);
  for (const row of rows) assert.deepEqual(ambiguous(row), auto(row));
  const projects = [{ path: fork.folder }];
  const unmatched = app.projectMarks([atlas], projects, saved);
  assert.deepEqual(unmatched(atlas), auto(atlas));
  assert.deepEqual(unmatched(fork.folder), app.projectMarks([], projects, {})(fork.folder));
});

test("a copied thread never borrows a local folder even for the same repository", () => {
  const row = (id: string, workspace: string, repo: string, folder = "") =>
    ({ id, workspace, repo, folder }) as Parameters<typeof app.rootOf>[0] & {};
  const mine = row("1", "atlas", "git:github.com/acme/atlas", "/work/atlas");
  const other = row("2", "atlas", "git:gitlab.com/else/atlas", "/work/else-atlas");
  const copy = row("3", "atlas", "git:github.com/acme/atlas");
  const stranger = row("4", "atlas", "git:example.com/third/atlas");
  copy.copy = true;
  assert.equal(app.rootOf(other), "/work/else-atlas");
  assert.equal(app.rootOf(mine), "/work/atlas", "its own folder");
  // Repository identity groups rows but grants no local file access.
  assert.equal(app.rootOf(copy), undefined, "even an identical repository is a local decoy");
  assert.equal(app.rootOf(stranger), undefined, "a name alone never matches");
  assert.equal(app.rootOf(undefined), undefined);
  assert.match(source, /root=\{current \? rootOf\(current\) : scope\.project\}/);
});

test("a command a side thread runs can be stopped from its panel: every transcript gets a Stop for its turn", () => {
  const T0 = 1_700_000_000_000;
  const turn = [
    { id: 1, role: "user", kind: "text", body: "run the tests", created_at: T0 },
    { id: 2, role: "assistant", kind: "step", run_id: 1, created_at: T0 + 1000,
      body: JSON.stringify({ type: "step", kind: "term", label: "Ran", target: "npm test", status: "running", id: "c1" }) },
  ];
  const draw = (stopTurn?: () => void) => renderToStaticMarkup(
    <thread.Transcript messages={turn} live="" working artifacts={[]} open={() => {}} stopTurn={stopTurn} />,
  );
  const live = draw(() => {});
  assert.match(live, /<div class="waitingOn" role="status">/);
  assert.match(live, />Stop<\/button>/);
  // With nothing to stop it, the line offers no Stop that would do nothing.
  const bare = draw();
  assert.match(bare, /<div class="waitingOn" role="status">/);
  assert.doesNotMatch(bare, />Stop<\/button>/);
  // Every transcript the window draws, the thread's and a side thread's in the Workbench panel, passes one.
  const transcripts = source.split("<Transcript\n").slice(1).map((s) => s.slice(0, s.indexOf("/>")));
  assert.ok(transcripts.length >= 2, "the thread's and the side thread's");
  for (const t of transcripts) assert.match(t, /\n\s*stopTurn=\{/, t.split("\n").slice(0, 3).join(" "));
});

test("a module loaded after the first paint never fails the window; the transcript's says when it cannot load", () => {
  // The idle preloads are a head start, not a need: one that fails is loaded again where it is drawn, so none of them
  // may reject unhandled or stop the others.
  const idle = source.slice(source.indexOf("requestIdleCallback("), source.indexOf("{ timeout: 1500 }"));
  assert.match(idle, /^requestIdleCallback\(\(\) => void Promise\.allSettled\(\[/);
  // The transcript draws its empty column until its module is in: one that fails says so, not an empty thread forever.
  assert.match(source, /loadThread\(\)\.then\(\(\) => viewIn\(true\), \(\) => report\("[^"]+ Restart Nova\."\)\)/);
});

// A side thread's reply linked `src/app.ts` and the click opened the parent's copy: the pane read the parent thread's
// files. A child with a worktree of its own, on another computer (named or not) or in another folder has files the
// parent's list does not name. Only the engine knows which (`parent_folder`); a row that does not say opens nothing.
test("Pilot and remote threads can open explicit Markdown paths without a local listing", () => {
  const opened: Data[] = [];
  for (const root of ["/pilot", "/owner", undefined]) {
    const files = app.threadFiles(undefined, root, true, panel => opened.push(panel));
    assert.ok(files);
    assert.equal(files.root, root);
    assert.deepEqual(files.list, []);
    files.open("docs/when-to-use-which.md", 10);
    assert.deepEqual(opened.at(-1), { tool: "Files", name: "docs/when-to-use-which.md", line: 10 });
  }
  assert.equal(app.threadFiles(undefined, undefined, false, none), null);
});

test("a side thread's file links open the parent's Files only when it works in the parent's folder here", () => {
  const files = { list: ["src/app.ts"], root: "/studio", open() {} };
  const row: Subagent = {
    id: "2", title: "Check", model: "two", effort: "", worktree: "", running: false, done: true, stopped: false,
    failed: false, elapsed_secs: 0,
  };
  const remote: Subagent = { ...row, machine_name: "Studio Mac" };
  assert.equal(app.sideFiles({ ...row, parent_folder: true }, files), files);
  assert.equal(app.sideFiles({ ...row, parent_folder: false }, files), null);
  assert.equal(app.sideFiles(row, files), null, "no machine name is not proof it runs here");
  assert.equal(app.sideFiles(remote, files), null);
  // A separate checkout can now supply its own opener, never the parent's.
  const own = { ...files, root: "/child" };
  assert.equal(app.sideFiles(remote, files, own), own);
  assert.equal(app.sideFiles({ ...row, parent_folder: true }, files, own), files);
  assert.match(source, /<ProjectFiles\.Provider value=\{sideFiles\(child, projectFiles, childFiles\)\}>\s*<Transcript\s+key=\{child\.id\}/);
});

// Small coloured words a turn or its review shows: a number in code or JSON, and a finding's severity. Each is read
// against the grounds it sits on, through its tint, in both themes. The Claude clay (--u0) alone reads at 4.2:1 on white.
test("coloured code numbers and review severities read at 4.5:1 or more on their grounds in light and dark", () => {
  const sheets = ["theme.css", "file_preview.css", "review_panel.css"]
    .map((name) => readFileSync(new URL("../src/" + name, import.meta.url), "utf8").replace(/\r\n/g, "\n"));
  const declared = (selector: string, prop: string) => {
    for (const sheet of sheets) {
      const at = sheet.indexOf("\n" + selector + " {\n");
      if (at >= 0) return sheet.slice(at, sheet.indexOf("\n}", at)).match(new RegExp("\\n  " + prop + ": ([^;]+);"))![1];
    }
    throw Error(selector);
  };
  const tokens = (name: "light" | "dark") => {
    const at = name === "light" ? css.indexOf(":root {") : css.indexOf(':root[data-theme="dark"] {');
    return Object.fromEntries([...css.slice(at, css.indexOf("\n}", at)).matchAll(/\n  (--[\w-]+): ([^;]+);/g)].map((m) => [m[1], m[2]]));
  };
  type RGBA = [number, number, number, number];
  // A colour value as the sheet writes it: a hex, rgba(), var() or an sRGB color-mix() of those.
  const paint = (value: string, ink: Record<string, string>): RGBA => {
    value = value.trim();
    if (value === "transparent") return [0, 0, 0, 0];
    let m = value.match(/^#([0-9a-f]{6})$/i);
    if (m) return [0, 2, 4].map((i) => parseInt(m![1].slice(i, i + 2), 16)).concat(1) as RGBA;
    m = value.match(/^rgba\((\d+), (\d+), (\d+), ([\d.]+)\)$/);
    if (m) return [+m[1], +m[2], +m[3], +m[4]];
    m = value.match(/^var\((--[\w-]+)\)$/);
    if (m) return paint(ink[m[1]], ink);
    m = value.match(/^color-mix\(in srgb, (.+) (\d+)%, (.+)\)$/);
    if (m) {
      const [a, b, p] = [paint(m[1], ink), paint(m[3], ink), +m[2] / 100];
      const alpha = a[3] * p + b[3] * (1 - p);
      return [0, 1, 2].map((i) => (a[i] * a[3] * p + b[i] * b[3] * (1 - p)) / alpha).concat(alpha) as RGBA;
    }
    throw Error("unread colour " + value);
  };
  const over = (top: RGBA, under: RGBA): RGBA => [0, 1, 2].map((i) => top[i] * top[3] + under[i] * (1 - top[3])).concat(1) as RGBA;
  const lum = (c: RGBA) => c.slice(0, 3).map((v) => v / 255).map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4))
    .reduce((sum, v, i) => sum + v * [0.2126, 0.7152, 0.0722][i], 0);
  const ratio = (a: RGBA, b: RGBA) => {
    const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
    return (hi + 0.05) / (lo + 0.05);
  };
  // What is drawn, its tint if it has one, and the grounds it sits on.
  const words: [string, string | null, string[]][] = [
    [".tok-number", null, ["--bg", "--s1"]],
    ['.jsonValue[data-kind="number"]', null, ["--bg", "--s1"]],
    // Changed expectation: severity is a word in its colour on the finding's card, no longer a tinted chip, so it is
    // read straight on its grounds: the panel (fixed and dismissed), the card, and the card on hover.
    ['.sev[data-sev="P1"]', null, ["--bg", "--s1", "--s2"]],
    ['.sev[data-sev="P2"]', null, ["--bg", "--s1", "--s2"]],
  ];
  const short: string[] = [];
  for (const theme of ["light", "dark"] as const) {
    const ink = tokens(theme);
    for (const [selector, tinted, grounds] of words)
      for (const ground of grounds) {
        const under = tinted ? over(paint(declared(tinted, "background"), ink), paint(ink[ground], ink)) : paint(ink[ground], ink);
        const r = ratio(over(paint(declared(selector, "color"), ink), under), under);
        if (r < 4.5) short.push(`${theme} ${selector} on ${ground} ${r.toFixed(2)}`);
      }
  }
  assert.deepEqual(short, []);
  // Negative control: the clay alone, on white, falls short.
  assert.ok(ratio(paint("var(--u0)", tokens("light")), paint("#ffffff", tokens("light"))) < 4.5);
});

test("Add and disabled Send share a resting circle while enabled Send stays solid", () => {
  const circle = rule(".composeBar .add,\n.composeBar .send");
  assert.equal(px(circle, "width"), 30);
  assert.equal(px(circle, "height"), 30);
  assert.match(circle, /border-radius: 50%/);
  const add = rule(".composeBar .add,\n.composeBar .send:disabled");
  assert.equal(css.match(/\.send:disabled/g)?.length, 1, "existing chats must use the same resting rule");
  const primary = rule("button.primary,\nbutton.primary:hover");
  assert.match(primary, /background: var\(--t1\)/);
  assert.match(primary, /color: var\(--bg\)/);
  assert.match(add, /background: var\(--s2\)/);
  assert.match(add, /color: var\(--t1\)/);
  assert.match(add, /border: 1px solid var\(--line2\)/);
  assert.match(rule('.composeBar .add:not(:disabled):hover,\n.composeBar .add[aria-expanded="true"]'), /background: var\(--s3\)/);
  assert.match(rule(".rowMeta .ownerOffline"), /color: var\(--warn\)/);
});

test("the context reading exposes exact counts and honors disabled compaction", () => {
  const show = (context_compact: number | null) => renderToStaticMarkup(<Footer limits={[]} provider="claude" open={() => {}}
    detail={{ context_max: 200000, context_used: 149876, context_compact }} />);
  assert.match(show(150000), /149,876 of 200,000 tokens/);
  assert.match(show(150000), /Auto-compact at 150,000/);
  assert.doesNotMatch(show(null), /class="mark"|Auto-compact/);
  assert.match(rule(".gaugeFill"), /transition: width var\(--t-panel\) var\(--soft\)/);
});
