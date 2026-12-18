// The toaster, loaded after the first paint with sonner (message_base.tsx loadToasts), so none of it weighs on the
// launch. It holds one notice at a time: a one-line pill that stands in for the thread's title in the top bar, so it
// covers no control and moves nothing. Each is the update sheet's glass (theme.css .toast).
// Only message_base.tsx `notice` reaches it.
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import { Toaster, toast, type ToasterProps } from "sonner";
import { AlertCircle, X, glyph } from "./icons";

export { Toaster };
// Phosphor Regular x-circle: the brand book's xc (Failed). The chat bubble with dots (AlertCircle) means Needs you
// alone, and only a needs-you notice wears it.
const XCircle = glyph(
  "M165.66,101.66,139.31,128l26.35,26.34a8,8,0,0,1-11.32,11.32L128,139.31l-26.34,26.35a8,8,0,0,1-11.32-11.32L116.69,128,90.34,101.66a8,8,0,0,1,11.32-11.32L128,116.69l26.34-26.35a8,8,0,0,1,11.32,11.32ZM232,128A104,104,0,1,1,128,24,104.11,104.11,0,0,1,232,128Zm-16,0a88,88,0,1,0-88,88A88.1,88.1,0,0,0,216,128Z",
);
// Phosphor Regular arrow-u-up-left: Undo's glyph, worn only where the notice is its glyph alone (theme.css).
const UndoArrow = glyph(
  "M232,144a64.07,64.07,0,0,1-64,64H80a8,8,0,0,1,0-16h88a48,48,0,0,0,0-96H51.31l34.35,34.34a8,8,0,0,1-11.32,11.32l-48-48a8,8,0,0,1,0-11.32l48-48A8,8,0,0,1,85.66,45.66L51.31,80H168A64.07,64.07,0,0,1,232,144Z",
);
export type Kind = "undo" | "needsYou" | "background";
// What each kind wears: Undo is the plain line (its glyph shows only with no room for the line); a person needed, the
// Needs you glyph in violet; what went wrong out of sight, the Failed glyph.
export const looks = { undo: <UndoArrow />, needsYou: <AlertCircle />, background: <XCircle /> } as const;
export const toaster = {
  position: "bottom-left",
  visibleToasts: 1,
  // No swipe: it would drag the notice out of its place in the bar and over the page.
  swipeDirections: [] as NonNullable<ToasterProps["swipeDirections"]>,
  // The width is the dock's (theme.css --notice-width), set where the toaster sits.
  style: { "--width": "var(--notice-width)" } as React.CSSProperties,
  closeButton: true,
  icons: { close: <X /> },
  toastOptions: {
    unstyled: true,
    closeButtonAriaLabel: "Dismiss",
    classNames: {
      toast: "toast", content: "toastBody", title: "toastTitle", icon: "toastIcon",
      actionButton: "sq row toastAction", closeButton: "sq ghost toastClose",
    },
  },
} as const;
// Show one notice as `key`, after clearing every other: one at a time.
export function show(kind: Kind, key: string, text: string, duration: number, action?: Action,
  gone?: () => void) {
  for (const t of toast.getToasts()) if (t.id !== key) toast.dismiss(t.id);
  toast(<Line text={text} id={key} kind={kind} action={action} />, { id: key, className: kind, icon: looks[kind], duration, action, onDismiss: gone, onAutoClose: gone });
}
export const hide = (key: string) => toast.dismiss(key);
export const hideAll = () => void toast.dismiss();
type Action = { label: string; onClick: () => void };
// The word a focused notice says before its own (BRAND.md glyphs): what went wrong is Failed. Undo's and a person
// needed's words already say what they are.
const said = { undo: "", needsYou: "", background: "Failed" } as const;
// The notice's line, which the live region reads whole. Cut short, or shown as its glyph alone where the title's box
// has no room, its whole text opens in a sheet below the bar while the notice has focus (Tab), the pointer or a click;
// as a glyph the sheet also holds its action. The sheet reaches no further than the chat pane, measured again as the
// window changes, and Esc closes it wherever focus is, giving focus back to the notice if the sheet held it.
function Line({ text, id, kind, action }: { text: string; id: string; kind: Kind; action?: Action }) {
  const at = useRef<HTMLSpanElement>(null);
  const [pill, find] = useState<HTMLElement | null>(null);
  const [sheet, show] = useState<{ room?: number; glyph: boolean } | null>(null);
  // Focus handed back by Esc does not open the sheet again.
  const hush = useRef(false);
  useEffect(() => {
    const el = at.current?.closest<HTMLElement>("[data-sonner-toast]");
    if (!el) return;
    find(el);
    el.setAttribute("aria-label", said[kind] ? said[kind] + ": " + text : text);
    let closing = 0;
    const on = () => {
      window.clearTimeout(closing);
      if (hush.current) return;
      const now = measure(el);
      if (now) show(now);
    };
    // The pointer leaving closes it a moment later, unless it comes back to the notice or its sheet on the way (from a
    // glyph it crosses the bar to Undo) or the notice holds focus: a click or Tab opened it to be used.
    const away = () => {
      window.clearTimeout(closing);
      closing = window.setTimeout(() => !el.contains(document.activeElement) && show(null), leaveDelay);
    };
    const left = (e: Event) => !el.contains((e as FocusEvent).relatedTarget as Node | null) && show(null);
    const events: [string, (e: Event) => void][] = [["mouseenter", on], ["mouseleave", away], ["focusin", on], ["focusout", left], ["click", on]];
    for (const [name, fn] of events) el.addEventListener(name, fn);
    return () => {
      window.clearTimeout(closing);
      for (const [name, fn] of events) el.removeEventListener(name, fn);
    };
  }, []);
  // The notice may change form as the window does: glyph mode, the sheet and where the action is come from one
  // measure, so the action is in one place at every width. Held by focus or the pointer, the sheet opens again on the
  // way back into glyph mode, so Undo stays in reach.
  useEffect(() => {
    if (!pill) return;
    const again = () => show((now) => (now || pill.contains(document.activeElement) || pill.matches(":hover") ? measure(pill) : null));
    const pane = document.querySelector(".pane.center");
    const watch = typeof ResizeObserver === "undefined" ? undefined : new ResizeObserver(again);
    if (pane) watch?.observe(pane);
    watch?.observe(pill);
    window.addEventListener("resize", again);
    return () => {
      window.removeEventListener("resize", again);
      watch?.disconnect();
    };
  }, [pill]);
  const open = !!sheet;
  useEffect(() => {
    if (!open || !pill) return;
    const key = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      show(null);
      if (pill.contains(document.activeElement) && document.activeElement !== pill) {
        hush.current = true;
        pill.focus();
        hush.current = false;
      }
    };
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [open, pill]);
  return (
    <span ref={at} title={text}>
      {text}
      {pill && sheet && createPortal(
        <div className="toastFull" style={sheet.room === undefined ? undefined : ({ "--sheet-room": sheet.room + "px" } as CSSProperties)}>
          <i className="toastGap" />
          <span aria-hidden="true">{text}</span>
          {sheet.glyph && action && (
            <button className="sq row toastAction" onClick={() => { action.onClick(); toast.dismiss(id); }}>{action.label}</button>
          )}
        </div>,
        pill,
      )}
    </span>
  );
}
// How long the sheet waits after the pointer leaves before it closes.
export const leaveDelay = 400;
// What the sheet is now: open while the notice is its glyph alone (no room for its line in the title's box, so its
// action moves into the sheet) or its line is cut short; null while the line reads whole. `room` runs from where the
// notice starts to the chat pane's right edge: as far as the sheet may reach.
function measure(pill: HTMLElement) {
  const at = pill.getBoundingClientRect();
  const glyph = at.width < 160;
  const line = pill.querySelector(".toastTitle");
  if (!glyph && !(line && line.scrollWidth > line.clientWidth)) return null;
  const pane = document.querySelector(".pane.center")?.getBoundingClientRect();
  return { room: pane && Math.round(pane.right - at.left), glyph };
}
