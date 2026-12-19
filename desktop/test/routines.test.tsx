import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire, register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";

// The area imports stylesheets, which only the bundler reads: here each is an empty module. The bridge is a stub that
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
const unavailable = "no such table: routine_runs";
const calls: string[] = [];
g.nova = {
  call: async (method: string) => {
    calls.push(method);
    if (method === "routines") throw new Error(unavailable);
    return null;
  },
  listen: () => () => {},
  folder: async () => undefined,
  preview: async () => {},
};

const r = await import("../src/routines");
type Routine = import("../src/api").Routine;
type Run = import("../src/api").RoutineRun;

const routine = (over: Partial<Routine>): Routine => ({ enabled: true, prompt: "Sort the inbox", ...over });
const run = (over: Partial<Run>): Run => ({
  id: 1, teammate: "atlas", trigger: "every", status: "done", thread_id: 7, note: "", started_at: 1_000, ended_at: 41_000, ...over,
});

test("a routine's trigger reads in plain words", () => {
  const at = (weekdays: number[], tz?: string) => r.whenWords(routine({ at: { time: "09:00", weekdays, ...(tz ? { tz } : {}) } }));
  assert.equal(at([1, 2, 3, 4, 5]), "Every weekday at 09:00");
  assert.equal(at([]), "Every day at 09:00");
  assert.equal(at([0, 1, 2, 3, 4, 5, 6]), "Every day at 09:00");
  assert.equal(at([1]), "Mondays at 09:00");
  assert.equal(at([5, 1, 3]), "Mon, Wed and Fri at 09:00");
  assert.equal(at([0, 6]), "Weekends at 09:00");
  assert.equal(at([1, 2, 3, 4, 5], "America/New_York"), "Every weekday at 09:00, New York time");
  assert.equal(r.whenWords(routine({ every_minutes: 15 })), "Every 15 minutes");
  assert.equal(r.whenWords(routine({ every_minutes: 60 })), "Every hour");
  assert.equal(r.whenWords(routine({ every_minutes: 240 })), "Every 4 hours");
  assert.equal(r.whenWords(routine({ on: "ci_failed" })), "When a pull request's checks fail");
  assert.equal(r.whenWords(routine({ every_minutes: 30, on: "thread_done" })), "Every 30 minutes, and when a thread finishes");
  assert.equal(r.whenWords(routine({})), "Not set");
});

test("the next run reads on this computer's clock, and a run's time and length read short", () => {
  const now = new Date(2026, 9, 30, 10, 0).getTime();
  const at = (d: number, h: number, m = 0) => new Date(2026, 9, 30 + d, h, m).getTime();
  assert.equal(r.nextWords(null, now), "");
  assert.equal(r.nextWords(now - 5_000, now), "Now");
  assert.equal(r.nextWords(at(0, 10, 12), now), "In 12 min");
  assert.equal(r.nextWords(at(0, 15), now), "Today 15:00");
  assert.equal(r.nextWords(at(1, 9), now), "Tomorrow 09:00");
  assert.equal(r.nextWords(at(3, 9), now), "Mon 09:00");
  assert.equal(r.nextWords(at(10, 9), now), "Nov 9 09:00");
  const evening = Date.UTC(2026, 11, 17, 20, 0);
  assert.equal(r.nextWords(Date.UTC(2026, 11, 18, 8, 0), evening, "Europe/Lisbon"), "Tomorrow 08:00");
  assert.equal(r.nextWords(Date.UTC(2026, 11, 18, 8, 0), evening, "Asia/Tokyo"), "Today 17:00");
  assert.equal(r.nextWords(Date.UTC(2026, 11, 22, 8, 0), evening, "America/New_York"), "Tue 03:00");
  assert.equal(r.nextWords(Date.UTC(2027, 0, 5, 8, 0), evening, "Europe/Lisbon"), "Jan 5 08:00");
  assert.equal(r.ranWords(at(0, 9), now), "Today 09:00");
  assert.equal(r.ranWords(at(-1, 9), now), "Yesterday 09:00");
  assert.equal(r.agoWords(now - 30_000, now), "just now");
  assert.equal(r.agoWords(now - 3 * 3600_000, now), "3h ago");
  assert.equal(r.took(run({ started_at: 0, ended_at: 40_000 })), "40s");
  assert.equal(r.took(run({ started_at: 0, ended_at: 65 * 60_000 })), "1h 5m");
  assert.equal(r.took(run({ ended_at: null })), "");
  assert.equal(r.triggerWords("late"), "Late, after sleep");
  assert.equal(r.triggerWords("manual"), "Run now");
  assert.equal(r.triggerWords("ci_failed"), "Checks fail");
});

test("a routine's state: a waiting question first, then its newest run that did something", () => {
  const ask = { id: 3, thread_id: 9, label: "Which runtime?", deadline: 0, live: true, can_allow: true, answer_in_thread: false };
  assert.deepEqual(r.stateOf({ runs: [run({ status: "failed" })], needs_you: ask }), { kind: "NeedsYou", words: "Needs you", thread: 9 });
  assert.equal(r.stateOf({ runs: [], needs_you: null }).words, "Not run yet");
  const failed = r.stateOf({ runs: [run({ status: "failed", thread_id: 12 })], needs_you: null });
  assert.equal(failed.kind, "Failed");
  assert.equal(failed.thread, 12);
  const going = r.stateOf({ runs: [run({ status: "skipped", thread_id: null }), run({ status: "running", ended_at: null })], needs_you: null });
  assert.equal(going.kind, "Working");
  const missed = r.stateOf({ runs: [run({ status: "missed", thread_id: null })], needs_you: null });
  assert.deepEqual([missed.kind, missed.words], ["Quiet", "Missed"]);
});

test("the editor starts a new routine safe and saves one clock or one event, never under five minutes", () => {
  const blank = r.draftOf(undefined, "atlas", "C:/src/app");
  assert.equal(blank.access, "read", "a new routine only looks");
  assert.equal(blank.missed, "run");
  assert.deepEqual(r.routineOf({ ...blank, prompt: " Check CI " }), {
    enabled: true, prompt: "Check CI", access: "read", project: "C:/src/app", missed: "run",
    at: { time: "09:00", weekdays: [1, 2, 3, 4, 5] },
  });
  const clock = (d: Partial<ReturnType<typeof r.draftOf>>) => {
    const { every_minutes, at, on } = r.routineOf({ ...blank, ...d });
    return { every_minutes, at, on };
  };
  assert.deepEqual(clock({ when: "every", minutes: 2 }), { every_minutes: 5, at: undefined, on: undefined });
  assert.deepEqual(clock({ days: [0, 1, 2, 3, 4, 5, 6], tz: "Europe/Lisbon" }), {
    every_minutes: undefined, at: { time: "09:00", weekdays: [], tz: "Europe/Lisbon" }, on: undefined,
  });
  const event = r.routineOf({ ...blank, when: "on", event: "ci_failed" });
  assert.equal(event.on, "ci_failed");
  assert.equal(event.missed, undefined, "an event run is never missed");
  const template: Routine = {
    enabled: true, name: "Write standup notes", prompt: "Write my notes", access: "read", missed: "skip",
    at: { time: "09:30", weekdays: [1, 2, 3, 4, 5] },
  };
  const back = r.routineOf(r.draftOf(template, "atlas", ""));
  assert.deepEqual(back, template);
  // Changed contract: a missing access now reads as read only, matching the store, which fails closed.
  assert.equal(r.draftOf(routine({ every_minutes: 30 }), "atlas", "").access, "read");
  assert.equal(r.draftOf(routine({ every_minutes: 30, access: "work" }), "atlas", "").access, "work");
});

test("a saved routine with no folder keeps its Pilot's own folder; only a new one starts in the current project", () => {
  const hourly = routine({ every_minutes: 60 });
  assert.equal(r.draftOf(hourly, "atlas", "C:/src/app", true).project, "", "a saved routine keeps no folder");
  assert.equal(r.draftOf({ ...hourly, project: "C:/src/lib" }, "atlas", "C:/src/app", true).project, "C:/src/lib");
  assert.equal(r.draftOf(undefined, "atlas", "C:/src/app").project, "C:/src/app", "a new routine starts in the current project");
  assert.equal(r.draftOf(hourly, "atlas", "C:/src/app").project, "C:/src/app", "a template is a new routine");
  assert.equal(r.routineOf(r.draftOf(hourly, "atlas", "C:/src/app", true)).project, undefined);
  const scout = { id: "scout", name: "Scout", role: "", agent: "claude", routine: hourly };
  const html = renderToStaticMarkup(
    <r.RoutineEditor edit="Edit routine" project="C:/src/app" home={{ projects: [{ name: "app", path: "C:/src/app" }], pilots: [scout] } as any}
      pilot={scout as any} refresh={() => {}} form={() => {}} />,
  );
  assert.match(html, /<option value="" selected="">Its Pilot&#x27;s own folder<\/option>/);
  assert.match(html, /<option value="C:\/src\/app">app<\/option>/);
});

test("a routine row says who, when, next, how it went and what waits on you, with Run now and the switch", () => {
  const row = {
    id: "atlas", pilot: "Atlas", agent: "claude", title: "Morning triage", tz: "UTC",
    routine: routine({ name: "Morning triage", access: "read", at: { time: "09:00", weekdays: [1, 2, 3, 4, 5] } }),
    next_at: Date.now() + 12 * 60_000,
    runs: [run({ status: "failed", thread_id: 42, note: "Build broke", ended_at: Date.now() - 60_000 })],
    needs_you: { id: 5, thread_id: 42, label: "Which runtime should the brief assume?", deadline: 0, live: true, can_allow: true },
    looks: true, pilot_reads_only: false,
  };
  const html = renderToStaticMarkup(
    <r.RoutineItem row={row as any} now={Date.now()} open toggle={() => {}} edit={() => {}} refresh={() => {}} go={() => {}} />,
  );
  // The words a person reads, whatever elements carry them ("Next" is its own muted label).
  const text = html.replace(/<[^>]+>/g, "");
  for (const words of ["Morning triage", "Atlas", "Every weekday at 09:00", "Only looks", "Next In 12 min", "Run now", "Edit"])
    assert.ok(text.includes(words), words);
  assert.match(html, /class="routineState NeedsYou"[^>]*>.*Needs you/);
  assert.match(html, /Waits for you:<\/b> Which runtime should the brief assume\?/);
  for (const action of ["Allow", "Decline", "Open"]) assert.match(html, new RegExp(">" + action + "<"));
  assert.match(html, /role="switch"[^>]*aria-checked="true"/);
  assert.match(html, /aria-label="Run history"/);
  assert.match(html, /class="routineState Failed"><b>Failed<\/b>/);
  // A pending question does not make the previous failure note safe to display.
  assert.doesNotMatch(html, /Build broke/);
  assert.ok(html.includes("This run failed. Open the thread for details."));
  const off = renderToStaticMarkup(
    <r.RoutineItem row={{ ...row, needs_you: null, routine: { ...row.routine, enabled: false } } as any} now={Date.now()} open={false}
      toggle={() => {}} edit={() => {}} refresh={() => {}} go={() => {}} />,
  );
  assert.match(off, /class="routineNext"[^>]*>Off</);
  // Changed contract: the row says what a run may really do (`looks`, the narrower of the routine's access and its
  // Pilot's), not the routine's own access. A routine with no access only looks; one that may make changes does not,
  // unless its Pilot is Read only.
  const meta = (access: string | undefined, looks: boolean) => renderToStaticMarkup(
    <r.RoutineItem row={{ ...row, needs_you: null, looks, pilot_reads_only: access === "work" && looks, routine: { ...row.routine, access } } as any}
      now={Date.now()} open={false} toggle={() => {}} edit={() => {}} refresh={() => {}} go={() => {}} />,
  );
  assert.match(meta(undefined, true), />Only looks</);
  assert.doesNotMatch(meta("work", false), />Only looks</);
  assert.match(meta("work", true), />Only looks</, "a work routine of a Read only Pilot only looks");
  assert.match(off, /<button[^>]*aria-disabled="true"[^>]*aria-describedby="[^"]+"/);
  assert.doesNotMatch(off, /Run history/);
});

test("a zone this computer does not know reads on this computer's clock, and its row still renders", () => {
  const evening = Date.UTC(2026, 11, 17, 20, 0);
  const at = Date.UTC(2026, 11, 19, 8, 0);
  assert.equal(r.nextWords(at, evening, "Mars/Olympus_Mons"), r.nextWords(at, evening));
  const row = {
    id: "atlas", pilot: "Atlas", agent: "claude", title: "Morning triage", tz: "Mars/Olympus_Mons",
    routine: routine({ at: { time: "09:00", weekdays: [], tz: "Mars/Olympus_Mons" } }),
    next_at: at, runs: [], needs_you: null,
  };
  const render = (over: object) => renderToStaticMarkup(
    <r.RoutineItem row={{ ...row, ...over } as any} now={evening} open={false} toggle={() => {}} edit={() => {}} refresh={() => {}} go={() => {}} />,
  ).replace(/<[^>]+>/g, "");
  assert.ok(render({}).includes("Next " + r.nextWords(at, evening)));
  // The row reads the zone the schedule runs in, which the backend resolves even when the routine names none.
  assert.ok(render({ tz: "Asia/Tokyo", routine: routine({ at: { time: "17:00", weekdays: [] } }) }).includes("Next Tomorrow 17:00"));
});

test("a routine the store changed on its own shows its notice once, as a quiet line", () => {
  const note = "Now only looks. Choose Can make changes to give it its Pilot's access again.";
  const row = {
    id: "atlas", pilot: "Atlas", agent: "claude", title: "Morning triage", tz: "UTC",
    routine: routine({ every_minutes: 60 }), next_at: null, runs: [], needs_you: null, looks: true, pilot_reads_only: false,
  };
  const item = (over: Partial<Routine>) => renderToStaticMarkup(
    <r.RoutineItem row={{ ...row, routine: { ...row.routine, ...over } } as any} now={0} open={false}
      toggle={() => {}} edit={() => {}} refresh={() => {}} go={() => {}} />,
  );
  const html = item({ notice: note } as Partial<Routine>);
  assert.match(html, /<p class="muted routineNotice">Now only looks\./);
  assert.ok(html.replaceAll("&#x27;", "'").includes(note + "</p>"));
  assert.doesNotMatch(item({}), /routineNotice/);
});

test("a saved seven-minute routine accepts edits without changing its interval", () => {
  const { JSDOM } = createRequire(import.meta.url)("jsdom");
  const pilot = { id: "atlas", name: "Atlas", agent: "claude", routine: routine({ every_minutes: 7 }) };
  const html = renderToStaticMarkup(
    <r.RoutineEditor edit="Edit routine" home={{ projects: [], pilots: [pilot] } as any} pilot={pilot as any}
      refresh={() => {}} form={() => {}} />,
  );
  const doc = JSDOM.fragment(html);
  const minutes = doc.querySelector('[aria-label="Minutes between runs"]');
  assert.equal(minutes.value, "7");
  doc.querySelector("textarea").value = "Read the build log";
  assert.ok(minutes.form.checkValidity(), "Save accepts the Pilot's interval");
  for (const invalid of ["4", "7.5"]) {
    minutes.value = invalid;
    assert.equal(minutes.form.checkValidity(), false, invalid);
  }
});

test("a Read only Pilot's routine only looks: the editor turns off Can make changes and says why", () => {
  const scout = (permission: string) => ({
    id: "scout", name: "Scout", role: "", agent: "claude", permission, routine: routine({ every_minutes: 60, access: "work" }),
  });
  const editor = (permission: string) => renderToStaticMarkup(
    <r.RoutineEditor edit="Edit routine" home={{ projects: [], pilots: [scout(permission)] } as any} pilot={scout(permission) as any}
      refresh={() => {}} form={() => {}} />,
  );
  const locked = editor("read_only");
  assert.match(locked, /<button[^>]*aria-disabled="true"[^>]*>Can make changes</);
  assert.match(locked, /aria-disabled="true"[^>]*>Can make changes<svg[^>]*aria-hidden="true"/);
  assert.ok(locked.replace(/<[^>]+>/g, "").includes("Scout is Read only, so its routine only looks."));
  const open = editor("ask_first");
  assert.doesNotMatch(open, /<button[^>]*aria-disabled="true"[^>]*>Can make changes</);
  assert.doesNotMatch(open, /is Read only/);
});

test("a waiting question that asks for an answer offers Answer in its thread, not Allow", () => {
  const why = "It asks for an answer: give it in its thread.";
  const row = {
    id: "atlas", pilot: "Atlas", agent: "claude", title: "Morning triage", tz: "UTC",
    routine: routine({ every_minutes: 60 }), next_at: null, runs: [],
    needs_you: { id: 5, thread_id: 42, label: "Which runtime?", deadline: 0, live: true, can_allow: false, answer_in_thread: true, allow_unavailable_reason: why },
  };
  const item = (needs_you: object) => (
    <r.RoutineItem row={{ ...row, needs_you: { ...row.needs_you, ...needs_you } } as any} now={0} open={false}
      toggle={() => {}} edit={() => {}} refresh={() => {}} go={() => {}} />
  );
  const ask = renderToStaticMarkup(item({}));
  assert.match(ask, new RegExp('<button type="button" class="sq row solid" title="' + why.replace(/[.:]/g, "\\$&") + '">Answer</button>'));
  assert.doesNotMatch(ask, />Allow</);
  assert.match(ask, />Decline</);
  // A question no longer live keeps today's actions: no Answer, Decline and Open.
  const stale = renderToStaticMarkup(item({ live: false }));
  assert.doesNotMatch(stale, />Answer</);
  assert.doesNotMatch(stale, />Allow</);
  for (const action of ["Decline", "Open"]) assert.match(stale, new RegExp(">" + action + "<"));
});

test("a blocked question explains why inline, with no way to allow it from the row", () => {
  const why = "This routine is off.";
  for (const live of [false, true]) {
    const row = {
      id: "atlas", pilot: "Atlas", title: "Morning triage", routine: routine({ every_minutes: 60 }),
      next_at: null, waiting_for: "answer", runs: [],
      needs_you: { id: 5, thread_id: 42, label: "Publish?", live, can_allow: false, allow_unavailable_reason: why },
    };
    const html = renderToStaticMarkup(
      <r.RoutineItem row={row as any} now={0} open={false} toggle={() => {}} edit={() => {}} refresh={() => {}} go={() => {}} />,
    );
    assert.ok(html.replace(/<[^>]+>/g, "").includes(why));
    assert.doesNotMatch(html, />(Allow|Answer)</);
    assert.match(html, />Decline</);
    assert.match(html, />Open</);
  }
});

test("the collapsed row shows a failed launch and what delays the next run", () => {
  const note = "This Pilot runs on another computer.";
  // The adjacent badge already says "Needs you". The schedule column explains when the next run can start.
  for (const [waiting_for, words] of [["answer", "After your reply"], ["run", "After this run"], ["activity", "Paused for inactivity"]]) {
    const row = {
      id: "atlas", pilot: "Atlas", title: "Morning triage", routine: routine({ every_minutes: 60 }),
      next_at: null, waiting_for, runs: [run({ status: "failed", note, thread_id: null })],
    };
    const html = renderToStaticMarkup(
      <r.RoutineItem row={row as any} now={0} open={false} toggle={() => {}} edit={() => {}} refresh={() => {}} go={() => {}} />,
    );
    const text = html.replace(/<[^>]+>/g, "");
    // Failure notes are untrusted even when the start did not create a thread.
    assert.ok(!html.includes(note));
    assert.ok(text.includes("This run failed to start."));
    assert.doesNotMatch(text, /Open the thread/);
    assert.ok(text.includes(words));
    assert.doesNotMatch(text, /Next Now|Waiting for you/);
  }
});

test("routines announce loading before offering templates or a new routine", () => {
  const html = renderToStaticMarkup(
    <r.RoutinesPage home={{ pilots: [] } as any} rev={0} refresh={() => {}} go={() => {}} form={() => {}} />,
  );
  assert.match(html, /role="status"[^>]*>.*Loading routines/);
  assert.doesNotMatch(html, /Start from a template|New Pilot|New routine/);
});

test("the routines list uses theme spacing for row gaps and indents", async () => {
  const { readFile } = await import("node:fs/promises");
  const css = await readFile(new URL("../src/routines.css", import.meta.url), "utf8");
  const list = css.slice(0, css.indexOf(".routineHistory > li"));
  const spacing = [...list.matchAll(/^\s*(?:gap|margin|padding):\s*([^;]+);/gm)].map((m) => m[1]);
  assert.ok(spacing.some((s) => s.includes("var(--space-")));
  for (const value of spacing) assert.doesNotMatch(value, /\dpx/);
});

test("a failed routines query offers a retry without exposing storage details", async () => {
  const { queries } = await import("../src/api");
  const query = queries.query("routines");
  let stop!: () => void;
  const ready = new Promise<void>((resolve) => { stop = query.subscribe(resolve); });
  try {
    await ready;
    assert.equal(query.getSnapshot()?.error, unavailable);
    const html = renderToStaticMarkup(
      <r.RoutinesPage home={{ pilots: [] } as any} rev={0} refresh={() => {}} go={() => {}} form={() => {}} />,
    );
    assert.match(html, /role="alert"[^>]*>.*Couldn’t load routines/);
    assert.match(html, />Try again<\/button>/);
    assert.doesNotMatch(html, /no such table|Loading routines|Start from a template/);
  } finally {
    stop();
  }
});

test("the routine sheet, templates, rows and history use theme measurements", async () => {
  const { readFile } = await import("node:fs/promises");
  const css = await readFile(new URL("../src/routines.css", import.meta.url), "utf8");
  const pixels = /\b\d+(?:\.\d+)?px\b/;
  assert.match("border-top: 1px solid var(--line)", pixels);
  assert.doesNotMatch("border-top: var(--hairline) solid var(--line)", pixels);
  assert.match(css, /\.routineSheet/);
  assert.doesNotMatch(css, pixels);
  const time = css.match(/\.routineSheet \.chips input\[type="time"\]\s*\{([^}]*)\}/)?.[1] || "";
  assert.match(time, /min-width: var\(--time-input-min\)/);
});

test("disabled Run now has a quiet foreground and surface", async () => {
  const { readFile } = await import("node:fs/promises");
  const css = await readFile(new URL("../src/theme.css", import.meta.url), "utf8");
  assert.match(css, /button\.sq:not\(:disabled\):not\(\[aria-disabled="true"\]\):hover\s*\{[^}]*color: var\(--t1\)/);
  const disabled = css.match(/button\.sq:disabled,\s*button\.sq\[aria-disabled="true"\]\s*\{([^}]*)\}/)?.[1] || "";
  assert.match(disabled, /color: var\(--quiet\)/);
  assert.match(disabled, /background: var\(--s1\)/);
});

test("disabled access segments stay quiet even under the pointer", async () => {
  const { readFile } = await import("node:fs/promises");
  const css = await readFile(new URL("../src/pages_v2.css", import.meta.url), "utf8");
  assert.match(css, /\.segs button\[aria-pressed="true"\]\s*\{[^}]*color: var\(--t1\)/);
  const disabled = css.match(/\.segs button:disabled,\s*:root \.segs button\[aria-disabled="true"\]\s*\{([^}]*)\}/)?.[1] || "";
  assert.match(disabled, /color: var\(--quiet\)/);
  assert.match(disabled, /background: transparent/);
});

test("the routine editor uses the solid square action for both Save and Create", () => {
  const pilot = { id: "scout", name: "Scout", agent: "claude", role: "" };
  for (const [edit, caption] of [["Edit routine", "Save"], ["Add routine", "Create routine"]]) {
    const html = renderToStaticMarkup(
      <r.RoutineEditor edit={edit} home={{ projects: [], pilots: [pilot] } as any} pilot={pilot as any}
        refresh={() => {}} form={() => {}} />,
    );
    const button = html.match(new RegExp(`<button[^>]*>${caption}</button>`))?.[0] || "";
    assert.match(button, /class="sq solid"/);
  }
});

function historyRow(note: string, status: string, open: boolean, thread_id: number | null) {
  return renderToStaticMarkup(
    <r.RoutineItem row={{ id: "atlas", pilot: "Atlas", title: "Checks", routine: routine({ every_minutes: 60 }),
      next_at: null, runs: [run({ status, note, thread_id })] } as any}
      now={0} open={open} toggle={() => {}} edit={() => {}} refresh={() => {}} go={() => {}} />,
  );
}

test("failed runs show fixed copy once, without notes or tooltips, even with no thread", () => {
  // A reset time in a note is provider text, not a structured reset time.
  for (const note of [
    "You've hit your usage limit (request ID req_456)",
    "Added, with a test.\n\nIt hit its usage limit and stopped: Claude AI usage limit reached|1893456000",
    "It hit its usage limit and stopped: raw provider data",
    "The folder is missing.",
    "",
  ]) {
    for (const [open, thread] of [[false, null], [true, null], [true, 7]] as const) {
      const html = historyRow(note, "failed", open, thread);
      assert.doesNotMatch(html, /req_456|usage limit|Added|Claude AI|1893456000|raw provider data|folder is missing|\|/);
      // A failed start has no thread to open, so only direct people to a thread when Open is available.
      const message = thread ? "This run failed. Open the thread for details." : "This run failed to start.";
      assert.equal(html.split(message).length, 2);
      assert.equal(html.includes(">Open</button>"), !!thread);
      assert.equal(html.includes("Open the thread"), !!thread);
      if (open) assert.ok(html.includes(`<span class="routineNote">${message}</span>`));
    }
  }
});

test("successful summaries that quote provider messages are preserved verbatim", () => {
  const summary = "Documented the error: Claude AI usage limit reached|1893456000";
  assert.ok(historyRow(summary, "done", true, 7).includes(">" + summary + "<"));
});

test("the instructions own their validation and the trigger covers hours as well as minutes", () => {
  const html = renderToStaticMarkup(
    <r.RoutineEditor edit="Add routine" home={{ projects: [], pilots: [] } as any} refresh={() => {}} form={() => {}} />,
  );
  assert.match(html, /<textarea[^>]*aria-describedby="routine-instructions-error"/);
  assert.match(html, />Repeating</);
  assert.match(html, /type="time"[^>]*aria-label="Time of day"/);
});

// These actions stay in the tab order so keyboard users can discover why they are unavailable.
for (const control of ["Run now", "Can make changes"]) {
  test(control + " stays focusable, explains the restriction and ignores activation", async () => {
    const { JSDOM } = createRequire(import.meta.url)("jsdom");
    const dom = new JSDOM("<main></main>", { url: "https://example.test" });
    const { document } = dom.window as Window;
    const host = document.querySelector("main")!;
    const previous = { window: g.window, document: g.document, matchMedia: g.matchMedia, IS_REACT_ACT_ENVIRONMENT: g.IS_REACT_ACT_ENVIRONMENT };
    calls.length = 0;
    Object.assign(g, {
      window: dom.window,
      document,
      matchMedia: () => ({ matches: true, addEventListener() {}, removeEventListener() {} }),
      IS_REACT_ACT_ENVIRONMENT: true,
    });
    const { createRoot } = await import("react-dom/client");
    const root = createRoot(host);
    const button = () => [...host.querySelectorAll("button")].find((b) => b.textContent?.trim() === control)!;
    const render = (state: "off" | "running" | "elsewhere" | "unknown" | "available") => React.act(async () => {
      const pilot = { id: "atlas", name: "Atlas", permission: state === "available" ? "ask_first" : "read_only",
        routine: routine({ enabled: state !== "off", every_minutes: 60, access: "read" }) };
      const row = { ...pilot, pilot: "Atlas", title: "Checks", pilot_local: state === "unknown" ? null : state !== "elsewhere",
        runs: state === "running" ? [run({ status: "running" })] : [] };
      root.render(control === "Run now"
        ? <r.RoutineItem row={row as any} now={0} open={false} toggle={() => {}} edit={() => {}} refresh={() => {}} go={() => {}} />
        : <r.RoutineEditor edit="Edit routine" home={{ projects: [], pilots: [pilot] } as any} pilot={pilot as any}
            refresh={() => {}} form={() => {}} />);
    });
    try {
      const blocked = control === "Run now" ? ["off", "running", "elsewhere"] as const : ["off"] as const;
      for (const state of blocked) {
        await render(state);
        const action = button();
        action.focus();
        assert.ok(document.activeElement === action);
        assert.equal(action.tabIndex, 0);
        assert.equal(action.getAttribute("aria-disabled"), "true");
        assert.equal(action.hasAttribute("title"), false);
        const description = document.getElementById(action.getAttribute("aria-describedby") || "");
        assert.ok(description && !description.closest('[hidden], [aria-hidden="true"]'));
        const reason = control !== "Run now" ? /Atlas is Read only/ : state === "off" ? /Turn it on/
          : state === "elsewhere" ? /this computer.*Run now/i : /running/;
        assert.match(description.textContent || "", reason);
        await React.act(async () => action.click());
        assert.ok(!calls.includes("routine_run_now"));
      }
      if (control === "Run now") {
        await render("unknown");
        assert.notEqual(button().getAttribute("aria-disabled"), "true");
        assert.equal(button().hasAttribute("aria-describedby"), false);
      }
      // Unlock the same draft to reveal any change hidden by the Pilot's restriction.
      await render("available");
      assert.notEqual(button().getAttribute("aria-disabled"), "true");
      assert.equal(button().hasAttribute("aria-describedby"), false);
      if (control === "Can make changes") assert.equal(button().getAttribute("aria-pressed"), "false");
      await React.act(async () => button().click());
      if (control === "Run now") assert.equal(calls.filter((m) => m === "routine_run_now").length, 1);
      else assert.equal(button().getAttribute("aria-pressed"), "true");
    } finally {
      await React.act(async () => root.unmount());
      Object.assign(g, previous);
      dom.window.close();
    }
  });
}
