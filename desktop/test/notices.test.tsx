// Notices: the toaster's cards, which wear the update sheet's glass, and the OS notifications the window raises for
// what moved while the person was away (notice.ts, notices.cjs).
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readdirSync, readFileSync } from "node:fs";
import { parseAst } from "vite";

const css = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8")
  .replace(/\r\n/g, "\n")
  .replace(/\/\*[\s\S]*?\*\//g, "");
// What theme.css sets for `selector`: every rule that names it exactly, merged in source order.
function sets(selector: string) {
  const out: Record<string, string> = {};
  for (const [, head, body] of css.matchAll(/([^{};]*)\{([^{}]*)\}/g)) {
    if (!head.split(",").some((s) => s.replace(/\s+/g, " ").trim() === selector)) continue;
    for (const d of body.split(";")) {
      const at = d.indexOf(":");
      if (at > 0) out[d.slice(0, at).trim()] = d.slice(at + 1).replace(/\s+/g, " ").trim();
    }
  }
  return out;
}

test("a notice's words are one plain line: no Markdown, no line breaks, cut at a word", async () => {
  const { plain } = await import("../src/notice");
  assert.equal(
    plain("## Plan\n\n- **Fix** the `login` [redirect](https://example.com/a)\n- Ship _it_\n> quoted\n\n---\n1. done"),
    "Plan Fix the login redirect Ship it quoted done",
  );
  assert.equal(plain("keep snake_case_names, a*b and 2 * 3 * 4"), "keep snake_case_names, a*b and 2 * 3 * 4");
  assert.equal(plain("```ts\nconst a = 1;\n```"), "const a = 1;");
  assert.equal(plain("![chart](a.png) shipped<br>today ~~not~~ <https://example.com>"), "chart shipped today not https://example.com");
  assert.equal(plain("a\u200b\tb\r\n\u0007c  "), "a b c");
  assert.equal(plain("- [x] tests pass"), "tests pass");
  assert.equal(plain("word ".repeat(60), 40), "word ".repeat(8).trim() + "\u2026");
  assert.equal(plain("abcdefghij".repeat(5), 12), "abcdefghija\u2026", "one long word is cut where it must be");
  assert.equal(plain("short", 40), "short");
});

test("an OS notification reads its title and note plainly, without the sender its title already names", async () => {
  const { osNotice } = await import("../src/notice");
  assert.deepEqual(osNotice({ title: "Ada", note: "Ada: **The** title\nis in", page: "Pilots", thread: "9" }), {
    title: "Ada", body: "The title is in", page: "Pilots", thread: "9",
  });
  assert.equal(osNotice({ title: "#general", note: "Maya: hi", page: "Thread", thread: "7" }).body, "Maya: hi",
    "a channel's sender is news");
  assert.equal(osNotice({ title: "Needs you", note: "x".repeat(400), page: "Thread", thread: "3" }).body.length, 160);
});

// A stand-in for Electron's Notification: it records what was made, shown, closed and clicked.
class Note {
  static supported = true;
  static made: Note[] = [];
  static isSupported() {
    return Note.supported;
  }
  handlers: Record<string, () => void> = {};
  shown = false;
  closed = false;
  constructor(public options: { title: string; body: string }) {
    Note.made.push(this);
  }
  on(event: string, fn: () => void) {
    this.handlers[event] = fn;
    return this;
  }
  show() {
    this.shown = true;
  }
  close() {
    this.closed = true;
    this.handlers.close?.();
  }
}

test("an OS notification goes only while the window is away, one per thread, and a click opens its thread", () => {
  const { notifier } = createRequire(import.meta.url)("../notices.cjs");
  const at = { focused: true, visible: true, minimized: false, gone: false, missing: false };
  const win = {
    isFocused: () => at.focused,
    isVisible: () => at.visible,
    isMinimized: () => at.minimized,
    isDestroyed: () => at.gone,
  };
  const opened: string[][] = [];
  const notes = notifier({ Notification: Note, window: () => (at.missing ? undefined : win), open: (page: string, thread: string) => opened.push([page, thread]) });
  const ask = { title: "Needs you", body: "Fix login", page: "Thread", thread: "3" };

  assert.equal(notes.show(ask), false, "a window in front already says it in its toaster");
  assert.equal(Note.made.length, 0);
  at.minimized = true;
  assert.equal(notes.show(ask), true, "a minimised window is away even if it held focus");
  at.minimized = false;
  at.focused = false;
  assert.equal(Note.made.length, 1);
  assert.deepEqual(Note.made[0].options, { title: "Needs you", body: "Fix login" });
  assert.ok(Note.made[0].shown);

  // The same thread's next notice replaces its last; another thread's stands beside it.
  assert.equal(notes.show({ ...ask, title: "Claude finished" }), true);
  assert.ok(Note.made[0].closed, "the thread's earlier notification is withdrawn");
  assert.equal(notes.show({ title: "Ada", body: "The title", page: "Pilots", thread: "9" }), true);
  assert.ok(!Note.made[1].closed && !Note.made[2].closed);

  // A click opens what it is about, once; the window comes forward in `open`.
  Note.made[2].handlers.click();
  assert.deepEqual(opened, [["Pilots", "9"]]);
  // A room someone asks to join opens its review.
  assert.equal(notes.show({ title: "Join request", body: "Someone wants to join Studio", page: "Join room", thread: "join:ab12" }), true);
  Note.made.at(-1)!.handlers.click();
  assert.deepEqual(opened.at(-1), ["Join room", "join:ab12"]);

  // Back in front, every notification still out is withdrawn.
  notes.clear();
  assert.ok(Note.made[1].closed);

  // What the renderer sends is checked: a page it may not open, no thread or no title is dropped, and words are
  // single lines within their caps.
  const before = Note.made.length;
  for (const bad of [
    { ...ask, page: "Settings" },
    { ...ask, thread: "" },
    { ...ask, thread: 3 },
    { ...ask, title: "" },
    { ...ask, title: { toString: () => "x" } },
    null,
    "Needs you",
  ])
    assert.equal(notes.show(bad), false, JSON.stringify(bad));
  assert.equal(Note.made.length, before);
  assert.equal(notes.show({ ...ask, title: "t".repeat(200), body: "line one\nline two\u0007" + "b".repeat(400) }), true);
  const capped = Note.made.at(-1)!.options;
  assert.equal(capped.title.length, 64);
  assert.equal(capped.body.length, 160);
  assert.ok(capped.body.startsWith("line one line two b"), capped.body);

  // No notifications on this system, or no window: nothing is raised.
  Note.supported = false;
  assert.equal(notes.show(ask), false);
  Note.supported = true;
  at.gone = true;
  assert.equal(notes.show(ask), false);
  at.gone = false;
  at.missing = true;
  assert.equal(notes.show(ask), false);
});

test("the toaster holds one notice at a time, with a close button, and a glyph only where it means something", async () => {
  const { toaster, looks } = await import("../src/toaster");
  assert.equal(toaster.visibleToasts, 1, "one notice at a time");
  assert.equal(toaster.position, "bottom-left");
  assert.equal(toaster.closeButton, true);
  assert.deepEqual(toaster.swipeDirections, [], "no swipe drags it out of its place and over the page");
  assert.equal(toaster.toastOptions.closeButtonAriaLabel, "Dismiss");
  const names = toaster.toastOptions.classNames as Record<string, string>;
  assert.match(names.closeButton, /\bsq\b/, "the close button is the kit's ghost action, as on the update sheet");
  assert.match(names.closeButton, /\bghost\b/);
  // The action is the notice's own button (toaster.tsx Act), so sonner dresses none: its washed-action classes are
  // checked on the rendered button ("one Undo, in one place").
  assert.equal(names.actionButton, undefined);
  assert.equal(names.description, undefined, "one line: no note under it");
  // Its width is where it sits (theme.css --notice-width), not sonner's 356 px.
  assert.equal((toaster.style as Record<string, string>)["--width"], "var(--notice-width)");
  // One glyph, one meaning: the chat bubble with dots is Needs you alone. Undo is the plain line.
  const { AlertCircle } = await import("../src/icons");
  const needs = renderToStaticMarkup(<AlertCircle />);
  // Undo is the plain line: no glyph of its kind. Its action wears the undo shape where the notice is its glyph.
  assert.equal(looks.undo, undefined);
  assert.equal(renderToStaticMarkup(looks.needsYou), needs);
  assert.notEqual(renderToStaticMarkup(looks.background), needs, "what went wrong does not borrow the Needs you glyph");
});

test("a notice is a one-line pill of the update sheet's glass, violet only for a person needed", () => {
  const sheet = sets(".updateSheet");
  const card = sets(".toast");
  for (const p of ["border-radius", "border", "background", "backdrop-filter", "box-shadow", "font-weight", "letter-spacing"])
    assert.equal(card[p], sheet[p], ".toast " + p + " is the update sheet's");
  assert.equal(card["min-height"], "28px");
  assert.equal(card["font-family"], "var(--sans)");
  const line = sets(".toastTitle");
  assert.equal(line["white-space"], "nowrap");
  assert.equal(line["text-overflow"], "ellipsis");
  // What went wrong is one line too: the bar has room for one, and the whole of it is the line's title.
  assert.deepEqual(sets(".toast.background .toastTitle"), {}, "no kind of notice takes a second line");
  assert.deepEqual(sets(".toast.background"), {});
  assert.equal(sets(".toast.needsYou .toastIcon").color, "var(--plan)");
  assert.equal(sets(".toast.background .toastIcon").color, "var(--bad)");
  // Violet is a person needed alone: no other notice rule names it.
  const notices = [...css.matchAll(/([^{};]*)\{([^{}]*)\}/g)].filter(([, head]) => /toast|sonner/.test(head));
  assert.deepEqual(notices.filter(([, head, body]) => /--plan/.test(body) && !/needsYou/.test(head)).map(([, h]) => h.trim()), []);
  // Tokens only: no raw colour or size outside the kit's few fixed lengths.
  for (const [, head, body] of notices)
    assert.doesNotMatch(body, /#[0-9a-f]{3,8}\b|rgb\(|hsl\(/i, head.trim() + " uses tokens");
  // It comes and goes on the kit's motion: eased out, an exit quicker than its entrance, never over 300 ms.
  const motion = sets("[data-sonner-toast].toast");
  assert.match(motion.transition, /^transform var\(--t-sheet\) var\(--easeout\), opacity var\(--t-sheet\) var\(--easeout\)/);
  assert.equal(sets('[data-sonner-toast].toast[data-removed="true"]')["transition-duration"], "var(--t-menu)");
  assert.doesNotMatch(motion.transition, /ease-in\b|height/);
  // Reduced motion stills every notice, as it does everything else.
  assert.match(css, /@media \(prefers-reduced-motion: reduce\) \{\s*\*,?[^{]*\{[^}]*transition: none !important/);
});

test("a notice stands in for the thread's title in the top bar, never a control, and moves nothing", () => {
  const slot = sets(".noticeSlot");
  assert.equal(slot.position, "relative");
  assert.equal(slot["align-self"], "stretch", "as tall as the bar");
  assert.equal(slot["min-width"], "0");
  assert.equal(sets('.noticeSlot:has([data-sonner-toast]:not([data-removed="true"])) > b').visibility, "hidden",
    "only the title's text steps aside, keeping its place, while a notice shows");
  const dock = sets(".noticeSlot [data-sonner-toaster][data-sonner-theme]");
  assert.equal(dock.position, "absolute");
  assert.equal(dock["--notice-width"], "100cqw", "the dock's width is the notice's");
  assert.equal(dock["container-type"], "inline-size");
  assert.deepEqual([dock.left, dock.right], ["0", "auto"], "it starts where the title does");
  assert.equal(dock.width, "min(360px, 100%)", "no wider than the title's box, at most 360 px");
  assert.equal(dock.bottom, "calc(50% - var(--front-toast-height) / 2)", "level with the bar's middle");
  assert.equal(sets(".noticeSlot [data-sonner-toast]")["-webkit-app-region"], "no-drag", "only the notice leaves the drag region");
  // The sheet's gap under the notice is part of it, so the pointer can cross from the glyph to Undo.
  const bridge = sets(".toastGap");
  assert.deepEqual([bridge.position, bridge.bottom, bridge.height],
    ["absolute", "100%", "calc(var(--space-10) + var(--space-4))"], "as tall as the gap the sheet's top leaves");
  // The gap lies partly in the bar, which drags the window: the gap and the sheet take the pointer instead.
  assert.equal(bridge["-webkit-app-region"], "no-drag");
  assert.equal(sets(".toastFull")["-webkit-app-region"], "no-drag");
  // A narrow bar keeps the title's box: its labelled buttons show their glyphs alone.
  assert.equal(sets("main > header").container, "bar / inline-size");
  assert.match(css, /@container bar \(max-width: 720px\) \{\s*main > header \.tb:has\(> svg, > \.spin\) \{[^}]*font-size: 0;/,
    "the running spinner stays alone too");
  // Every bar button that can show its glyph alone keeps its name as a tooltip.
  const untitled = (text: string) => {
    const found: string[] = [];
    const visit = (n: Node) => {
      if (n.type === "JSXElement" && n.openingElement.name.name === "button") {
        const attrs = n.openingElement.attributes;
        const cls = attrs.find((a: Node) => a.name?.name === "className")?.value?.value ?? "";
        const glyph = n.children.some((c: Node) => c.type === "JSXElement" && /^[A-Z]/.test(c.openingElement.name.name ?? "")
          || c.type === "JSXExpressionContainer" && c.expression.type === "ConditionalExpression"
            && [c.expression.consequent, c.expression.alternate].some((x: Node) => x.type === "JSXElement"));
        if (/(^| )tb( |$)/.test(cls) && glyph && !attrs.some((a: Node) => a.name?.name === "title"))
          found.push(text.slice(n.start, n.start + 60).replace(/\s+/g, " "));
      }
      for (const value of Object.values(n))
        for (const child of Array.isArray(value) ? value : [value])
          if (child && typeof child === "object" && typeof child.type === "string") visit(child);
    };
    visit(parseAst(text, { lang: "tsx" }) as unknown as Node);
    return found;
  };
  const bar = ["main.tsx", "workbench.tsx", "actions.tsx"].map((f) => readFileSync(new URL("../src/" + f, import.meta.url), "utf8"));
  assert.deepEqual(bar.flatMap(untitled), [], "a glyph-led bar button without a title");
  assert.equal(untitled('const a = <button className="tb" onClick={() => go()}><Sliders />Tools</button>;').length, 1, "it finds one");
  assert.equal(untitled('const a = <button className="tb" title="Tools"><Sliders />Tools</button>;').length, 0);
  // No other place: the sidebar, the chat and the composer hold no toaster, and nothing else is hidden for it.
  const places = [...css.matchAll(/([^{};]*)\[data-sonner-toaster\][^{]*\{/g)].map(([, head]) => head.trim());
  assert.deepEqual(places.filter((h) => h && !/^\.noticeSlot$/.test(h) && !/^\}?$/.test(h)), [], "only the slot places it");
  assert.deepEqual([...css.matchAll(/([^{}]*\[data-sonner-toast\][^{}]*)\{[^}]*visibility: hidden/g)].map(([, h]) => h.trim()),
    ['.noticeSlot:has([data-sonner-toast]:not([data-removed="true"])) > b']);
  // A title's box too narrow for the line shows the notice as its glyph, never nothing, and keeps the line read. Only
  // the script decides when (toaster.tsx measure, data-glyph): no width rule here can disagree with it.
  assert.doesNotMatch(css, /@container \(max-width: 1[0-9]{2}px\)/, "no container threshold for the notice");
  assert.equal(sets(".noticeSlot [data-sonner-toast][data-glyph]").width, "min(28px, 100cqw)", "a glyph, 28 px at most");
  assert.equal(sets(".noticeSlot [data-sonner-toast][data-glyph] .toastBody")["clip-path"], "inset(50%)",
    "the line is out of sight, not out of the live region");
  assert.equal(sets(".noticeSlot [data-sonner-toast][data-glyph] .toastClose").display, "none");
  assert.equal(sets(".noticeSlot [data-sonner-toast][data-glyph] button.toastAction").display, undefined, "the action never hides");
  const main = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  assert.equal(main.match(/\{notices\}/g)?.length, 1, "one toaster");
  assert.match(main, /<header>[\s\S]*<div className="grow noticeSlot">\s*<b className="truncate">\s*\{pilot\?\.name[^}]*\}\s*<\/b>\s*\{notices\}\s*<\/div>\s*\{coding && current && \(\s*<button\s+title=\{current\.settled[\s\S]*<\/header>/,
    "in the title's box, with the Settle button outside it");
  assert.doesNotMatch(main, /sideNotices|portal\(notices|&& notices\}/, "nowhere else, and always mounted");
});

test("an error out of its place is the background notice, and the composer's own errors stay under it", () => {
  const main = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  // A newer error raised while this one shows is not cleared when this one closes.
  assert.match(main, /notice\.background\("fail", fail, \(\) => report\(\(cur\) => \(cur === fail \? "" : cur\)\)\);/);
  assert.match(main, /if \(!fail\) return withdraw\("fail"\);/);
  assert.match(main, /\{composerError && <p className="composerAlert" role="alert">\{composerError\}<\/p>\}/);
  // The composer's six: a picture it cannot take and a paste that failed at launch or after, said at once; and local
  // pictures to another computer, a switch it cannot make and a send that failed, said by the send only while the
  // visit that sent is in front and its session is still active. Logout can leave the same visit in front.
  assert.equal([...main.matchAll(/sayInComposer\((?!""|what\))/g)].length, 3);
  assert.match(main, /const say = \(what: string\) => void \(!session\.aborted && place\.current\.visit === visit && sayInComposer\(what\)\);/);
  assert.equal([...main.matchAll(/\bsay\((?!what)/g)].length, 3);
  assert.match(main, /function editDraft\(\) \{[^}]*sayInComposer\(""\);/, "cleared on the next edit");
  const alert = sets('[role="alert"]');
  assert.equal(alert.position, undefined, "an inline error is not pulled out of its place");
  assert.equal(alert.transform, undefined);
  assert.equal(alert.color, "var(--del-text)");
  assert.equal(alert["box-shadow"], undefined);
});

test("what went wrong stays an error's time; a notice with a button long enough to reach it", async () => {
  const base = readFileSync(new URL("../src/message_base.tsx", import.meta.url), "utf8");
  assert.match(base, /background: \(id: string, text: string, gone\?: \(\) => void\) => raise\("background", id, text, errorTime\(text\)/);
  assert.match(base, /undo: [^\n]*actionTime\(text\)/);
  assert.match(base, /needsYou: [^\n]*\n[^\n]*actionTime\(text\)/);
  const { errorTime, toastTime } = await import("../src/message_base");
  assert.equal(errorTime("The engine stopped. Restart the app."), 8000);
  assert.equal(toastTime("Archived"), 2240);
});

test("a window that closes withdraws its OS notifications", () => {
  const main = readFileSync(new URL("../main.cjs", import.meta.url), "utf8");
  assert.match(main, /win\.on\("close", \(\) => \{[^}]*notices\.clear\(\);/);
});

// The window's notices are a closed set: `notice.<kind>("<id>", ...)` from message_base.tsx, each id with its one
// kind. Nothing else reaches sonner: no toast, no notify, no import of it outside the toaster and the notice API.
const ALLOWED: Record<string, string> = {
  "thread-undo": "undo", "import-undo": "undo", "join-request": "needsYou", "needs-you": "needsYou", fail: "background",
  "import-fail": "background",
};
const KINDS = new Set(["undo", "needsYou", "background"]);
const RAW_OK = new Set(["toaster.tsx", "message_base.tsx"]);
type Node = { type: string; start: number; [key: string]: any };
const literal = (n?: Node) => (n?.type === "Literal" && typeof n.value === "string" ? (n.value as string) : undefined);
function scanNotices(files: [string, string][]) {
  const found: Record<string, string> = {}, problems: string[] = [];
  for (const [name, text] of files) {
    const at = (n: Node) => name + ":" + (text.slice(0, n.start).split("\n").length) + " ";
    const raw = !RAW_OK.has(name);
    const visit = (n: Node, parent?: Node) => {
      const callee = n.type === "CallExpression" ? n.callee : undefined;
      if (callee?.type === "MemberExpression" && !callee.computed && callee.object.type === "Identifier" && callee.object.name === "notice") {
        const kind: string = callee.property.name, id = literal(n.arguments[0]);
        if (!KINDS.has(kind)) problems.push(at(n) + "notice." + kind + " is not a kind of notice");
        else if (id === undefined) problems.push(at(n) + "notice." + kind + " names no literal id");
        else if (!(id in ALLOWED)) problems.push(at(n) + 'unknown notice id "' + id + '"');
        else if (ALLOWED[id] !== kind) problems.push(at(n) + '"' + id + '" is a ' + ALLOWED[id] + " notice, not " + kind);
        else found[id] = kind;
      }
      if (raw && n.type === "Identifier" && (n.name === "toast" || n.name === "notify")
        && ((parent?.type === "CallExpression" && parent.callee === n) || (parent?.type === "MemberExpression" && parent.object === n)))
        problems.push(at(n) + "raw " + n.name);
      if (raw && /^(ImportDeclaration|ExportNamedDeclaration|ExportAllDeclaration|ImportExpression|TSImportType)$/.test(n.type)
        && literal(n.source) === "sonner")
        problems.push(at(n) + "sonner import");
      for (const value of Object.values(n))
        for (const child of Array.isArray(value) ? value : [value])
          if (child && typeof child === "object" && typeof child.type === "string") visit(child, n);
    };
    visit(parseAst(text, { lang: name.endsWith(".tsx") ? "tsx" : name.endsWith(".js") ? "js" : "ts" }) as unknown as Node);
  }
  return { found, problems };
}
function sources(dir: URL): [string, string][] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e): [string, string][] =>
    e.isDirectory() ? sources(new URL(e.name + "/", dir))
      : /\.(tsx?|js)$/.test(e.name) ? [[e.name, readFileSync(new URL(e.name, dir), "utf8")]] : []);
}

test("every notice in the window is one of the allowed few, by a literal id of its one kind", () => {
  const { found, problems } = scanNotices(sources(new URL("../src/", import.meta.url)));
  assert.deepEqual(problems, []);
  // A stale id (allowed but no longer raised) fails as surely as an unknown one.
  assert.deepEqual(found, ALLOWED);
});

test("the notice guard catches what it is for, and nothing that only looks like it", () => {
  const planted = scanNotices([["planted.tsx", [
    'notice.undo("planted", "Archived", () => {});',
    'toast.success("Saved");',
    'import { toast } from "sonner";',
    'notice.background(id, "Could not open");',
    'notice.needsYou("fail", "Open", () => {});',
    'notify((t) => t.info("x"));',
    'notice.success("fail", "Done");',
    'const s: typeof import("sonner").toast = x; void import("sonner");',
  ].join("\n")]]).problems;
  for (const want of [/planted\.tsx:1 unknown notice id "planted"/, /:2 raw toast/, /:3 sonner import/, /:4 notice\.background names no literal id/,
    /:5 "fail" is a background notice, not needsYou/, /:6 raw notify/, /:7 notice\.success is not a kind/])
    assert.ok(planted.some((p) => want.test(p)), want + " in " + JSON.stringify(planted));
  assert.equal(planted.filter((p) => /:8 sonner import/.test(p)).length, 2, "a type import and a dynamic one");
  // Negative control: a comment, a name that only starts like one, copy that mentions a toast, and JSX text.
  const quiet = scanNotices([["quiet.tsx", [
    '// toast.success("x") and notice.undo("planted")',
    "/* notify(x) */",
    'noticeboard("x"); notices.show(x); window.nova.notify?.(said);',
    'const copy = "Use toast. here and notify( there, or sonner";',
    "const p = <p>Don't toast.it</p>;",
  ].join("\n")]]);
  assert.deepEqual(quiet, { found: {}, problems: [] });
  // The toaster itself may hold sonner.
  assert.deepEqual(scanNotices([["toaster.tsx", 'import { toast } from "sonner"; toast.dismiss();']]).problems, []);
});

// The bench chunk reads the window as it loads; here it is a bare one, as in ui.test.tsx.
async function loadBench() {
  const g = globalThis as any;
  g.window ??= g;
  g.matchMedia ??= () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
  g.nova ??= { call: async () => null, listen: () => () => {} };
  return import("../src/workbench");
}

test("a thread that stops to ask is news, by the question waiting on it as its row shows", async () => {
  const bench = await loadBench();
  const home = (status: string, asking: boolean) => ({
    projects: [], spaces: [], channels: [], pilots: [],
    pending: asking ? [{ item: { thread_id: 3 } }] : [],
    workbench: { threads: [{ id: "3", title: "Plan the migration", status, last_at_ms: 5 }] },
  }) as any;
  assert.deepEqual(bench.news(home("Working", false), home("Working", true)),
    [{ title: "Needs you", note: "Plan the migration", page: "Thread", thread: "3", kind: "ask" }]);
  assert.deepEqual(bench.news(home("Working", true), home("Working", true)), [], "a question still waiting says it once");
  assert.deepEqual(bench.news(home("Working", false), home("Working", true), "3"), [], "the open thread is in front already");
});

test("asks that land within the notice gap of each other are one notice that counts them", async () => {
  const { gather, askLine } = await loadBench();
  const { noticeGap } = await import("../src/message_base");
  assert.equal(noticeGap, 4000);
  let burst = gather(undefined, "1", 1000);
  assert.equal(askLine(burst, "Plan the migration"), "Needs you: Plan the migration");
  burst = gather(burst, "2", 1000 + noticeGap - 1);
  burst = gather(burst, "2", 1000 + noticeGap);
  assert.equal(askLine(burst, "Fix login"), "2 threads need you", "one thread asking twice counts once");
  burst = gather(burst, "3", 1000 + 3 * noticeGap);
  assert.equal(askLine(burst, "Tidy header"), "Needs you: Tidy header", "after a quiet gap a new burst starts");
});

// The real toaster in a bare window (jsdom): what shows is what sonner draws.
async function inToaster(run: (w: {
  shown: () => (string | null)[]; settle: (ms?: number) => Promise<void>; focus: (on: boolean) => void;
  host: Element; dom: any;
}) => Promise<void>) {
  const { JSDOM, VirtualConsole } = createRequire(import.meta.url)("jsdom");
  // Every error the window would print fails the test: the suite runs clean.
  const errors: string[] = [];
  const virtualConsole = new VirtualConsole();
  virtualConsole.on("jsdomError", (e: Error) => errors.push(String(e.message)));
  virtualConsole.on("error", (...args: unknown[]) => errors.push(args.map(String).join(" ")));
  // React reports what an event handler threw on the console.
  const log = console.error;
  console.error = (...args: unknown[]) => void errors.push(args.map(String).join(" "));
  const dom = new JSDOM("<main></main>", { url: "https://example.test", pretendToBeVisual: true, virtualConsole });
  const g = globalThis as any;
  // The DOM's constructors too, as a browser has them: Sonner's focus handler asks `instanceof HTMLElement`.
  const constructors = ["HTMLElement", "Element", "Node"];
  const saved = { window: g.window, document: g.document, matchMedia: g.matchMedia, requestAnimationFrame: g.requestAnimationFrame,
    cancelAnimationFrame: g.cancelAnimationFrame, ...Object.fromEntries(constructors.map((name) => [name, g[name]])) };
  for (const name of constructors) g[name] = dom.window[name];
  // jsdom lays nothing out: the toaster is as wide as a wide window's title box gives it, so a notice reads as its
  // line. A test that narrows it stubs its own.
  const box = dom.window.HTMLElement.prototype.getBoundingClientRect;
  dom.window.HTMLElement.prototype.getBoundingClientRect = function () {
    return this.matches("[data-sonner-toaster]") ? { ...box.call(this), width: 360 } : box.call(this);
  };
  let focused = true;
  dom.window.document.hasFocus = () => focused;
  g.window = dom.window;
  g.document = dom.window.document;
  g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
  // A busy window can still be waiting for a frame when a timer fires.
  const frames = new Map<number, FrameRequestCallback>();
  let next = 0;
  g.requestAnimationFrame = (fn: FrameRequestCallback) => {
    frames.set(++next, fn);
    return next;
  };
  g.cancelAnimationFrame = (id: number) => frames.delete(id);
  const frame = () => {
    const now = dom.window.performance.now();
    for (const [id, fn] of [...frames]) if (frames.delete(id)) fn(now);
  };
  g.IS_REACT_ACT_ENVIRONMENT = true;
  const { Toasts, loadToasts } = await import("../src/message_base");
  const { createRoot } = await import("react-dom/client");
  const host = dom.window.document.querySelector("main")!;
  const root = createRoot(host);
  await loadToasts();
  await React.act(async () => root.render(<Toasts theme="light" />));
  const settle = (ms = 0) => React.act(async () => {
    // Wait behind the raise, then let Sonner's publication timer run.
    await loadToasts();
    await new Promise<void>((r) => setTimeout(r, ms));
    frame(); // Sonner publishes the dismissal.
    frame(); // Its subscriber marks the old toast for removal.
  });
  // Sonner's store outlives a window: each test starts with none of the last one's notices.
  (await import("sonner")).toast.dismiss();
  await settle();
  try {
    await run({
      host, dom,
      shown: () => [...host.querySelectorAll("[data-sonner-toast]:not([data-removed=true])")].map((t) => t.textContent),
      settle,
      focus: (on) => void (focused = on),
    });
  } finally {
    // Sonner removes a dismissed notice a moment later: let it, while this window is still the one React reaches.
    (await import("sonner")).toast.dismiss();
    await settle();
    for (let i = 0; i < 40 && host.querySelector("[data-sonner-toast]"); i++)
      await settle(50);
    await React.act(() => root.unmount());
    dom.window.close();
    Object.assign(g, saved);
    delete g.IS_REACT_ACT_ENVIRONMENT;
    console.error = log;
  }
  assert.deepEqual(errors, [], "the window logged no errors");
}

test("in a real toaster: one notice at a time, the newest in front", () => inToaster(async ({ shown, settle }) => {
  const { notice } = await import("../src/message_base");
  notice.undo("thread-undo", "Archived", () => {});
  await settle();
  notice.needsYou("needs-you", "Needs you: Plan the migration", () => {});
  await settle();
  assert.deepEqual(shown(), ["Needs you: Plan the migrationOpen"]);
  notice.needsYou("needs-you", "2 threads need you", () => {});
  await settle();
  assert.deepEqual(shown(), ["2 threads need youOpen"], "the same notice again replaces itself");
}));

test("a notice raised just after its last one was dismissed stays", () => inToaster(async ({ shown, settle, host }) => {
  const { notice } = await import("../src/message_base");
  notice.needsYou("needs-you", "Needs you: Fix login", () => {});
  await settle();
  await React.act(async () => (host.querySelector("[data-sonner-toast] button[aria-label=Dismiss]") as HTMLButtonElement).click());
  await settle(50);
  notice.needsYou("needs-you", "Needs you: Tidy header", () => {});
  await settle();
  assert.deepEqual(shown(), ["Needs you: Tidy headerOpen"], "the new request is not taken by the old one's dismissal");
}));

test("away from the window no notice shows, an error included, nor after it comes back", () => inToaster(async ({ shown, settle, focus, dom }) => {
  const { notice } = await import("../src/message_base");
  notice.undo("thread-undo", "Archived", () => {});
  await settle();
  focus(false);
  notice.undo("thread-undo", "Settled", () => {});
  notice.needsYou("needs-you", "Needs you: Fix login", () => {});
  notice.background("fail", "The engine stopped", () => {});
  await settle();
  assert.deepEqual(shown(), ["ArchivedUndo"]);
  focus(true);
  await React.act(async () => void dom.window.dispatchEvent(new dom.window.Event("focus")));
  await settle();
  assert.deepEqual(shown(), ["ArchivedUndo"], "nothing was held for the window's return");
}));

test("a notice withdrawn right after it is raised is never published", () => inToaster(async ({ settle }) => {
  const { notice, withdraw } = await import("../src/message_base");
  const { toast } = await import("sonner");
  const said = (text: string) => toast.getHistory().some((t: any) => t.title?.props?.text === text);
  notice.background("fail", "Stale error", () => {});
  withdraw("fail");
  // A later notice through the same queue: once it is in, the withdrawn one had its turn.
  // Text no earlier test raised, so sonner's history cannot hold it before this one is published.
  notice.undo("thread-undo", "Withdrawal probe", () => {});
  while (!said("Withdrawal probe")) await settle(0);
  assert.ok(!said("Stale error"), "sonner never heard of it");
}));

test("a notice raised in focus but due after the window lost it is never published", () => inToaster(async ({ shown, settle, focus }) => {
  const { notice } = await import("../src/message_base");
  const { toast } = await import("sonner");
  const said = (text: string) => toast.getHistory().some((t: any) => t.title?.props?.text === text);
  // The raise waits for the toaster in turn; focus goes before its turn comes, with no blur event to say so.
  notice.background("fail", "Late focus probe", () => {});
  focus(false);
  await settle();
  assert.deepEqual(shown(), []);
  assert.ok(!said("Late focus probe"), "it was checked again just before it was published");
}));

test("the window losing focus takes the notice in front away", () => inToaster(async ({ shown, settle, focus, dom }) => {
  const { notice } = await import("../src/message_base");
  notice.undo("thread-undo", "Blur probe", () => {});
  await settle();
  assert.deepEqual(shown(), ["Blur probeUndo"]);
  focus(false);
  await React.act(async () => void dom.window.dispatchEvent(new dom.window.Event("blur")));
  await settle();
  assert.deepEqual(shown(), [], "nothing stays up while the person is elsewhere");
}));

test("a line cut short opens its whole text below the bar on focus or hover, and Esc closes it", () => inToaster(async ({ host, settle, dom }) => {
  const { notice } = await import("../src/message_base");
  const { leaveDelay } = await import("../src/toaster");
  // jsdom lays nothing out: the title reads as cut short when it says so.
  let cut = true;
  const proto = dom.window.HTMLElement.prototype;
  Object.defineProperty(proto, "scrollWidth", { configurable: true, get() { return cut && this.classList.contains("toastTitle") ? 400 : 0; } });
  Object.defineProperty(proto, "clientWidth", { configurable: true, get() { return 0; } });
  // A notice with room: its dock is wider than a glyph needs.
  const box = proto.getBoundingClientRect;
  proto.getBoundingClientRect = function () {
    return this.matches("[data-sonner-toaster]") ? { ...box.call(this), width: 300 } : box.call(this);
  };
  const text = "Could not open the page: the preview server on port 4321 refused the connection twice.";
  notice.background("fail", text, () => {});
  await settle();
  const pill = host.querySelector("[data-sonner-toast]") as HTMLElement;
  assert.equal(pill.getAttribute("aria-label"), "Failed: " + text, "focused, it says its kind before its words");
  assert.equal(pill.querySelector(".toastTitle")?.textContent, text, "the live region reads the words alone, whole");
  const full = () => host.querySelector(".toastFull");
  const sheetText = () => host.querySelector(".toastFull > span")?.textContent;
  const fire = (type: string, init: object = {}) =>
    React.act(async () => void pill.dispatchEvent(new dom.window.Event(type, { bubbles: true, ...init })));
  assert.equal(full(), null, "nothing until asked for");
  await fire("focusin");
  assert.equal(sheetText(), text, "focus opens the whole text");
  assert.ok(full()?.parentElement === pill, "the sheet hangs from the notice, not inside its clipped line");
  assert.ok(full()?.querySelector(":scope > .toastGap"), "with the gap under the notice as its own");
  assert.equal(full()?.querySelector("span")?.getAttribute("aria-hidden"), "true", "the live region already reads it whole");
  await React.act(async () => void pill.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
  assert.equal(full(), null, "Esc closes it");
  await fire("mouseenter");
  assert.equal(sheetText(), text, "hover opens it");
  // Esc closes it wherever focus is, here the page's body, and stops listening once it has.
  await React.act(async () => void dom.window.document.body.dispatchEvent(new dom.window.KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
  assert.equal(full(), null, "Esc from anywhere closes a sheet the pointer opened");
  // The pointer leaving closes it a moment later, unless it comes back first (on its way from a glyph to Undo).
  await fire("mouseenter");
  await fire("mouseleave");
  await settle(leaveDelay / 2);
  await fire("mouseenter");
  await settle(leaveDelay);
  assert.equal(sheetText(), text, "it came back in time: still open");
  await fire("mouseleave");
  assert.equal(sheetText(), text, "not at once");
  await settle(leaveDelay + 100);
  assert.equal(full(), null);
  cut = false;
  await fire("mouseenter");
  assert.equal(full(), null, "a line read whole opens nothing");
  assert.equal(pill.querySelector(".toastTitle")?.textContent, text, "the line itself holds the whole text");
}));

test("one Undo, in one place, kept in focus, at every width: the line's below 160 px of room is its glyph", () => inToaster(async ({ host, settle, dom }) => {
  const { notice } = await import("../src/message_base");
  // jsdom lays nothing out: the notice's dock is as wide as the title's box allows, set here; the chat pane ends at 600.
  const proto = dom.window.HTMLElement.prototype;
  const rect = (left: number, width: number) => ({ left, right: left + width, width, top: 10, bottom: 38, height: 28, x: left, y: 10 });
  let dock = 300;
  proto.getBoundingClientRect = function () {
    if (this.matches("[data-sonner-toaster]")) return rect(481, dock);
    if (this.matches("[data-sonner-toast]")) return rect(481, Math.min(dock, 28));
    if (this.matches(".pane.center")) return rect(357, 243);
    return rect(0, 0);
  };
  const pane = dom.window.document.createElement("div");
  pane.className = "pane center";
  host.append(pane);
  let undone = 0;
  notice.undo("thread-undo", "Archived", () => undone++);
  await settle();
  const pill = host.querySelector("[data-sonner-toast]") as HTMLElement;
  const undos = () => [...host.querySelectorAll("[data-sonner-toast] button")].filter((b) => b.getAttribute("aria-label") === "Undo");
  const [undo] = undos() as HTMLButtonElement[];
  assert.equal(undos().length, 1);
  assert.deepEqual([...undo.classList], ["sq", "row", "toastAction"], "an action is the kit's washed row action");
  await React.act(async () => void undo.focus());
  for (const width of [159.5, 160, 300, 159.5, 20, 300]) {
    dock = width;
    await React.act(async () => void dom.window.dispatchEvent(new dom.window.Event("resize")));
    const glyph = width < 160, at = width + " px";
    // Elements compare as booleans: a failing assert would print the whole window.
    assert.ok(undos().length === 1 && undos()[0] === undo, "one Undo, the same one, at " + at);
    assert.ok(dom.window.document.activeElement === undo, "still in focus at " + at);
    assert.equal(pill.hasAttribute("data-glyph"), glyph, "a glyph below 160 px, at " + at);
    assert.equal(undo.textContent, glyph ? "" : "Undo", "its word with room, its shape without, at " + at);
    assert.ok(!undo.closest(".toastFull"), "never in the sheet");
    const sheet = host.querySelector(".toastFull");
    // Held by focus, the glyph's whole line opens in the sheet: words only.
    assert.equal(sheet?.textContent ?? null, glyph ? "Archived" : null, "the sheet at " + at);
    assert.equal(!!sheet?.querySelector("button"), false);
  }
  assert.equal(pill.querySelector(".toastTitle")?.textContent, "Archived", "the live region keeps the whole line");
  await React.act(async () => void undo.click());
  await settle();
  assert.equal(undone, 1);
  assert.equal(host.querySelectorAll("[data-sonner-toast]:not([data-removed=true])").length, 0, "acting on it closes the notice");
}));

test("a glyph widened to fit its line closes its sheet on that resize: the overflow is read after the line is back", () => inToaster(async ({ host, settle, dom }) => {
  const { notice } = await import("../src/message_base");
  const proto = dom.window.HTMLElement.prototype;
  const rect = (left: number, width: number) => ({ left, right: left + width, width, top: 10, bottom: 38, height: 28, x: left, y: 10 });
  let dock = 159.5;
  proto.getBoundingClientRect = function () {
    if (this.matches("[data-sonner-toaster]")) return rect(481, dock);
    if (this.matches(".pane.center")) return rect(357, 600);
    return rect(0, 0);
  };
  // As a browser lays it out: the line is 63 px of words, clipped to 1 px while the notice is its glyph, whole beside
  // its action once it is a line again.
  const glyph = (el: Element) => !!el.closest("[data-sonner-toast]")?.hasAttribute("data-glyph");
  Object.defineProperty(proto, "scrollWidth", { configurable: true, get() { return this.classList.contains("toastTitle") ? 63 : 0; } });
  Object.defineProperty(proto, "clientWidth", { configurable: true, get() { return this.classList.contains("toastTitle") ? (glyph(this) ? 1 : 63) : 0; } });
  notice.undo("thread-undo", "Archived", () => {});
  await settle();
  const undo = host.querySelector("[data-sonner-toast] button[aria-label=Undo]") as HTMLButtonElement;
  await React.act(async () => void undo.focus());
  assert.equal(host.querySelector(".toastFull")?.textContent, "Archived", "a glyph held by focus shows its words");
  dock = 160;
  await React.act(async () => void dom.window.dispatchEvent(new dom.window.Event("resize")));
  assert.equal(host.querySelector("[data-sonner-toast]")?.hasAttribute("data-glyph"), false);
  // Elements compare as booleans: a failing assert would print the whole window.
  assert.equal(!!host.querySelector(".toastFull"), false, "the line reads whole: the sheet closes with no other event");
  assert.ok(dom.window.document.activeElement === undo, "Undo keeps focus");
}));

test("a line that fits beside Undo's shape but not beside its word opens its sheet once the word is back", () => inToaster(async ({ host, settle, dom }) => {
  const { notice } = await import("../src/message_base");
  const proto = dom.window.HTMLElement.prototype;
  const rect = (left: number, width: number) => ({ left, right: left + width, width, top: 10, bottom: 38, height: 28, x: left, y: 10 });
  let dock = 159.5;
  proto.getBoundingClientRect = function () {
    if (this.matches("[data-sonner-toaster]")) return rect(481, dock);
    if (this.matches(".pane.center")) return rect(357, 600);
    return rect(0, 0);
  };
  // As a browser lays it out: 60 px of words, clipped to nothing while the notice is its glyph, with 62 px of room
  // beside Undo's arrow and 40 px beside its word.
  const pill = (el: Element) => el.closest("[data-sonner-toast]");
  const room = (el: Element) => pill(el)?.hasAttribute("data-glyph") ? 1
    : pill(el)?.querySelector("button[aria-label=Undo]")?.textContent === "Undo" ? 40 : 62;
  Object.defineProperty(proto, "scrollWidth", { configurable: true, get() { return this.classList.contains("toastTitle") ? 60 : 0; } });
  Object.defineProperty(proto, "clientWidth", { configurable: true, get() { return this.classList.contains("toastTitle") ? room(this) : 0; } });
  notice.undo("thread-undo", "Archived the long thread", () => {});
  await settle();
  const undo = host.querySelector("[data-sonner-toast] button[aria-label=Undo]") as HTMLButtonElement;
  await React.act(async () => void undo.focus());
  assert.equal(undo.textContent, "", "a glyph wears Undo's shape");
  dock = 160;
  await React.act(async () => void dom.window.dispatchEvent(new dom.window.Event("resize")));
  assert.equal(undo.textContent, "Undo");
  // Read beside the shape the line still fits; beside the word it is cut, so its whole text opens below the bar.
  assert.equal(host.querySelector(".toastFull")?.textContent ?? null, "Archived the long thread");
  assert.ok(dom.window.document.activeElement === undo, "Undo keeps focus");
}));

test("a notice shown again under its id names its new words", () => inToaster(async ({ host, settle }) => {
  const { show } = await import("../src/toaster");
  show("undo", "thread-undo/probe", "Archived", 6000, { label: "Undo", onClick: () => {} });
  await settle();
  show("undo", "thread-undo/probe", "Settled", 6000, { label: "Undo", onClick: () => {} });
  await settle();
  const pill = host.querySelector("[data-sonner-toast]:not([data-removed=true])") as HTMLElement;
  assert.equal(pill.querySelector(".toastTitle")?.textContent, "Settled");
  assert.equal(pill.getAttribute("aria-label"), "Settled", "its name follows its words");
}));
