// Notices: the toaster's cards, which wear the update sheet's glass, and the OS notifications the window raises for
// what moved while the person was away (notice.ts, notices.cjs).
import React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readdirSync, readFileSync } from "node:fs";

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

test("the toaster gives every notice a close button and an icon for its kind", async () => {
  const { toaster } = await import("../src/toaster");
  assert.equal(toaster.closeButton, true);
  assert.equal(toaster.toastOptions.closeButtonAriaLabel, "Dismiss");
  for (const kind of ["success", "info", "warning", "error", "loading", "close"] as const)
    assert.ok(toaster.icons[kind], kind + " has an icon");
  const names = toaster.toastOptions.classNames;
  assert.match(names.closeButton, /\bsq\b/, "the close button is the kit's ghost action, as on the update sheet");
  assert.match(names.closeButton, /\bghost\b/);
  assert.match(names.actionButton, /\bsq\b/, "an action is a washed action");
  assert.match(names.actionButton, /\brow\b/);
  // One glyph, one meaning: the chat bubble with dots is Needs you alone, so an error, a limit and a plain notice
  // each wear their own.
  const { AlertCircle } = await import("../src/icons");
  const needs = renderToStaticMarkup(<AlertCircle />);
  const drawn = (["success", "info", "warning", "error"] as const).map((k) => renderToStaticMarkup(toaster.icons[k]));
  assert.ok(drawn.every((d) => d !== needs), "no kind borrows the Needs you glyph");
  assert.equal(new Set(drawn).size, 4, "each kind has its own glyph");
  // Sonner writes its own 356 px width inline on the stack; the card is BRAND.md's 360 px.
  assert.equal((toaster.style as Record<string, string>)["--width"], "360px");
});

test("a notice wears the update sheet's glass, its title the sheet's eyebrow over its note", () => {
  const sheet = sets(".updateSheet");
  const card = sets(".toast");
  for (const p of ["border-radius", "border", "background", "backdrop-filter", "box-shadow", "font-weight", "letter-spacing"])
    assert.equal(card[p], sheet[p], ".toast " + p + " is the update sheet's");
  const eyebrow = sets(".toastBody:has(.toastNote) .toastTitle");
  const sheetEyebrow = sets(".updateJump small");
  for (const p of ["font", "letter-spacing", "text-transform", "color"])
    assert.equal(eyebrow[p], sheetEyebrow[p], "the eyebrow's " + p + " is the update sheet's");
  assert.equal(sets(".toastNote").color, "var(--t1)", "the note is the headline");
  // Sonner's stylesheet lands after the app's: the card names its own face, and its dark grey for a description
  // (0,3,0) is outranked so the note stays --t1.
  assert.equal(card["font-family"], "var(--sans)");
  assert.equal(sets("[data-sonner-toaster][data-sonner-theme] [data-sonner-toast] .toastNote").color, "var(--t1)");
  // It comes and goes on the kit's motion: eased out, an exit quicker than its entrance, never over 300 ms.
  const motion = sets("[data-sonner-toast].toast");
  assert.match(motion.transition, /^transform var\(--t-sheet\) var\(--easeout\), opacity var\(--t-sheet\) var\(--easeout\)/);
  assert.equal(sets('[data-sonner-toast].toast[data-removed="true"]')["transition-duration"], "var(--t-menu)");
  assert.doesNotMatch(motion.transition, /ease-in\b|height/);
  // Reduced motion stills every notice, as it does everything else.
  assert.match(css, /@media \(prefers-reduced-motion: reduce\) \{\s*\*,?[^{]*\{[^}]*transition: none !important/);
});

test("an error raised in the window is the toaster's error notice, and an inline error stays where it is written", () => {
  const main = readFileSync(new URL("../src/main.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(main, /<div role="alert">/, "no bare floating pill");
  assert.match(main, /toast\.error\("Error", \{\s*id: "fail",\s*description: fail,/);
  const alert = sets('[role="alert"]');
  assert.equal(alert.position, undefined, "an inline error is not pulled out of its place");
  assert.equal(alert.transform, undefined);
  assert.equal(alert.color, "var(--del-text)");
  assert.equal(alert["box-shadow"], undefined);
});

// The error notices in the window's sources whose call names no errorTime(...).
const unheld = (text: string) =>
  [...text.matchAll(/toast\.error\(/g)]
    .map((m) => text.slice(m.index, text.indexOf("}))", m.index!)))
    .filter((call) => !call.includes("errorTime("));

test("an error notice stays an error's time, and closing it clears only the error it showed", () => {
  const dir = new URL("../src/", import.meta.url);
  const read = (f: string) => readFileSync(new URL(f, dir), "utf8");
  const files = readdirSync(dir).filter((f) => /\.tsx?$/.test(f));
  const errors = files.flatMap((f) => [...read(f).matchAll(/toast\.error\(/g)].map(() => f));
  assert.ok(errors.length >= 2, "the scan found the error notices: " + errors);
  assert.deepEqual(files.flatMap((f) => unheld(read(f)).map((c) => f + ": " + c.slice(0, 60))), []);
  // Negative control: an error notice on a notice's time is caught.
  assert.equal(unheld('notify((toast) => toast.error("Oops", { description: why }));').length, 1);
  // News that failed is an error too.
  assert.match(read("workbench.tsx"), /duration: \(type === "error" \? errorTime : toastTime\)\(said\.title, said\.body\),/);
  // A newer error raised while this one shows is not cleared when this one closes.
  const main = read("main.tsx");
  assert.match(main, /onDismiss: \(\) => report\(\(cur\) => \(cur === fail \? "" : cur\)\),/);
  assert.match(main, /onAutoClose: \(\) => report\(\(cur\) => \(cur === fail \? "" : cur\)\),/);
});

test("a window that closes withdraws its OS notifications", () => {
  const main = readFileSync(new URL("../main.cjs", import.meta.url), "utf8");
  assert.match(main, /win\.on\("close", \(\) => \{[^}]*notices\.clear\(\);/);
});
