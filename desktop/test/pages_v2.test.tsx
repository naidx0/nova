import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
import { prerenderToNodeStream } from "react-dom/static";
import { readFileSync } from "node:fs";

// The pages import a stylesheet and logo files, which only the bundler reads:
// here each is an empty module. The bridge the app talks to is a stub that
// answers nothing, so every query stays loading.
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

const pages = await import("../src/pages");

test("deep-research installs once and its personal copy can be switched back on", () => {
  const builtin = { name: "deep-research", dir: "deep-research", description: "Verify claims", scope: "sequence", enabled: true };
  const render = (items: typeof builtin[]) => renderToStaticMarkup(
    <pages.Skills items={items} refresh={() => {}} edit="" form={() => {}} />,
  );
  assert.match(render([builtin]), /Install/);
  const installed = render([builtin, { ...builtin, scope: "user", enabled: false }]);
  assert.doesNotMatch(installed, />Install</);
  assert.match(installed, /aria-checked="false"/);
});

test("Local Firecrawl explains setup and checks the local service without sign-in", () => {
  const known = { name: "Local Firecrawl", id: "local-firecrawl", auth: "local", logo: "web-search", url: "http://127.0.0.1:3000/mcp" };
  const render = (installed: any[]) => renderToStaticMarkup(
    <pages.Connectors tools={{ catalog: [{ known, connector: installed[0]?.id, state: "broken" }], installed }} refresh={() => {}} pilots={[]} />,
  );
  assert.match(render([]), /127\.0\.0\.1:3000\/mcp/);
  const broken = render([{ id: "c-local", name: known.name, kind: "http", last_error: "offline" }]);
  assert.match(broken, /Check again/);
  assert.doesNotMatch(broken, /Sign in|Reconnect/);
});
const quota = await import("../src/quota");
const roster = await import("../src/roster");
const { ModelEffortMenu } = await import("../src/picker");
const bots = (await import("../src/bots.json", { with: { type: "json" } })).default;

const HOUR = 3600000;
const DAY = 24 * HOUR;
// A rolling figure (Number Flow) renders on the server as its plain-text
// fallback, or, once its chunk is in, as an element labelled with the figure.
const shows = (html: string, text: string) => html.includes(">" + text + "<") || html.includes('aria-label="' + text + '"');

test("pace: the tick is the share of the window gone, and the line says what that means", () => {
  const now = 1_000 * DAY;
  const week = { label: "Weekly", window_mins: 7 * 24 * 60 };
  const half = { ...week, resets_at: now + 3.5 * DAY };
  const on = quota.pace({ ...half, used_pct: 50 }, now);
  assert.equal(on.k, "on");
  assert.equal(on.tick, 50);
  assert.equal(on.line, "On pace");
  const ahead = quota.pace({ ...half, used_pct: 80 }, now);
  assert.equal(ahead.k, "ahead");
  assert.equal(ahead.line, "Above pace");
  const under = quota.pace({ ...half, used_pct: 20 }, now);
  assert.equal(under.k, "under");
  assert.equal(under.line, "Behind pace");
  assert.equal(quota.pace({ ...half, used_pct: 100 }, now).k, "out");
  // No window length: no tick, never a guessed pace.
  const unknown = quota.pace({ label: "Session", used_pct: 40, resets_at: now + HOUR }, now);
  assert.equal(unknown.k, "unknown");
  assert.equal(unknown.tick, undefined);
  assert.equal(unknown.line, "Resets in 1h 0m");
  const distant = new Date(2030, 0, 8, 12).getTime();
  const future = { label: "Weekly", used_pct: 30, window_mins: 10080, resets_at: distant };
  assert.equal(quota.pace(future, now).tick, undefined);
  const html = renderToStaticMarkup(<quota.PlanWindow provider="claude" w={future} now={now} />);
  assert.match(html, />Resets Jan 8</);
  assert.doesNotMatch(html, /Resets in \d{4,}d/);
});

// Changed expectation: a limit was a grid of twenty squares over two rows, its figure the share used. People found the
// squares hard to read and the second row too much. A limit is now one line: its name, a bar of what is left, the
// percent left and when it resets.
test("a plan window is one line: its name, a bar of what is left, the percent left and the reset", () => {
  const now = 1_000 * DAY;
  for (const [used_pct, left] of [[0, 100], [5, 95], [50, 50], [62.5, 37.5], [100, 0], [120, 0]]) {
    const html = renderToStaticMarkup(
      <quota.PlanWindow provider="codex" now={now} w={{ label: "Weekly", used_pct, window_mins: 10080, resets_at: now + 2 * HOUR }} />,
    );
    assert.match(html, /class="quotaBar" data-provider="codex" role="meter"/);
    assert.ok(html.includes('aria-valuenow="' + left + '"'), "the meter reads what is left: " + left);
    assert.ok(html.includes('aria-valuetext="' + left + '% left"'));
    assert.ok(html.includes('style="--fill:' + left / 100 + '"'), "the bar fills to what is left");
    assert.ok(shows(html, left + "% left"), "the figure is what is left");
    assert.doesNotMatch(html, /quotaGrid|class="on"/, "no squares");
    // One line: the name, the bar, the figure and the reset, and no line under them.
    assert.deepEqual(
      [...html.matchAll(/<(?:span|small) class="(um-[a-z]+|quotaBar)"/g)].map((m) => m[1]),
      ["um-l", "quotaBar", "um-f", "um-reset"],
    );
    assert.match(html, />Resets in 2h 0m</);
  }
  // In a narrow list (the usage popover, the Overview) the reset is the time alone; the title keeps the words.
  const w = { label: "Weekly", used_pct: 40, window_mins: 10080, resets_at: now + 2 * HOUR };
  const compact = renderToStaticMarkup(<quota.PlanWindow provider="codex" now={now} w={w} compact />);
  // \x22 is a double quote: a raw one here would leave this file's quotes unpaired for seq-guards' literal scan.
  assert.match(compact, /<small class="um-reset" title="Resets in 2h 0m, [^\x22]+">2h 0m<\/small>/);
  const far = renderToStaticMarkup(<quota.PlanWindow provider="codex" now={now} w={{ ...w, resets_at: now + 9 * DAY }} compact />);
  assert.match(far, />[A-Z][a-z]{2} \d{1,2}<\/small>/, "past a week, the date alone");
  // The popover's list reads the real clock.
  const live = { ...w, resets_at: Date.now() + 2 * HOUR + 30_000 };
  assert.match(renderToStaticMarkup(<quota.PlanBreakdown limits={[{ provider: "codex", account_id: "a", windows: [live] }]} />), />2h 0m</);
});

test("a plan window marks even pace on its bar and warns when ahead", () => {
  const now = 1_000 * DAY;
  const html = renderToStaticMarkup(
    <quota.PlanWindow
      provider="claude"
      now={now}
      w={{ label: "Session", used_pct: 80, window_mins: 300, resets_at: now + 150 * 60000 }}
    />,
  );
  assert.match(html, /class="um is-ahead"/);
  // Halfway through the window, even pace leaves half: the tick sits at 50%, and 20% left is short of it.
  assert.match(html, /<b class="quotaPace" style="left:50%" title="Even pace leaves 50%"><\/b>/);
  assert.match(html, /Resets in 2h 30m/);
  assert.ok(shows(html, "20% left"));
  assert.match(html, /title="Session: 20% left\. Above pace"/, "the pace verdict rides in the title, not a second line");
  const flat = renderToStaticMarkup(<quota.PlanWindow provider="codex" now={now} w={{ label: "Credits", used_pct: 10 }} />);
  assert.doesNotMatch(flat, /quotaPace/);
});

test("a plan window's row never wraps and its bar is a solid meter in the provider's colour", () => {
  const css = readFileSync(new URL("../src/pages_v2.css", import.meta.url), "utf8").replace(/\r\n/g, "\n");
  const theme = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8").replace(/\r\n/g, "\n");
  const rule = (sheet: string, selector: string) => {
    const at = sheet.indexOf("\n" + selector + " {\n");
    assert.ok(at >= 0, selector);
    return sheet.slice(at, sheet.indexOf("\n}", at));
  };
  const row = rule(css, ".um");
  assert.match(row, /grid-template-columns: auto minmax\(64px, 1fr\) auto auto;/);
  assert.match(row, /white-space: nowrap;/);
  assert.doesNotMatch(row, /grid-template-rows|grid-area/);
  // In a list of windows every row takes the list's columns, so the bars start and end together.
  for (const [list, item] of [[".usageAccount", ".usageAccount > .um"], [".limitCard", ".limitCard > .um:not(.limitMuted)"]]) {
    assert.match(rule(css, list), /grid-template-columns: auto minmax\(\d+px, 1fr\) auto auto;/, list);
    assert.match(rule(css, item), /grid-template-columns: subgrid;/, item);
  }
  for (const part of [".um-reset", ".um-l"]) assert.match(rule(css, part), /text-overflow: ellipsis;/, part);
  const bar = rule(theme, ".quotaBar");
  assert.match(bar, /height: 8px;/);
  assert.match(bar, /border-radius: 2px;/);
  assert.match(bar, /background: var\(--s3\);/);
  assert.match(rule(theme, ".quotaBar > i"), /background: var\(--quota\);/);
  assert.match(rule(theme, ".quotaBar > i"), /transform: scaleX\(var\(--fill\)\);/, "it fills on the compositor");
  assert.doesNotMatch(theme + css, /\.quotaGrid/, "the squares are gone");
});

// Limits now show actual use only, including at the edges of a window.
test("pace stays neutral within five points and never extrapolates expired readings", () => {
  const w = { window_mins: 60, resets_at: HOUR };
  for (const used_pct of [45, 50, 55]) assert.equal(quota.pace({ ...w, used_pct }, HOUR / 2).line, "On pace");
  assert.equal(quota.pace({ ...w, used_pct: 56 }, HOUR / 2).line, "Above pace");
  assert.equal(quota.pace({ ...w, used_pct: 44 }, HOUR / 2).line, "Behind pace");
  assert.equal(quota.pace({ ...w, used_pct: 44 }, HOUR).tick, undefined);
});

test("the context meter marks where the CLI compacts", () => {
  assert.equal(quota.compactAt("claude", 200_000), 167_000);
  assert.equal(quota.compactAt("claude@ab12cd34", 1_000_000), 967_000);
  assert.equal(quota.compactAt("codex", 400_000), 360_000);
  assert.equal(quota.compactAt("gemini", 1_000_000), undefined);
  assert.equal(quota.compactAt("gemini", 1_000_000, 700_000), 700_000);
  const footer = renderToStaticMarkup(
    <quota.Footer limits={[]} provider="claude" detail={{ context_used: 50_000, context_max: 200_000 }} open={() => {}} />,
  );
  assert.match(footer, /Context 25% used\. Compacts at 84%/);
  // The tick on a continuous track can sit exactly at the compaction threshold.
  assert.equal(footer.match(/class="mark" style="left:83\.5%"/g)?.length, 1);
  const other = renderToStaticMarkup(
    <quota.Footer limits={[]} provider="gemini" detail={{ context_used: 10, context_max: 100 }} open={() => {}} />,
  );
  assert.doesNotMatch(other, /Compacts|mark/);
});

const summary = {
  daily: Array.from({ length: 90 }, (_, i) => (i === 89 ? 300 : 100)),
  daily_models: Array.from({ length: 90 }, (_, i) =>
    i === 89 ? { "claude-opus-5-5": 200, "gpt-5.5": 100 } : { "claude-opus-5-5": 60, "gpt-5.5": 40 },
  ),
  d7: {
    since: 0,
    tokens: 900,
    usd: 12.5,
    unpriced_tokens: 0,
    models: [{ model: "claude-opus-5-5", usd: 10 }],
    providers: [
      { provider: "claude", tokens: 560, usd: 10 },
      { provider: "codex", tokens: 340, usd: 2.5 },
    ],
  },
  d30: { since: 0, tokens: 3200, usd: null, unpriced_tokens: 3200, providers: [{ provider: "claude", tokens: 3200, usd: null }] },
  d90: { since: 0, tokens: 9000, usd: 1, unpriced_tokens: 0, providers: [] },
};

test("usage model: what each range shows, and an unpriced range is never $0", () => {
  const day = pages.usageModel(summary, 1);
  assert.equal(day.tokens, 300);
  assert.equal(day.providers, null);
  assert.equal(day.usd, null);
  assert.deepEqual(day.models.map((m) => m.id), ["claude-opus-5-5", "gpt-5.5"]);
  const week = pages.usageModel(summary, 7);
  assert.equal(week.tokens, 900);
  assert.equal(week.usd, 12.5);
  assert.equal(week.series.length, 7);
  assert.equal(week.providers![0].costShare, 0.8);
  assert.equal(week.totals.cached, undefined);
  const month = pages.usageModel(summary, 30);
  assert.equal(month.usd, null);
  assert.equal(month.providers![0].costShare, null);
});

test("Usage ranks this computer's accounts by the selected range and keeps zero distinct from unpriced", () => {
  const zero = { tokens: 200, usd: 0, unpriced_tokens: 0 };
  const unknown = { tokens: 100, usd: null, unpriced_tokens: 100 };
  const mixed = { tokens: 800, usd: 12.5, unpriced_tokens: 50 };
  const local = {
    ...summary,
    accounts: [
      { provider: "claude", account_id: "a", account_label: "Studio", d1: zero, d7: mixed },
      { provider: "claude", account_id: "b", account_label: "Review", d1: unknown, d7: unknown },
    ],
  };
  const day = pages.usageModel(local, 1);
  assert.deepEqual(day.accounts.map(a => [a.account_label, a.tokens, a.usd]), [["Studio", 200, 0], ["Review", 100, null]]);
  const week = pages.usageModel(local, 7);
  assert.equal(week.accounts[0].unpriced_tokens, 50);
  assert.equal(week.accounts[0].tokens + week.accounts[1].tokens, week.tokens);
  const html = renderToStaticMarkup(<pages.Usage usage={{ summary: local, limits: [] }} />);
  assert.match(html, />Account<\/button>/);
  assert.match(html, /This computer/);
});

test("Usage is Tokens and Limits: cost rides with the tokens, the waffle stands alone, never $0", () => {
  // Providers can report a token count without a breakdown. Skip the empty section.
  const sparse = renderToStaticMarkup(<pages.Usage usage={{ summary, limits: [] }} />);
  assert.doesNotMatch(sparse, />Totals<|Not reported yet/);
  const partial = { ...summary, d7: { ...summary.d7, input: 700, output: 200 } };
  const html = renderToStaticMarkup(<pages.Usage usage={{ summary: partial, limits: [] }} />);
  assert.match(html, />Totals</);
  assert.ok(shows(html, "700"));
  for (const name of ["24h", "7d", "30d", "90d", "Tokens", "Limits"])
    assert.match(html, new RegExp(">" + name + "</button>"));
  assert.doesNotMatch(html, />Cost<\/button>/);
  assert.match(html, /aria-pressed="true"[^>]*>7d</);
  // With no plan limits reported, it opens on Tokens.
  assert.match(html, /aria-pressed="true"[^>]*>Tokens</);
  assert.ok(shows(html, "900"), "the hero is the range's processed tokens");
  assert.ok(shows(html, "$12.50"), "the priced estimate rides under it");
  assert.match(html, /API estimate/);
  assert.match(html, /62\.2% \/ \$10\.00/);
  assert.doesNotMatch(html, /Running total|Even rate|class="plot"|Tokens by type/);
  // Changed expectation: each day was a waffle of small squares, which people found hard to read. A day is one solid
  // column now, a segment per model, its height that model's tokens on one scale for the range (320 here).
  assert.doesNotMatch(html, /waffle/);
  assert.match(html, /class="dayBars/);
  assert.equal(html.match(/<div class="bar"/g)?.length, 7, "a column per day");
  assert.equal(html.match(/<i class="paint\d" style="--share:[\d.]+%"><\/i>/g)?.length, 14, "a segment per model with tokens");
  for (const h of ["18.75", "12.5", "62.5", "31.25"]) assert.ok(html.includes('style="--share:' + h + '%"'), h);
  for (const t of [">320<", ">240<", ">160<", ">80<"]) assert.ok(html.includes(t), "the scale " + t);
  for (const name of ["Processed tokens", "Cached input", "Uncached input", "Output", "Cache savings", "Breakdown"])
    assert.match(html, new RegExp(name));
  // A priced model shows its cost; one with no price says so, never $0.
  assert.match(html, /<th class="num">Cost<\/th>/);
  assert.match(html, /<td class="num">\$10\.00<\/td>/);
  assert.match(html, /<td class="num muted">Unpriced<\/td>/);
  assert.match(html, /title="Not reported yet">—</);
  assert.match(html, /Opus 5\.5/);
  assert.doesNotMatch(html, /\$0\.00/);
  assert.ok(!html.includes(String.fromCharCode(183)), "no middle dot");
  // A plan that reports a window opens the page on Limits, where the range has no say.
  const now = Date.now();
  const plan = { provider: "claude", account_id: "a", windows: [{ label: "Weekly", used_pct: 30, window_mins: 10080, resets_at: now + 3.5 * DAY }] };
  const limits = renderToStaticMarkup(<pages.Usage usage={{ summary, limits: [plan] }} />);
  assert.match(limits, /aria-pressed="true"[^>]*>Limits</);
  assert.doesNotMatch(limits, /aria-label="Range"/);
});

test("the past 24 hours is one bar split by model, not a hundred squares", () => {
  const html = renderToStaticMarkup(<pages.Daily view={pages.usageModel(summary, 1)} />);
  assert.doesNotMatch(html, /shareGrid/);
  assert.match(html, /class="dayShare" role="img" aria-label="300 tokens in the past 24 hours"/);
  // 200 of 300 tokens on the first model, 100 on the second; a model with none draws nothing. Each segment grows by
  // its tokens into the room the gaps between them leave, so a fixed width never clips the last one.
  assert.deepEqual(
    [...html.matchAll(/<i class="(paint\d)" style="flex-grow:(\d+)"/g)].map((m) => [m[1], Number(m[2])]),
    [["paint0", 200], ["paint1", 100]],
  );
  const css = readFileSync(new URL("../src/pages_v2.css", import.meta.url), "utf8").replace(/\r\n/g, "\n");
  const segment = css.slice(css.indexOf("\n.dayShare i {"), css.indexOf("\n}", css.indexOf("\n.dayShare i {")));
  assert.match(segment, /flex-basis: 0;/);
  assert.doesNotMatch(segment, /^\s*(flex: none|width:)/m);
});

test("Limits aligns Session and Weekly across accounts even when peak windows differ", () => {
  const session = { label: "Session", used_pct: 20 };
  const weekly = { label: "Weekly", used_pct: 85 };
  const html = renderToStaticMarkup(<pages.Limits limits={[
    { provider: "claude", account_id: "one", windows: [weekly, session] },
    { provider: "codex", account_id: "two", windows: [{ ...weekly, used_pct: 10 }, session] },
    { provider: "gemini", account_id: "three", windows: [weekly] },
    { provider: "antigravity", account_id: "four", windows: [{ ...session, label: "Monthly" }] },
  ]} />);
  assert.match(html, /Claude Session[^]*Claude Weekly[^]*Codex Session[^]*Codex Weekly/);
  assert.match(html, /Gemini[^]*Session[^]*Not reported[^]*Gemini Weekly/);
  assert.match(html, /Antigravity Monthly/);
  assert.equal(html.match(/role="meter"/g)?.length, 6);
});

test("Limits: pace ticks for reported windows, a quiet line for an account with none", () => {
  const now = Date.now();
  const html = renderToStaticMarkup(
    <pages.Limits
      limits={[
        {
          provider: "claude",
          account_id: "a",
          account_label: "Work",
          plan: "Max",
          windows: [{ id: "w", label: "Weekly", used_pct: 30, window_mins: 10080, resets_at: now + 3.5 * DAY }],
        },
        { provider: "devin", account_id: "b", account_label: "Team", windows: [] },
      ]}
    />,
  );
  assert.match(html, /Add account/);
  assert.match(html, /class="um is-under"/);
  assert.match(html, /Behind pace/);
  // Changed expectation: a limit reads as what is left (70%), not what is used (30%).
  assert.match(html, /Weekly: 70% left/);
  assert.match(html, /data-provider="claude" role="meter"/);
  assert.match(html, /Resets in 3d/);
  assert.doesNotMatch(html, /class="burn"|at reset|The tick marks/);
  // Changed expectation: an account that reports no limit at all used to get a card of its own saying so, and a row of
  // them ("Devin did not report plan limits.") buried the providers that do. Beside one that reports, it is left out.
  assert.doesNotMatch(html, /Devin|no plan limits/);
  assert.equal(html.match(/class="limitCard"/g)?.length, 1);
  const none = renderToStaticMarkup(<pages.Limits limits={[]} />);
  assert.match(none, /Add account/);
  assert.match(none, /No plan limits reported/);
  // No window draws a tick, so nothing explains one.
  const quiet = renderToStaticMarkup(<pages.Limits limits={[{ provider: "devin", account_id: "b", windows: [] }]} />);
  assert.doesNotMatch(quiet, /The tick marks even pace/);
});

test("Limits shows only the providers that report a limit, and one line when none does", () => {
  const now = Date.now();
  const weekly = { label: "Weekly", used_pct: 30, window_mins: 10080, resets_at: now + 3.5 * DAY };
  const html = renderToStaticMarkup(<pages.Limits limits={[
    { provider: "claude", account_id: "a", windows: [weekly] },
    { provider: "antigravity", account_id: "b", windows: [], state: { state: "unknown" } },
    { provider: "grok", account_id: "c", windows: [], state: { state: "unknown" } },
    { provider: "devin", account_id: "d" },
    { provider: "codex", account_id: "e", windows: [{ ...weekly, used_pct: 12 }] },
    // Changed expectation: a window that reset since the last reading comes from the engine as no windows and
    // state.why "lapsed" (seq-shell accounts.rs), not as an expired window. It reported one, so its card stays.
    { provider: "gemini", account_id: "f", windows: [], state: { state: "unknown", why: "lapsed" } },
    // Never read, or a probe that found no plan limits: no card.
    { provider: "kiro", account_id: "g", windows: [], state: { state: "unknown", why: "never_read" } },
  ]} />);
  assert.equal(html.match(/class="limitCard"/g)?.length, 3);
  assert.match(html, /Claude[^]*Codex[^]*Gemini/);
  assert.match(html, /Reset since the last reading/);
  assert.doesNotMatch(html, /Antigravity|Grok|Devin|Kiro|did not report|reports no plan limits/);
  // When no provider reports a limit, one line says so, with Add account.
  const quiet = renderToStaticMarkup(<pages.Limits limits={[
    { provider: "antigravity", account_id: "b", windows: [], state: { state: "unknown" } },
    { provider: "grok", account_id: "c", windows: [] },
  ]} />);
  assert.match(quiet, /No plan limits reported/);
  assert.match(quiet, /Add account/);
  assert.doesNotMatch(quiet, /class="limitCard"|Antigravity|Grok/);
});

test("Continuity lives in Settings, beside the providers, and no longer under Usage's limits", () => {
  const src = readFileSync(new URL("../src/pages.tsx", import.meta.url), "utf8");
  const usage = src.slice(src.indexOf("export function Usage("), src.indexOf("\n}\n", src.indexOf("export function Usage(")));
  assert.doesNotMatch(usage, /Continuity/, "Usage draws no Continuity card");
  assert.match(src, /\{tab === "Providers" && \(\n\s*<ContinuityView prefs=\{prefs\}/, "Settings > Providers does");
});

test("an artifact always previews as something: whole pages, 24px of room each side, never a blank frame", () => {
  // Changed expectation: the frame zeroed the body's margin, which also overrode the pane's 24px of room (preview.cjs)
  // and left an HTML page opened from Artifacts against the pane's divider. The frame now gives the body that room
  // itself; a page's own CSS still wins, it comes later.
  const fragment = pages.previewOf({ language: "html" }, "<h1>Hi</h1>");
  assert.ok("html" in fragment);
  assert.match(fragment.html, /^<!doctype html><html><head><meta charset="utf-8">/);
  assert.match(fragment.html, /<style>html\{margin:0\}body\{margin:16px 24px\}<\/style><\/head><body><h1>Hi<\/h1>/);
  assert.doesNotMatch(fragment.html, /body\{margin:0\}|html,body/, "nothing zeroes the body's room");
  const page = pages.framedHtml('<html><head><title>Site</title></head><body><p>x</p></body></html>');
  assert.match(page, /<head><style>html\{margin:0\}body\{margin:16px 24px\}<\/style><title>Site/);
  // A picture's stage fills the frame edge to edge: its own rule, later, takes the room back.
  const stage = pages.previewOf({ kind: "code", language: "svg", title: "Logo" }, '<svg viewBox="0 0 1 1"></svg>');
  assert.ok("html" in stage && stage.html.indexOf("body{margin:0}") > stage.html.indexOf("body{margin:16px 24px}"));
  const spa = pages.framedHtml('<!doctype html><html><head></head><body><div id="root"></div><script type="module" src="/assets/index.js"></script></body></html>');
  assert.match(spa, /builds itself from its project/);
  assert.match(spa, /\/assets\/index\.js/);
  const cdn = pages.framedHtml('<body><div id="app"></div><script src="https://cdn.example/app.js"></script></body>');
  assert.doesNotMatch(cdn, /builds itself/);
  // Stored as code, but the content is a page: it renders.
  assert.ok("html" in pages.previewOf({ kind: "code", language: "text" }, "<!DOCTYPE html><p>site</p>"));
  const svg = pages.previewOf({ kind: "code", language: "svg", title: "Logo" }, '<?xml version="1.0"?><svg viewBox="0 0 1 1"></svg>');
  assert.ok("html" in svg && /<svg viewBox/.test(svg.html) && !/<\?xml/.test(svg.html));
  const md = pages.previewOf({ language: "markdown" }, "# Notes");
  assert.deepEqual(md, { markdown: "# Notes" });
  assert.equal(pages.artifactType({ kind: "code", path: "site/index.htm" }), "HTML");
  assert.equal(pages.artifactType({ kind: "code", language: "svg" }), "SVG");
  assert.equal(pages.artifactType({ kind: "image", title: "hero.png" }), "Image");
});

test("Pilot marks: every busy Pilot moves, and one that finishes is happy for its hops, then rests", (t) => {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  assert.equal(roster.moodOf("reading"), "working");
  assert.equal(roster.moodOf("thinking"), "thinking");
  assert.equal(roster.moodOf("error"), "waiting");
  assert.equal(roster.moodOf("done"), "idle");
  const busy = ["a", "b", "c", "d", "g"].map((id) => ({ id, state: "working" }));
  roster.syncPilots(busy.concat([{ id: "e", state: "waiting" }]));
  // No cap: the fourth and fifth working Pilots move like the first.
  assert.deepEqual(["a", "b", "c", "d", "g", "e", "f"].map(roster.moodFor), ["working", "working", "working", "working", "working", "waiting", "idle"]);
  assert.match(renderToStaticMarkup(<roster.Bot id="g" />), /data-mood="working"/);
  const waiting = renderToStaticMarkup(<roster.Bot id="e" size={20} />);
  assert.match(waiting, /class="botCue"/);
  // Sized via CSS custom property so seq-guards scene_sizes stays clean.
  assert.match(waiting, /--mark-size:20px/);
  assert.match(renderToStaticMarkup(<roster.Bot id="a" state="idle" />), /data-mood="idle"/);
  // "a" reports done and the rest drop out of the status: all five finished, so all hop; "e" only stopped waiting.
  roster.syncPilots([{ id: "a", state: "done" }]);
  assert.deepEqual(["a", "b", "g", "e"].map(roster.moodFor), ["happy", "happy", "happy", "idle"]);
  const happy = renderToStaticMarkup(<roster.Bot id="a" />);
  assert.match(happy, /data-mood="happy"/);
  assert.equal(happy.match(/class="botArc"/g)?.length, 2, "happy eyes are two arcs");
  assert.doesNotMatch(happy, /<rect/);
  // A Pilot busy again before its hops end is busy; the rest settle when the hops are done.
  roster.syncPilots([{ id: "b", state: "thinking" }]);
  assert.equal(roster.moodFor("b"), "thinking");
  assert.equal(roster.moodFor("a"), "happy");
  t.mock.timers.tick(roster.HAPPY_MS);
  assert.deepEqual(["a", "b", "c"].map(roster.moodFor), ["idle", "thinking", "idle"]);
  roster.syncPilots([]);
  t.mock.timers.tick(roster.HAPPY_MS);
  assert.equal(roster.moodFor("b"), "idle");
});

test("search ranks as cmdk does: letters in order, word starts, and an item's other words", async () => {
  await roster.loadScore();
  const models = [
    { id: "gpt-5.5", label: "GPT 5.5" },
    { id: "claude-opus-5-5", label: "Opus 5.5" },
    { id: "claude-sonnet-5-5", label: "Sonnet 5.5" },
    { id: "haiku", label: "Haiku 5.5" },
  ];
  const words = (m: { id: string; label: string }) => [m.label, m.id];
  assert.deepEqual(roster.rank(models, "  ", words), models, "an empty query keeps the order");
  assert.equal(roster.rank(models, "op", words)[0].label, "Opus 5.5");
  assert.equal(roster.rank(models, "snt", words)[0].label, "Sonnet 5.5");
  assert.deepEqual(roster.rank(models, "claude", words).map((m) => m.label).sort(), ["Opus 5.5", "Sonnet 5.5"]);
  assert.deepEqual(roster.rank(models, "zzz", words), []);
});

test("a long model list opens on a search field; a short one does not", () => {
  const model = (i: number) => ({ id: "m" + i, name: "Model " + i, efforts: [], recommended: "" });
  const long = { id: "opencode", name: "OpenCode", models: Array.from({ length: roster.SEARCH_FROM }, (_, i) => model(i)) };
  const menu = (provider: object) =>
    renderToStaticMarkup(<ModelEffortMenu provider={provider as any} change={() => {}} close={() => {}} className="modelEffortMenu" />);
  assert.match(menu(long), /<input type="search" class="menuSearch"[^>]*aria-label="Search models"/);
  assert.doesNotMatch(menu({ ...long, models: long.models.slice(1) }), /Search models/);
});

test("a menu dropped from a button anchors Floating UI to the button, a context menu to the pointer", async () => {
  const menu = await import("../src/menu");
  const button = { getBoundingClientRect: () => ({ x: 10, y: 20, width: 30, height: 24, left: 10, top: 20, right: 40, bottom: 44 }) };
  const at = menu.under(button as any);
  assert.deepEqual(at, { x: 40, y: 48, end: true, rect: { x: 10, y: 20, width: 30, height: 24 } });
  assert.deepEqual(menu.anchorAt(at).getBoundingClientRect(), { x: 10, y: 20, width: 30, height: 24, left: 10, top: 20, right: 40, bottom: 44 });
  const pointer = menu.anchorAt({ x: 5, y: 6 }).getBoundingClientRect();
  assert.deepEqual(pointer, { x: 5, y: 6, width: 0, height: 0, left: 5, top: 6, right: 5, bottom: 6 });
});

test("the shape set is the friendly ten, and role presets stay short enough for a card", () => {
  assert.deepEqual(
    bots.shapes.map((s: { id: string }) => s.id),
    ["lozenge", "orb", "block", "diamond", "hexagon", "octagon", "capsule", "pentagon", "prism", "chevron"],
  );
  for (const s of bots.shapes) {
    const xy = [...s.d.matchAll(/[\d.]+/g)].map((m) => Number(m[0]));
    assert.ok(Math.min(...xy) >= 8 && Math.max(...xy) <= 92, s.id + " leaves the 8..92 band");
    assert.ok(s.eye > 30 && s.eye < 70, s.id + " eyes off the body");
  }
  for (const r of roster.roles) assert.ok(r.role.length <= 48, r.name);
  assert.equal(roster.handleOf("  Docs Keeper "), "docs");
});

// Changed contract: the routine editor moved to the lazily loaded Routines area (routines.tsx), whose draft picks any
// days, a zone, what a missed run does and what an unattended run may do; the clock it saves is still one clock or one
// event, never under five minutes.
test("a routine is one clock or one event, never under five minutes", async () => {
  const { draftOf, routineOf } = await import("../src/routines");
  const fields = { ...draftOf(undefined, "scout", ""), minutes: 2, time: "09:30", event: "ci_failed" };
  const clock = (d: typeof fields) => {
    const { every_minutes, at, on } = routineOf(d);
    return JSON.parse(JSON.stringify({ every_minutes, at, on }));
  };
  assert.deepEqual(clock({ ...fields, when: "every" }), { every_minutes: 5 });
  assert.deepEqual(clock({ ...fields, when: "at" }), { at: { time: "09:30", weekdays: [1, 2, 3, 4, 5] } });
  assert.deepEqual(clock({ ...fields, when: "at", days: [0, 1, 2, 3, 4, 5, 6] }), { at: { time: "09:30", weekdays: [] } });
  assert.deepEqual(clock({ ...fields, when: "on" }), { on: "ci_failed" });
});

test("who has access opens to Agents first and folds Pilots under their own heading", () => {
  const flip = () => {};
  const props = {
    name: "GitHub",
    toggle: flip,
    agents: [
      { id: "claude", name: "Claude", on: true, flip },
      { id: "codex", name: "Codex", on: false, flip },
    ],
    pilots: [{ id: "scout", name: "Scout", on: true, flip }],
    ready: true,
  };
  const shut = renderToStaticMarkup(<pages.WhoHasAccess {...props} open={false} />);
  assert.match(shut, /Who has access/);
  assert.match(shut, /1 of 2 agents, 1 of 1 Pilots/);
  assert.doesNotMatch(shut, /GitHub for Claude/);
  const open = renderToStaticMarkup(<pages.WhoHasAccess {...props} open />);
  assert.match(open, /GitHub for Claude/);
  assert.match(open, /aria-expanded="false"[^>]*>.*<b>Pilots<\/b>/);
  assert.doesNotMatch(open, /GitHub for Scout/);
});

const home = {
  workbench: { threads: [] },
  projects: [],
  pending: [],
  spaces: [{ id: "s", name: "Studio" }],
  channels: [{ id: "n7", title: "launch", topic: "release" }],
  pilots: [
    { id: "scout", name: "Scout", role: "Finds the facts first", agent: "claude", model: "default" },
    { id: "docs", name: "Docs Keeper", role: "Reviews the work", agent: "claude" },
  ],
};
const providers = [
  {
    id: "claude",
    name: "Claude",
    plan: "",
    models: [{ id: "default", name: "Opus 5.5", efforts: ["low", "medium", "high", "xhigh", "max"], recommended: "high" }],
  },
];
const station = (over: Record<string, unknown>) =>
  renderToStaticMarkup(
    <pages.Station
      home={home as any}
      providers={providers}
      selectSpace={() => {}}
      go={() => {}}
      rev={0}
      refresh={() => {}}
      model="default"
      provider="claude"
      machines={[]}
      page="Pilots"
      edit=""
      form={() => {}}
      messagePilot={async () => {}}
      open={() => {}}
      activity={{ status: [{ id: "scout", state: "working", task: "Reading the diff" }], usage: { scout: { runs: 3, tokens: 9000 } }, outputs: {}, threads: [] }}
      {...over}
    />,
  );

test("the Pilots and Channels page: clear New buttons, # tiles and a menu on every row", () => {
  const html = station({});
  assert.match(html, />New Pilot</);
  assert.match(html, />New channel</);
  assert.match(html, /class="chTile"/);
  assert.match(html, /aria-label="Scout options"/);
  assert.match(html, /aria-label="#launch options"/);
  assert.match(html, /Reading the diff/);
  assert.match(html, /3 runs this week/);
  assert.doesNotMatch(html, /tokens/i);
});

test("a Pilot's details: one model and effort pill, no unexplained token meter", () => {
  const html = station({ page: "Thread", compact: true, visible: true, pilot: home.pilots[0] });
  assert.match(html, /aria-label="Model and effort"/);
  assert.match(html, /Opus 5\.5/);
  assert.match(html, /class="meLevel">High</);
  assert.match(html, /Project folder/);
  // The folder is a row once its DM is read (pilot_live.test.tsx); until then the row holds its place, with no Choose
  // button that a known folder would then replace.
  assert.match(html, /class="folderRow" aria-busy="true"/);
  assert.doesNotMatch(html, /Choose project folder/);
  // The week's run tally left the details beside a DM: it said nothing there and clipped at the pane's edge.
  assert.doesNotMatch(html, /This week/);
  assert.doesNotMatch(html, /tokens/i);
  assert.doesNotMatch(html, /aria-label="Pilot effort"/);
});

test("New Pilot is three short steps with a live card; Edit shows them all", () => {
  const create = station({ edit: "Create Pilot" });
  assert.match(create, /aria-label="Step 1 of 3"/);
  assert.match(create, /<legend>Name it<\/legend>/);
  assert.doesNotMatch(create, /<legend>Give it a job<\/legend>/);
  assert.match(create, />Continue</);
  assert.match(create, /aria-label="Pilot shape"/);
  assert.match(create, /aria-label="Pilot color"/);
  assert.equal((create.match(/ color" aria-pressed=/g) || []).length, 10);
  assert.match(create, /aria-label="Preview"/);
  const edit = station({ edit: "Edit Pilot", pilot: home.pilots[1] });
  for (const field of ["Pilot access", "Pilot shape", "Pilot color", "Model and effort"])
    assert.ok(edit.includes('aria-label="' + field + '"'), field);
  assert.match(edit, /Edit Docs Keeper/);
  for (const step of ["Name it", "Give it a job", "Pick its model"]) assert.match(edit, new RegExp("<legend>" + step));
  assert.match(edit, />Save</);
  assert.match(edit, /People call it @docs in any channel\./);
  // theme.css's .count is the floating badge; the role counter stays under its field.
  assert.match(edit, /<textarea[^>]*maxLength="2000"[^>]*aria-label="Identity and scope"/i);
  assert.doesNotMatch(edit, /class="muted roleCount"/);
  const long = station({ edit: "Edit Pilot", pilot: { ...home.pilots[1], role: "a".repeat(1950) } });
  assert.match(long, /class="muted roleCount">1950 of 2000</);
  assert.match(edit, /Project folder/);
  assert.doesNotMatch(edit, /aria-label="Runs on"/);
  assert.doesNotMatch(edit, /class="muted count"/);
});

test("Pilot models come from this computer, excluding unavailable and empty providers", () => {
  const all = [...providers, { ...providers[0], id: "codex", name: "Codex" }, { ...providers[0], id: "empty", models: [] }];
  const machines = [{ this: false, providers: [{ id: "claude" }] },
    { this: true, providers: [{ id: "codex" }, { id: "empty" }] }];
  assert.deepEqual(roster.pilotProviders(all, machines).map(p => p.id), ["codex"]);
  assert.deepEqual(roster.pilotProviders(all, []), []);
  assert.deepEqual(roster.pilotProviders(all, machines, ["codex"]), []);
});

test("the model menu names each model as the composer does, so two Opus entries stay apart", () => {
  const provider = {
    id: "claude",
    name: "Claude Code",
    models: [
      { id: "default", label: "Opus 5.5 (default)", efforts: ["low", "high"], recommended: "high" },
      { id: "opus", name: "Opus 5.5", efforts: ["low", "high"], recommended: "high" },
    ],
  };
  const html = renderToStaticMarkup(
    <ModelEffortMenu provider={provider as any} model={provider.models[1] as any} change={() => {}} close={() => {}} className="modelEffortMenu" />,
  );
  assert.match(html, />Opus 5\.5 \(default\)</);
  assert.match(html, />Opus 5\.5</);
});

test("Delete and Clear memory ask first, in a danger tone", () => {
  const del = station({ edit: "Delete Pilot", pilot: home.pilots[0] });
  assert.match(del, /Delete Scout\?/);
  assert.match(del, /class="primary danger"[^>]*>Delete Pilot</);
  const reset = station({ edit: "Reset Pilot", pilot: home.pilots[0] });
  assert.match(reset, /Scout forgets what it has learned/);
  const topic = station({ edit: "Edit channel", channel: home.channels[0] });
  assert.match(topic, /What #launch is for/);
});

// Changed contract: the editor loads with the Routines area, so the Station draws it lazily and a prerender waits for it.
// It opens on a time of day, Monday to Friday at 09:00, and only looks until told it may make changes.
const ready = async (over: Record<string, unknown>) => {
  const { prelude } = await prerenderToNodeStream(
    <pages.Station home={home as any} providers={providers} selectSpace={() => {}} go={() => {}} rev={0} refresh={() => {}}
      model="default" provider="claude" machines={[]} page="Pilots" edit="" form={() => {}} messagePilot={async () => {}}
      open={() => {}} activity={{ status: [], usage: {}, outputs: {}, threads: [] }} {...over} />,
  );
  let html = "";
  for await (const chunk of prelude) html += chunk;
  // A streamed render marks text boundaries and Suspense edges with comments a static render leaves out.
  return html.replace(/<!--[^]*?-->/g, "");
};

// Repeating also covers hourly presets. The brand book puts the solid primary action before Cancel.
test("Add a routine: who, what, and when with presets, Create routine before Cancel", async () => {
  const html = await ready({ page: "Routines", edit: "Add routine" });
  assert.match(html, /aria-label="New routine"/);
  for (const name of ["At a time", "Repeating", "On an event", "Mon", "Fri", "Only look", "Can make changes",
    "Run once when it wakes", "Skip it"])
    assert.match(html, new RegExp(">" + name + "<"));
  assert.match(html, /Every weekday at 09:00\./);
  assert.match(html, /class="dialogFoot"><button class="sq solid"[^>]*>Create routine<\/button><button type="button"[^>]*>Cancel</);
});

test("an interval routine offers the 15 min, Hourly and Every 4 hours presets", async () => {
  const { RoutineEditor } = await import("../src/routines");
  const scout = { ...home.pilots[0], routine: { enabled: true, prompt: "Check CI", every_minutes: 60 } };
  const html = renderToStaticMarkup(
    <RoutineEditor edit="Edit routine" home={{ ...home, pilots: [scout] } as any} pilot={scout as any} refresh={() => {}}
      form={() => {}} />,
  );
  assert.match(html, /role="group" aria-label="Interval"/);
  assert.match(html, /aria-pressed="false">15 min</);
  assert.match(html, /aria-pressed="true">Hourly</);
  assert.match(html, /aria-pressed="false">Every 4 hours</);
  assert.match(html, /Every hour\./);
  assert.match(html, /class="dialogFoot"><button class="sq solid"[^>]*>Save<\/button><button type="button"[^>]*>Cancel</);
});

test("Remove comes first in the routine dialog while ordinary dialogs keep Cancel first", async () => {
  const { RoutineEditor } = await import("../src/routines");
  const html = renderToStaticMarkup(
    <RoutineEditor edit="Remove routine" home={home as any} pilot={home.pilots[0] as any} refresh={() => {}} form={() => {}} />,
  );
  assert.match(html, /class="dialogFoot"><button class="sq solid danger">Remove<\/button><button type="button">Cancel</);
  const ordinary = renderToStaticMarkup(
    <pages.ActionDialog title="Confirm" close={() => {}} confirm="Save" submit={async () => {}}>Details</pages.ActionDialog>,
  );
  assert.match(ordinary, /class="dialogFoot"><button type="button">Cancel<\/button><button class="primary">Save</);
});

test("a Pilot's page offers Add routine, or its routine with Edit and the switch", async () => {
  const pilot = (over: object) => ready({ page: "Thread", compact: true, visible: true, pilot: { ...home.pilots[0], ...over } });
  assert.match(await pilot({}), /<h3>Routines<\/h3><button type="button" class="pill">[^]*?Add routine<\/button>/);
  const has = await pilot({ routine: { enabled: true, name: "Watch CI", prompt: "Check CI", every_minutes: 240 } });
  assert.match(has, /<b>Watch CI<\/b>/);
  assert.match(has, />Every 4 hours</);
  assert.match(has, />Edit</);
  assert.match(has, /role="switch"[^>]*aria-label="Scout routine" aria-checked="true"/);
});

const fleet = await import("../src/connect");
const { connect } = await import("../src/api");
const peer = {
  key: "peer", name: "Build host", this: false, state: "Active", online: true,
  transport: "Direct P2P", rtt_ms: 14, os: "linux", providers: ["codex"],
  fingerprint: "F2A 19B",
} satisfies import("../src/api").ConnectMachine;

/** The first element under `node` whose props pass `match`. */
function find(node: any, match: (props: any) => boolean): any {
  if (!node || typeof node !== "object") return undefined;
  if (Array.isArray(node)) {
    for (const child of node) {
      const hit = find(child, match);
      if (hit) return hit;
    }
    return undefined;
  }
  if (node.props && match(node.props)) return node;
  return find(node.props?.children, match);
}

test("Connect offers three sign-ins, the headless command and a device challenge copied and opened in one click", async () => {
  // Only a configured legacy server offers all three. A pending server lookup offers none.
  const pending = renderToStaticMarkup(<pages.SignIn auth={null} />);
  assert.match(pending, /Checking sign-in/);
  assert.doesNotMatch(pending, /Sign in with GitHub|Google|Email/);
  const html = renderToStaticMarkup(<pages.SignIn server={{ url: "https://id.example.test", from: "env" }} auth={null} />);
  for (const name of ["Sign in with GitHub", "Google", "Email"])
    assert.ok(html.includes(name));
  const challenge = {
    provider: "github" as const, attempt: "first", verification_uri: "https://github.com/login/device",
    user_code: "ABCD-EFGH", interval: 5, expires_in: 60,
  };
  const code = renderToStaticMarkup(<pages.DeviceCode challenge={challenge} />);
  assert.match(code, /<code class="connectCode">ABCD-EFGH<\/code>/);
  const buttons = code.match(/<button/g) || [];
  assert.equal(buttons.length, 1, "one control: copy the code and open GitHub");
  assert.match(code, /Copy code and open GitHub<\/button>/);
  const done: string[] = [];
  const clip = Object.getOwnPropertyDescriptor(navigator, "clipboard");
  Object.defineProperty(navigator, "clipboard", {
    configurable: true, value: { writeText: async (text: string) => { done.push("copy " + text); } },
  });
  g.nova.openExternal = async (url: string) => { done.push("open " + url); };
  try {
    const click = find(pages.DeviceCode({ challenge }), (p) => typeof p.onClick === "function").props.onClick;
    await click();
    assert.deepEqual(done, ["copy ABCD-EFGH", "open https://github.com/login/device"]);
    // A clipboard the system refuses still opens GitHub, where the code shown can be typed.
    Object.defineProperty(navigator, "clipboard", {
      configurable: true, value: { writeText: async () => { throw new Error("denied"); } },
    });
    await click();
    assert.deepEqual(done.at(-1), "open https://github.com/login/device");
  } finally {
    if (clip) Object.defineProperty(navigator, "clipboard", clip);
    else delete (navigator as any).clipboard;
    delete g.nova.openExternal;
  }
  const headless = renderToStaticMarkup(<pages.Headless />);
  assert.match(headless, /seq-bridge connect/);
  assert.match(headless, /--providers codex,claude/);
  assert.match(headless, /SEQUENCE_ID_URL/);
  assert.match(headless, /^<details class="connectHeadless"><summary>Headless server<\/summary>/, "closed until asked for");
});

// A second computer of a person who already deployed Connect was led to deploy it again, which Cloudflare refuses
// ("name already exists"). So with no account server, connecting to one comes first (ConnectFirst), deploying
// waits under "First computer?", and the unchecked address field is only for a server of one's own, closed.
test("with no account server, Set up waits under First computer? and the unchecked address is tucked away", async () => {
  assert.equal(pages.needsServer(undefined), false, "not read yet: nothing to ask");
  assert.equal(pages.needsServer({ url: null, from: null }), true);
  assert.equal(pages.needsServer({ url: "https://id.internal:8443", from: "setting" }), false);
  assert.equal(pages.needsServer({ url: "https://id.internal:8443", from: "env" }), false);
  const props = { toggle() {}, saved: async () => {}, fail() {} };
  const own = renderToStaticMarkup(pages.ServerSetup({ server: { url: null, from: null }, open: false, ...props }));
  assert.match(own, /^<div class="connectServer"><details><summary>Another account server<\/summary>/);
  assert.match(own, /<input[^>]*type="url"[^>]*required=""[^>]*name="server"/);
  assert.doesNotMatch(own, /Set up|<button[^>]*class="[^"]*(primary|solid)/, "deploying is not this field's");
  const fresh = pages.ConnectFirst({ busy: false, connect() {}, fail() {} });
  const asked = renderToStaticMarkup(fresh);
  assert.match(asked, /First computer\?/);
  assert.match(asked, /<button type="button" class="sq">Set up \w+ Connect<\/button>/);
  assert.match(asked, /When Cloudflare finishes, click Visit \(top right\), then click Open in \w+\./);
  assert.doesNotMatch(asked, /SEQUENCE_ID_URL|Set the account server first|Account server/);
  assert.match(pages.DEPLOY_CONNECT, /^https:\/\/deploy\.workers\.cloudflare\.com\/\?url=https:\/\/github\.com\/[^/]+\/[^/]+\/tree\/main\/deploy\/[a-z]+-connect$/);
  const quiet = renderToStaticMarkup(pages.ServerSetup({ server: { url: "https://id.internal:8443", from: "setting" }, open: false, ...props }));
  assert.match(quiet, /<details><summary>Address \/ https:\/\/id\.internal:8443<\/summary>/);
  assert.doesNotMatch(quiet, /Set up/, "a saved address needs no deploy");
  // From the environment it is shown, never edited here.
  const env = renderToStaticMarkup(pages.ServerSetup({ server: { url: "https://id.internal:8443", from: "env" }, open: true, ...props }));
  assert.match(env, /Address \/ https:\/\/id\.internal:8443/);
  assert.doesNotMatch(env, /<form/);
});

test("a connect link asks before it is used, and says what it replaces", () => {
  const calls: string[] = [];
  const card = <pages.ConnectOffer host="connect.example.test" current="https://old.example.test" busy={false}
    use={() => calls.push("use")} dismiss={() => calls.push("dismiss")} />;
  const html = renderToStaticMarkup(card);
  assert.match(html, /Use \w+ Connect at <b>connect\.example\.test<\/b>\?/);
  assert.match(html, /It replaces https:\/\/old\.example\.test\./);
  assert.match(html, /<button class="primary">Use it<\/button><button class="pill">Not now<\/button>/);
  const tree = pages.ConnectOffer(card.props);
  find(tree, (p) => p.children === "Use it").props.onClick();
  find(tree, (p) => p.children === "Not now").props.onClick();
  assert.deepEqual(calls, ["use", "dismiss"]);
  assert.doesNotMatch(renderToStaticMarkup(<pages.ConnectOffer {...card.props} current={null} />), /replaces/);
  assert.match(renderToStaticMarkup(<pages.ConnectOffer {...card.props} busy />), /disabled=""[^>]*>Use it/);
});

test("a connect link is asked about only once the address in effect is known and is this app's to change", () => {
  const link = { offered: { host: "connect.example.test" }, offer() {} } as any;
  // The Machines page shows SignIn only once Connect's status reads signed out, or could not be read (`failed`), and
  // what a connect link may do now reads that status (fleet.linkUse): the fixture carries the signed-out one it stands for.
  const render = (props: Parameters<typeof pages.SignIn>[0]) => renderToStaticMarkup(
    <fleet.ConnectContext.Provider value={{ ...link, status: { signed_in: false } }}><pages.SignIn {...props} />
    </fleet.ConnectContext.Provider>);
  const saved = { url: "https://old.example.test", from: "setting" };
  const notUsed = /, so <b>connect\.example\.test<\/b> was not used\.<\/p><button class="pill">OK<\/button>/;
  // Known and saved here: asked, and the offer stands alone, with no sign-in or Cancel left over beneath it.
  const asked = render({ server: saved });
  assert.match(asked, /Use \w+ Connect at <b>connect\.example\.test<\/b>\?/);
  assert.match(asked, /It replaces https:\/\/old\.example\.test\./);
  assert.doesNotMatch(asked, /Cancel|Sign in with GitHub|Email|Another account server|Address \//);
  // The address is not read yet: nothing to answer, and nothing to sign in with underneath.
  const unread = render({});
  assert.doesNotMatch(unread, /Use it|Sign in with GitHub/);
  // Sign-in status could not be read, so this computer may be signed in: never offered, whatever the address says.
  for (const server of [undefined, saved, { url: null, from: "none" }]) {
    const failed = render({ failed: true, server });
    assert.doesNotMatch(failed, /Use it|replaces/, JSON.stringify(server));
    assert.match(failed, /could not check whether this computer is signed in/);
    assert.match(failed, notUsed);
  }
  // SEQUENCE_ID_URL wins over any saved address: never promised, and the sign-in it names is still there.
  const env = render({ server: { url: "https://id.internal.test", from: "env" }, auth: ["github"] });
  assert.doesNotMatch(env, /Use it|replaces/);
  assert.match(env, /SEQUENCE_ID_URL/);
  assert.match(env, notUsed);
  assert.match(env, /Sign in with GitHub/);
  // The Machines page: a status read that failed, or a computer already signed in, never offers it either.
  const page = (state: object) => renderToStaticMarkup(<fleet.ConnectContext.Provider value={{ ...link, rows: [], ...state }}>
    <pages.Station {...{ home, providers, machines: [], page: "Machines" } as any} />
  </fleet.ConnectContext.Provider>);
  for (const state of [{ error: "the account server answered 404" }, { status: { signed_in: true, bound: true } }]) {
    const html = page(state);
    assert.doesNotMatch(html, /Use it/, JSON.stringify(state));
    assert.match(html, notUsed, JSON.stringify(state));
  }
  // OK lets the link go.
  const gone: string[] = [];
  find(pages.NotUsed({ host: "connect.example.test", why: "Set elsewhere", dismiss: () => gone.push("ok") }),
    (p) => p.children === "OK").props.onClick();
  assert.deepEqual(gone, ["ok"]);
});

// Admit takes the code typed from the new computer's screen, never the row's: test/connect_ui.test.tsx.

test("Revoke confirms the selected computer and only submits from the danger dialog", async (t) => {
  const revoke = t.mock.method(connect, "revoke", async () => ({}));
  const dialog = pages.RevokeDialog({ machine: peer, close() {}, changed() {} });
  assert.match(renderToStaticMarkup(dialog), /Build host/);
  assert.equal(dialog.props.tone, "danger");
  dialog.props.close();
  assert.equal(revoke.mock.callCount(), 0);
  await dialog.props.submit();
  assert.deepEqual(revoke.mock.calls[0].arguments, [peer.key]);
});

test("Continue on sends the thread to an online active peer only", async (t) => {
  const handoff = t.mock.method(connect, "handoff", async () => ({ thread: "98" }));
  const targets = fleet.destinations([peer, { ...peer, this: true }, { ...peer, online: false },
    { ...peer, state: "Pending" }, { ...peer, state: "Revoked" }]);
  assert.deepEqual(targets, [peer]);
  const item = fleet.HandoffItem({ machine: peer, thread: "42", begin() {}, done() {}, fail: assert.fail });
  await item.props.onClick();
  assert.deepEqual(handoff.mock.calls[0].arguments, ["peer", "42"]);
});

test("a link cannot follow a reused thread number, even on the same computer", async (t) => {
  const forward = t.mock.method(connect, "port_forward", async () => ({ url: "http://127.0.0.1:56422" }));
  for (const local of [true, false]) {
    const mesh = { projects: [{ threads: [
      { thread_id: "2", this_machine: local, machine_key: peer.key, preview_uid: "replacement" },
    ] }] };
    await assert.rejects(fleet.previewUrl("http://localhost:4321", "2", mesh, "original"), /Preview unavailable/);
  }
  assert.equal(forward.mock.callCount(), 0);
});

test("preview uses the thread owner key, keeps the route and never falls back to local on failure", async (t) => {
  const forward = t.mock.method(connect, "port_forward", async () => ({ url: "http://127.0.0.1:56422" }));
  const mesh = { projects: [{ threads: [
    { thread_id: "1", preview_uid: "uid1", this_machine: true, machine_key: "here" },
    { thread_id: "2", preview_uid: "uid2", this_machine: false, machine_key: peer.key },
    { thread_id: "3", preview_uid: "uid3", this_machine: false, machine_key: "" },
  ] }] };
  const url = "http://localhost:4321//docs?a=1#intro";
  assert.equal(await fleet.previewUrl("http://localhost:4321", "1", mesh, "uid1"), "http://localhost:4321");
  assert.equal(await fleet.previewUrl(url, "1", mesh, "uid1"), url);
  assert.equal(forward.mock.callCount(), 0);
  assert.equal(await fleet.previewUrl(url, "2", mesh, "uid2"), "http://127.0.0.1:56422//docs?a=1#intro");
  assert.deepEqual(forward.mock.calls[0].arguments, ["peer", 4321, "2", "uid2"]);
  await assert.rejects(fleet.previewUrl(url, "missing", mesh, "uidmissing"));
  await assert.rejects(fleet.previewUrl(url, "3", mesh, "uid3"));
  assert.equal(forward.mock.callCount(), 1);
  forward.mock.mockImplementation(async () => { throw Error("Offline"); });
  await assert.rejects(fleet.previewUrl(url, "2", mesh, "uid2"), /Offline/);
});

test("Google callback only accepts its own browser origin and retires after one response", async (t) => {
  const { createRequire } = await import("node:module");
  const { googleLogin } = createRequire(import.meta.url)("../google.cjs");
  let open!: (url: string) => void;
  const opened = new Promise<string>((resolve) => { open = resolve; });
  const flow = googleLogin("sample.apps.googleusercontent.com", open, 0);
  t.after(() => flow.cancel());
  const url = new URL(await opened);
  const page = await fetch(url);
  assert.equal(page.status, 200);
  assert.match(await page.text(), /accounts\.google\.com\/gsi\/client/);
  const post = (origin: string) => fetch(url, {
    method: "POST", headers: { origin, "content-type": "text/plain" }, body: "example",
  });
  assert.equal((await post("https://example.invalid")).status, 403);
  assert.equal((await post(url.origin)).status, 200);
  assert.equal(await flow.result, "example");
  await assert.rejects(fetch(url));
});

test("only a new thread selects a computer or creates a worktree", () => {
  assert.deepEqual(fleet.promptLocation(undefined, "/project", "vm", false),
    { project: "/project", machine: "vm", worktree: false });
  assert.deepEqual(fleet.promptLocation(undefined, "/project", "local", true),
    { project: "/project", machine: "local", worktree: true });
  assert.deepEqual(fleet.promptLocation("42", "/project", "vm", true),
    { thread_id: "42", worktree: false });
});

test("Overview beside the chat is one inline panel", async () => {
  const { Overview } = await import("../src/workbench");
  const props = {
    thread: { id: "1" }, machine: "This computer", branch: "main", changes: [], agents: [], pending: [], plans: [],
    open: () => {}, close: () => {},
  };
  const beside = renderToStaticMarkup(<Overview {...props} />);
  assert.match(beside, /^<aside class="overview enter" aria-label="Overview">/);
  assert.doesNotMatch(beside, /float|docked/);
  // Changed expectation: Plan Usage showed even with no plan for the thread ("No plan limits reported"). It now shows
  // only the plan the thread draws on, and nothing when there is none, so a thread with no plan has no such card.
  assert.doesNotMatch(beside, /Plan Usage/);
  assert.match(beside, /Environment[^]*?Context/);
});

// Changed expectation: Control listed every thread with its branch, diff and last change. It now draws what runs where
// on a timeline, a thread under the computer it runs on; the branch and the diff stay in the thread and the sidebar. A
// channel's conversation is still listed once, under Channels, never on the timeline.
test("Control separates channel conversations from code and draws a thread on the computer it runs on", () => {
  const thread = { id: "9", title: "Build logs", workspace: "Studio", branch: "fix/log", machine_key: "kb", machine_name: "Builder",
    status: "Working", diff_add: 15, diff_del: 3, last_at_ms: DAY };
  const html = station({ page: "Control", home: { ...home, workbench: { threads: [thread, { ...thread, id: "7", title: "launch" }] } } });
  const timeline = html.slice(html.indexOf('aria-label="What runs where"'), html.indexOf('class="tlLists"'));
  for (const word of [">Build logs<", ">Builder<", ">Studio<"]) assert.ok(timeline.includes(word), word);
  assert.ok(html.includes("Channels"));
  assert.equal(html.match(/>#?launch</g)?.length, 1);
});

test("Pilot marks use saved presets across sizes and keep permission out of appearance edits", () => {
  const mark = { family: "lines", lines: 3, angle: 0, seed: 12, bot: { preset: "prism" }, colour: 2 };
  const pilot = { ...home.pilots[0], permission: "full_autonomy", mark };
  roster.syncMarks([pilot]);
  for (const size of [18, 40, 88]) {
    const html = renderToStaticMarkup(<roster.Bot id={pilot.id} size={size} />);
    assert.ok(html.includes(bots.shapes.find(s => s.id === "prism")!.d));
    assert.match(html, /bot color2/);
  }
  assert.deepEqual(roster.profilePatch(pilot, pilot.permission, mark), {});
  assert.deepEqual(roster.profilePatch(pilot, pilot.permission, { ...mark, colour: 1 }), { mark: { ...mark, colour: 1 } });
  assert.deepEqual(roster.profilePatch(pilot, "ask_first", mark), { permission: "ask_first" });
  roster.syncMarks([]);
});

test("Provider default picker folds older Claude models and uses the composer slider with reported levels", () => {
  const model = providers[0].models[0];
  const provider = { ...providers[0], models: [model, { ...model, id: "claude-opus-4-6", name: "Opus 4.6" }] };
  const picker = () => renderToStaticMarkup(<ModelEffortMenu provider={provider} model={model}
    change={() => {}} close={() => {}} className="modelEffortMenu" />);
  const html = picker();
  assert.match(html, /Older Claude models/);
  assert.doesNotMatch(html, /Opus 4.6|Fast/);
  assert.match(html, /class="effortTrack"/);
  provider.models.push({ ...model, id: "fast", name: "Opus Fast" });
  assert.match(picker(), /Opus Fast/);
});

test("Machines shows transport, latency, provider and active runs with the online indicator", () => {
  const host = { ...peer, connection: peer, providers: [{ id: "codex" }], running: [{ thread_id: "9", title: "Build" }], queued: 0 };
  const html = renderToStaticMarkup(<fleet.ConnectContext.Provider value={{} as any}>
    <pages.Station {...{ home, providers, machines: [host], page: "Machines" } as any} />
  </fleet.ConnectContext.Provider>);
  for (const word of ["machineState green", "Build host", "Linux", "Direct P2P", "14 ms", "Active runs", "Codex", "Build"])
    assert.ok(html.includes(word), word);
});

test("every computer row shows exactly one state word, and its reason", () => {
  const states = ["this", "online", "connecting", "allow", "waiting", "offline", "update", "removed"] as const;
  const rows = states.map((status, i) => {
    const m = { ...peer, key: "k" + i, name: "Box " + i, this: status === "this" || status === "waiting",
      state: status === "removed" ? "Revoked" : status === "allow" || status === "waiting" ? "Pending" : "Active",
      online: ["this", "online", "update"].includes(status), status, reason: "Reason " + i, seen_at: null,
      version: "0.9.0" } as import("../src/api").ConnectMachine;
    return { ...m, connection: m, providers: [], running: [], queued: 0 };
  });
  const html = renderToStaticMarkup(<fleet.ConnectContext.Provider value={{ status: { bound: true } } as any}>
    <pages.Station {...{ home, providers, machines: rows, page: "Machines" } as any} />
  </fleet.ConnectContext.Provider>);
  const cards = html.split('<section class="connectCard"').slice(1);
  assert.equal(cards.length, states.length);
  const words = /This computer|Online|Connecting|Waiting for you to allow it|Waiting to be allowed|Offline|Needs an update|Access removed/g;
  cards.forEach((card, i) => {
    assert.equal(card.replace(/<[^>]+>/g, " ").match(words)?.length, 1, states[i] + ": " + card.match(words));
    assert.ok(card.includes("Reason " + i), states[i]);
  });
});

const job = (over: Record<string, unknown> = {}) => ({
  id: "j1", peer: "peer", peer_name: "Build host", sent: true, state: "running", check: null,
  revision: "0123456789abcdef0123456789abcdef01234567", ...over,
}) as import("../src/api").RemoteJob;

test("Control is mission control: one-click Approve and Deny, Pilots at work and live remote jobs", () => {
  const thread = { id: "9", title: "Build logs", workspace: "Studio", status: "Working", last_at_ms: DAY };
  const ask = (id: string, vendor: boolean) => ({ item: { id, thread_id: 9, tool: "Bash", label: "Run " + id }, vendor });
  const html = station({
    page: "Control",
    home: { ...home, workbench: { threads: [thread] }, pending: [ask("tests", false), ask("pick", true)] },
    activity: { status: [{ id: "scout", state: "working", task: "Fix the login", thread_id: 9 }, { id: "docs", state: "idle" }],
      threads: [], usage: {}, outputs: {} },
    jobs: { available: true, jobs: [job(), job({ id: "j2", state: "completed", check: { exit: 0 } })] },
  });
  assert.equal(html.match(/>Approve</g)?.length, 1, "a vendor question is answered in its thread, never here");
  assert.equal(html.match(/>Deny</g)?.length, 1);
  assert.equal(html.match(/>Review/g)?.length, 2, "every request still jumps to its thread");
  for (const word of ["Pilots at work", "Scout", "Fix the login", "Remote jobs", "Sent to Build host", "01234567"])
    assert.ok(html.includes(word), word);
  assert.ok(!html.includes("Docs Keeper</b>"), "an idle Pilot is not at work");
  assert.equal(html.match(/class="jobRow"/g)?.length, 1, "Control lists only the jobs still going");
});

test("Memory health counts stale anchors, says where compaction stands and offers a recheck", () => {
  const memory = {
    notes: [], docs: [], by_scope: [],
    anchors: [
      { id: 1, text: "Login uses the session cookie", path: "src/auth.rs", stale: true },
      { id: 2, text: "Prices live in one table", path: "src/price.rs", stale: false },
    ],
    compact: [
      { thread_id: "4", title: "Long refactor", ready: true, context_percent: 80, threshold_percent: 75 },
      { thread_id: "5", title: "Docs pass", ready: false, context_percent: 90, threshold_percent: 75 },
    ],
  };
  const html = renderToStaticMarkup(<pages.MemoryHealth memory={memory} refresh={() => {}} />);
  for (const word of ["Code anchors", "1 stale", "2 anchored notes", "src/auth.rs", "Login uses the session cookie",
    "Idle compaction: 1 ready, 1 due", "Recheck anchors"])
    assert.ok(html.includes(word), word);
  assert.ok(!html.includes("src/price.rs"), "a current anchor is not flagged");
  const calm = renderToStaticMarkup(<pages.MemoryHealth memory={{ ...memory, anchors: [], compact: [] }} refresh={() => {}} />);
  for (const word of ["All current", "Idle compaction: all under the mark"]) assert.ok(calm.includes(word), word);
  assert.equal(pages.recheckLine({ checked: 3, stale: 1 }), "Checked 3 anchors: 1 stale");
  assert.equal(pages.recheckLine({ checked: 1, stale: 0 }), "Checked 1 anchor: all current");
  assert.equal(pages.recheckLine({ checked: 0, stale: 0 }), "No anchored notes to check");
});

test("Remote jobs list every job with its check, open to a review, and say when the mesh is off", () => {
  const html = renderToStaticMarkup(<pages.RemoteJobs available jobs={[
    job(), job({ id: "j2", sent: false, peer_name: null, state: "failed", check: { exit: 2 } }),
  ]} />);
  for (const word of ["Sent to Build host", "From a linked computer", "Running", "Failed", "Check failed (exit 2)"])
    assert.ok(html.includes(word), word);
  assert.equal(pages.jobCheck({ exit: 0 }), "Check passed");
  assert.equal(pages.jobCheck("timed_out"), "Check timed out");
  assert.equal(pages.jobCheck(null), "");
  const off = renderToStaticMarkup(<pages.RemoteJobs available={false} jobs={[]} />);
  assert.match(off, /Remote jobs appear once this computer is linked/);
  assert.match(renderToStaticMarkup(<pages.RemoteJobs available jobs={[]} />), /No remote jobs yet/);
  const detail = renderToStaticMarkup(<pages.JobDetail
    review={{ what_changed: "Prepared seq/abc at 0123", what_passed: "", needs_decision: true,
      next_action: "Fix the failing check (exit 2) and retry with a new key" }}
    events={["queued", "dispatched", "running", "verifying", "failed"]} />);
  for (const word of ["Prepared seq/abc at 0123", "Needs you", "Fix the failing check", "Queued", "Verifying", "Failed"])
    assert.ok(detail.includes(word), word);
});

test("when Connect's status fails, the account server setup stays in reach to fix or clear it", () => {
  // A mistyped account server (a GitHub profile) answers status with an error, so there is no status to show.
  const link = { error: "the account server answered 404", refreshStatus() {} };
  const html = renderToStaticMarkup(<fleet.ConnectContext.Provider value={link as any}>
    <pages.Station {...{ home, providers, machines: [], page: "Machines" } as any} />
  </fleet.ConnectContext.Provider>);
  assert.match(html, /the account server answered 404/);
  assert.match(html, /Retry/);
  assert.match(html, /<section class="connectSign"><b>[^<]+Connect<\/b>/, "the section that holds the account server");
  assert.doesNotMatch(html, /Sign in with GitHub/, "no sign-in to offer until the server answers");
  assert.doesNotMatch(html, /Checking computers/);
});

test("a Capability Card names its transport rung and refreshes from the linked computer", () => {
  assert.deepEqual(["lan", "direct", "relay", "mailbox"].map((r) => pages.rungName(r as any)),
    ["Local network", "Direct P2P", "Relay", "Mailbox"]);
  const host = { ...peer, connection: peer, providers: [{ id: "codex" }], running: [], queued: 0 };
  const html = renderToStaticMarkup(<fleet.ConnectContext.Provider value={{} as any}>
    <pages.Station {...{ home, providers, machines: [host], page: "Machines",
      jobs: { available: true, jobs: [job()] } } as any} />
  </fleet.ConnectContext.Provider>);
  for (const word of ["Refresh card", "Remote jobs", "Sent to Build host"]) assert.ok(html.includes(word), word);
});

test("Machines shows Remote jobs only once there is one, and keeps Headless server folded away", () => {
  const host = { ...peer, connection: peer, providers: [{ id: "codex" }], running: [], queued: 0 };
  const draw = (jobs: unknown) => renderToStaticMarkup(<fleet.ConnectContext.Provider value={{} as any}>
    <pages.Station {...{ home, providers, machines: [host], page: "Machines", jobs } as any} />
  </fleet.ConnectContext.Provider>);
  for (const jobs of [{ available: true, jobs: [] }, { available: false, jobs: [] }, undefined]) {
    const html = draw(jobs);
    for (const word of ["Remote jobs", "No remote jobs yet", "appear once this computer is linked"])
      assert.ok(!html.includes(word), word);
    assert.match(html, /<details class="connectHeadless"><summary>Headless server<\/summary>/);
    assert.doesNotMatch(html, /<details class="connectHeadless" open/);
  }
  assert.match(draw({ available: true, jobs: [job()] }), /<h2 class="mt-5">Remote jobs<\/h2>/, "control: one job shows them");
});

test("a service an agent brings never stalls at the agent picker: pick one, finish in its connectors, or add a server", () => {
  const url = "https://claude.ai/settings/connectors";
  // The primary button always says what happens next, and is live whenever there is a next step.
  assert.deepEqual(pages.throughButton({ loading: true }), { label: "Finding your agents…", disabled: true });
  assert.deepEqual(pages.throughButton({ loading: false, current: "claude" }), { label: "Continue with Claude", disabled: false });
  assert.deepEqual(pages.throughButton({ loading: false }), { label: "Continue", disabled: true });
  assert.deepEqual(pages.throughButton({ loading: false, through: { agent: "claude", url } }), { label: "Done", disabled: false });
  const draw = (props: Partial<React.ComponentProps<typeof pages.ThroughAgent>>) =>
    renderToStaticMarkup(<pages.ThroughAgent name="Gmail" providers={["claude", "codex"]} loading={false} failed={false}
      current="claude" pick={() => {}} instead={() => {}} {...props} />);
  const pick = draw({});
  assert.match(pick, /Gmail reaches your Pilots through an agent you already use/);
  assert.match(pick, /aria-label="Provider"/);
  assert.match(pick, />Set up an MCP server instead</, "a way forward that needs no agent");
  // No agent on this computer, or none could be listed: the server route stays.
  for (const props of [{ providers: [] }, { providers: [], failed: true }]) {
    const none = draw(props);
    assert.doesNotMatch(none, /aria-label="Provider"/);
    assert.match(none, /Install Claude Code, Codex or Antigravity|Couldn’t list your agents/);
    assert.match(none, />Set up an MCP server instead</);
  }
  // After the pick: finish in the agent's own connectors, which reopen from here.
  const finish = draw({ through: { agent: "claude", url } });
  assert.match(finish, /Add Gmail in Claude’s connectors/);
  assert.match(finish, />Open Claude’s connectors</);
  assert.doesNotMatch(finish, /aria-label="Provider"/);
});

test("GitHub opens on a sign-in with no token box in the way, and a token stays one disclosure away", () => {
  // The primary button says what happens next.
  assert.equal(pages.githubButton({}), "Sign in with GitHub");
  assert.equal(pages.githubButton({ signedIn: true }), "Connect with GitHub");
  assert.equal(pages.githubButton({ typed: true }), "Connect", "a typed token connects with it");
  const draw = (props: Partial<React.ComponentProps<typeof pages.GitHubSetup>> = {}) =>
    renderToStaticMarkup(<pages.GitHubSetup {...props} />);
  const first = draw();
  const [before, disclosure] = first.split("<details");
  assert.ok(disclosure, "the token field sits in a disclosure");
  assert.doesNotMatch(before, /<input/, "no field before the disclosure");
  assert.doesNotMatch(first, /required/, "nothing has to be filled in");
  assert.doesNotMatch(first, /<details[^>]*\sopen/, "closed until asked for");
  assert.match(disclosure, /<summary>Use an access token instead<\/summary>/);
  assert.match(disclosure, /<input type="password"/);
  assert.match(first, /No token to create or paste/);
  assert.match(draw({ signedIn: true }), /your GitHub sign-in/);
  // Waiting on GitHub: the code, one click to copy it and open GitHub, and no token field.
  const waiting = draw({ code: { user_code: "ABCD-1234", verification_uri: "https://github.com/login/device" } });
  assert.match(waiting, />ABCD-1234</);
  assert.match(waiting, />Copy code and open GitHub</);
  assert.doesNotMatch(waiting, /<input|<details/);
});

test("Connect on GitHub signs in only when it has to, then connects with no token", async () => {
  const code = { user_code: "ABCD-1234", verification_uri: "https://github.com/login/device" };
  const run = async (answers: Record<string, unknown>, token?: string) => {
    const asked: string[] = [];
    const shown: string[] = [];
    const ask = async (method: string, params?: unknown) => {
      asked.push(params === undefined ? method : method + " " + JSON.stringify(params));
      return answers[method] ?? null;
    };
    await pages.connectGitHub(token, (c) => shown.push(c.user_code), pages.githubRun(ask as any), ask as any);
    return { asked, shown };
  };
  assert.deepEqual(await run({}), {
    asked: ["github_sign_in_start", "connect {\"id\":\"github\"}"],
    shown: [],
  }, "signed in already: straight to Connect, no code");
  assert.deepEqual(await run({ github_sign_in_start: code }), {
    asked: ["github_sign_in_start", "github_sign_in_wait", "connect {\"id\":\"github\"}"],
    shown: ["ABCD-1234"],
  }, "signed out: the code shows, the sign-in finishes, then Connect");
  assert.deepEqual(await run({ github_sign_in_start: code }, "typed"), {
    asked: ["connect {\"id\":\"github\",\"token\":\"typed\"}"],
    shown: [],
  }, "a typed token skips the sign-in");
});

test("Cancel, closing the drawer or leaving the page stops the GitHub sign-in, and nothing connects after", async () => {
  const code = { user_code: "ABCD-1234", verification_uri: "https://github.com/login/device" };
  // `during` stops the run while that call is out, as a close or an unmount would.
  const flow = async (during: string) => {
    const asked: string[] = [];
    const shown: string[] = [];
    let run: ReturnType<typeof pages.githubRun>;
    const ask = async (method: string) => {
      asked.push(method);
      if (method === during) run.stop();
      if (method === "github_sign_in_cancel") throw new Error("the bridge has gone");
      return method === "github_sign_in_start" ? code : null;
    };
    run = pages.githubRun(ask as any);
    const connected = await pages.connectGitHub(undefined, (c) => shown.push(c.user_code), run, ask as any);
    return { asked, shown, connected };
  };
  assert.deepEqual(await flow("github_sign_in_start"), {
    asked: ["github_sign_in_start", "github_sign_in_cancel", "github_sign_in_cancel"],
    shown: [],
    connected: null,
  }, "stopped while the code was asked for: the code that came back is closed and never shown");
  assert.deepEqual(await flow("github_sign_in_wait"), {
    asked: ["github_sign_in_start", "github_sign_in_wait", "github_sign_in_cancel"],
    shown: ["ABCD-1234"],
    connected: null,
  }, "stopped while waiting on GitHub: no Connect after");
  // Stopping twice asks the bridge once, and a refused cancel never escapes as an unhandled rejection.
  const asked: string[] = [];
  const run = pages.githubRun((async (method: string) => {
    asked.push(method);
    throw new Error("the bridge has gone");
  }) as any);
  run.stop();
  run.stop();
  await new Promise((done) => setImmediate(done));
  assert.deepEqual(asked, ["github_sign_in_cancel"]);
  assert.equal(run.stopped, true);
  // The drawer closes while it waits on GitHub (the close stops the sign-in); any other busy moment keeps it open.
  assert.equal(pages.canClose(false, false), true);
  assert.equal(pages.canClose(true, true), true);
  assert.equal(pages.canClose(true, false), false);
});

test("a document of blocks reaches the preview pane whole, for the pane to draw its blocks", () => {
  const doc = JSON.stringify({ title: "Launch review", blocks: [{ kind: "image", data: { path: "a.png" } }] });
  assert.deepEqual(pages.previewOf({ kind: "report" }, doc), { markdown: doc });
  assert.deepEqual(pages.previewOf({ kind: "code", language: "json" }, doc), { markdown: doc });
  // Other JSON stays a code block.
  assert.match((pages.previewOf({ kind: "code", language: "json" }, '{"a":1}') as { markdown: string }).markdown, /^~~~json\n/);
});

const limitCard = await import("../src/limit_card");
const MIN = 60_000;

test("the limit card counts down to the reset in hours and minutes", () => {
  assert.equal(limitCard.resetsIn(74 * MIN, 0), "Resets in 1h 14m");
  assert.equal(limitCard.resetsIn(60 * MIN, 0), "Resets in 1h");
  assert.equal(limitCard.resetsIn(30_000, 0), "Resets in 1m", "never 0 while time is left");
  // Was "Resets in 1m": a reset already past froze the card on a minute that never ran out. It says so instead.
  assert.equal(limitCard.resetsIn(-5, 0), "Limit reset");
  assert.equal(limitCard.resetsIn(0, 0), "Limit reset");
  assert.equal(limitCard.resetsIn((2 * 1440 + 3 * 60) * MIN, 0), "Resets in 2d 3h");
  const reset = Date.UTC(2030, 0, 1, 12);
  assert.equal(limitCard.resetsIn(reset, reset - 30 * 1440 * MIN), "Resets Jan 1", "past a week, the date");
});

test("the limit card says whether the turn resumes by itself and offers only another provider", () => {
  const hold = { id: 30, provider: "claude", resets_at_ms: 74 * MIN, armed: true, waiting: false };
  const render = (h: typeof hold, targets: string[]) => renderToStaticMarkup(
    <limitCard.LimitCard hold={h} targets={targets} now={0} onAuto={() => {}} onSwitch={() => {}} onDismiss={() => {}} />,
  );
  const armed = render(hold, ["codex"]);
  assert.match(armed, /Claude reached its usage limit/);
  assert.match(armed, /Resets in 1h 14m/);
  assert.match(armed, /Auto-resume armed/);
  assert.match(armed, /aria-pressed="true"[^>]*>.*Auto-resume on reset/);
  assert.match(armed, /Switch to Codex now/);
  assert.match(armed, />Dismiss</);
  const paused = render({ ...hold, armed: false }, []);
  assert.match(paused, /Paused at limit/);
  assert.match(paused, /aria-pressed="false"/);
  assert.doesNotMatch(paused, /Switch to/, "no other provider is signed in");
  assert.doesNotMatch(render(hold, ["claude"]), /Switch to/, "never the provider that is out of usage");
  assert.doesNotMatch(armed, /style=|\u00b7/);
});

test("a limit whose reset has passed says so, and the card wakes for each minute up to it, then no more", () => {
  const hold = { id: 30, provider: "claude", resets_at_ms: 1_000, armed: false, waiting: false };
  const html = renderToStaticMarkup(
    <limitCard.LimitCard hold={hold} targets={[]} now={2_000} onAuto={() => {}} onSwitch={() => {}} onDismiss={() => {}} />,
  );
  assert.match(html, /Limit reset/);
  assert.doesNotMatch(html, /Resets in/);
  assert.equal(limitCard.untilChange(90 * 1000, 0), 30_000, "to the next whole minute");
  assert.equal(limitCard.untilChange(60 * 1000, 0), 60_000);
  assert.equal(limitCard.untilChange(1_000, 0), 1_000, "the last wake is the reset itself");
  assert.equal(limitCard.untilChange(1_000, 1_000), undefined, "past the reset nothing wakes it again");
});

test("Continuity: auto-resume on, failover opt-in and cross-provider, a backup pick only with two providers", () => {
  const render = (prefs: Record<string, unknown>, providers: string[]) => renderToStaticMarkup(
    <pages.ContinuityView prefs={prefs} providers={providers} save={() => {}} />,
  );
  const fresh = render({}, ["claude", "codex"]);
  assert.match(fresh, /Auto-resume paused turns after usage resets/);
  assert.match(fresh, /aria-label="Auto-resume paused turns after usage resets" aria-checked="true"/);
  assert.match(fresh, /aria-label="Auto-failover to another signed-in provider at 100%" aria-checked="false"/);
  assert.match(fresh, /Never rotates between accounts of the same provider/);
  assert.doesNotMatch(fresh, /Backup provider/, "failover is off");
  const on = render({ auto_failover: true, failover_order: ["codex"] }, ["claude", "codex"]);
  assert.match(on, /Backup provider/);
  assert.match(on, />Codex</);
  assert.doesNotMatch(render({ auto_failover: true }, ["claude"]), /Backup provider/, "one provider has no backup");
});

test("a provider's CLI shows its version, an update when one is found, and whether it updates by itself", () => {
  const render = (cli: Record<string, unknown>, busy = "") => renderToStaticMarkup(
    <pages.CliUpdateRows
      cli={{ name: "claude", available: false, auto: false, can_update: true, ...cli }}
      name="Claude Code" busy={busy} update={() => {}} auto={() => {}} />,
  );
  const found = render({ version: "2.1.4", latest: "2.1.9", available: true });
  assert.match(found, /Version 2\.1\.4/);
  assert.match(found, /Version 2\.1\.9 is available\./);
  // Changed expectation: the update was a round primary pill; in a provider's detail every action is the squarish
  // family now, and the one primary is its solid member.
  assert.match(found, /class="sq row solid"[^>]*>Update to 2\.1\.9</);
  assert.match(render({ version: "2.1.9", latest: "2.1.9" }), /class="sq row"[^>]*>Update now</);
  assert.match(found, /aria-label="Update Claude Code automatically" aria-checked="false"/);
  const current = render({ version: "2.1.9", latest: "2.1.9", auto: true });
  assert.match(current, /Up to date\./);
  assert.match(current, />Update now</);
  assert.match(current, /aria-label="Update Claude Code automatically" aria-checked="true"/);
  assert.match(render({ version: "2.1.4" }), /Checked for a new version at launch and every 6 hours\./);
  assert.match(render({}), /Version unknown/);
  assert.doesNotMatch(render({ version: "1", can_update: false }), /Update now/, "no update command, no button");
  const running = render({ version: "2.1.4", latest: "2.1.9", available: true }, "Updating Claude Code");
  assert.match(running, /disabled=""[^>]*>Updating…</);
});

test("an unavailable update explains what to do without offering a dead button", () => {
  const note = "Use the original installer to update this copy.";
  const html = renderToStaticMarkup(
    <pages.CliUpdateRows
      cli={{ name: "codex", available: true, version: "0.1.0", latest: "0.2.0", auto: false, can_update: false, update_note: note }}
      name="Codex" busy="" update={() => {}} auto={() => {}} />,
  );
  assert.doesNotMatch(html, /Update automatically/);
  assert.match(html, /Version 0\.2\.0 is available\./);
  assert.ok(html.includes(note));
  assert.doesNotMatch(html, /Update now|Update to/);
});

test("a CLI whose version could not be read is never called up to date", () => {
  const render = (cli: Record<string, unknown>) => renderToStaticMarkup(
    <pages.CliUpdateRows
      cli={{ name: "claude", available: false, auto: false, can_update: true, ...cli }}
      name="Claude Code" busy="" update={() => {}} auto={() => {}} />,
  );
  const known = render({ latest: "2.1.9" });
  assert.match(known, /Version unknown/);
  assert.match(known, /Latest is 2\.1\.9\./);
  assert.doesNotMatch(known, /Up to date/);
  assert.match(known, />Update now</, "it can still be updated");
  assert.match(render({}), /Checked for a new version at launch and every 6 hours\./);
});

test("Control counts a thread waiting on its side threads as running", () => {
  const thread = { id: "9", title: "Fan out", workspace: "Studio", branch: "", machine_name: "", status: "Waiting",
    diff_add: 0, diff_del: 0, last_at_ms: DAY };
  const html = station({ page: "Control", home: { ...home, pending: [], workbench: { threads: [thread] } } });
  // Changed expectation: Control opened on four count tiles; it now opens on one summary line, the timeline's legend.
  assert.match(html, /<b>1<\/b> running/);
});

test("a dismissed limit card keeps an armed resume in sight with its countdown and Cancel", async () => {
  const { LimitCard } = await import("../src/limit_card");
  const hold = { id: 30, provider: "claude", resets_at_ms: HOUR + 14 * 60_000, armed: true, waiting: false };
  const props = { targets: [], now: 0, onAuto() {}, onSwitch() {}, onDismiss() {} };
  const chip = renderToStaticMarkup(<LimitCard hold={hold} {...props} dismissed />);
  assert.match(chip, /class="limitHold limitChip" role="status" aria-label="Claude auto-resume"/);
  assert.match(chip, /<b>Claude<\/b><span>Resumes in 1h 14m<\/span>/);
  assert.match(chip, />Cancel<\/button>/);
  assert.doesNotMatch(chip, /Dismiss|Switch to|\u00b7/);
  // Nothing armed, nothing left to cancel: a dismissed card is gone.
  assert.equal(renderToStaticMarkup(<LimitCard hold={{ ...hold, armed: false }} {...props} dismissed />), "");
  assert.match(renderToStaticMarkup(<LimitCard hold={hold} {...props} />), />Dismiss</);
});

test("a Pilot's direct message says the one folder it works in, its own workspace when none is chosen", () => {
  // product-copy: begin
  const own = "Nova Workspace";
  // product-copy: end
  assert.equal(roster.pilotPlaceholder("Atlas"), "Message Atlas in " + own);
  assert.equal(roster.pilotPlaceholder("Atlas", null), "Message Atlas in " + own);
  assert.equal(roster.pilotPlaceholder("Atlas", "/Users/sam/dev/atlas-app/"), "Message Atlas in atlas-app");
  assert.equal(roster.pilotPlaceholder("Atlas", "C:\\dev\\atlas-app"), "Message Atlas in atlas-app");
  const main = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(main, /project: channel \? scope\.project : project/, "a DM never sends the project picked last");
  const pages = readFileSync(new URL("../src/pages.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(pages, /Automatic \(active project/, "the Pilot's page names no folder it will not use");
});
