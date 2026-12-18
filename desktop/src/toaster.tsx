// The toaster, loaded after the first paint with sonner (message_base.tsx loadToasts), so none of it weighs on the
// launch. It holds one notice at a time: a one-line pill that stands in for the thread's title in the top bar, so it
// covers no control and moves nothing. Each is the update sheet's glass (theme.css .toast).
// Only message_base.tsx `notice` reaches it.
import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore, type CSSProperties } from "react";
import { createPortal } from "react-dom";
import { Toaster, toast, type ToasterProps } from "sonner";
import { AlertCircle, X, glyph } from "./icons";

export { Toaster };
// Phosphor Regular x-circle: the brand book's xc (Failed). The chat bubble with dots (AlertCircle) means Needs you
// alone, and only a needs-you notice wears it.
const XCircle = glyph(
  "M165.66,101.66,139.31,128l26.35,26.34a8,8,0,0,1-11.32,11.32L128,139.31l-26.34,26.35a8,8,0,0,1-11.32-11.32L116.69,128,90.34,101.66a8,8,0,0,1,11.32-11.32L128,116.69l26.34-26.35a8,8,0,0,1,11.32,11.32ZM232,128A104,104,0,1,1,128,24,104.11,104.11,0,0,1,232,128Zm-16,0a88,88,0,1,0-88,88A88.1,88.1,0,0,0,216,128Z",
);
// Phosphor Regular arrow-u-up-left: Undo's shape, worn by its action where the notice is its glyph alone (Act).
const UndoArrow = glyph(
  "M232,144a64.07,64.07,0,0,1-64,64H80a8,8,0,0,1,0-16h88a48,48,0,0,0,0-96H51.31l34.35,34.34a8,8,0,0,1-11.32,11.32l-48-48a8,8,0,0,1,0-11.32l48-48A8,8,0,0,1,85.66,45.66L51.31,80H168A64.07,64.07,0,0,1,232,144Z",
);
export type Kind = "undo" | "needsYou" | "background";
// What each kind wears: Undo is the plain line; a person needed, the Needs you glyph in violet; what went wrong out of
// sight, the Failed glyph.
export const looks = { undo: undefined, needsYou: <AlertCircle />, background: <XCircle /> } as const;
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
      closeButton: "sq ghost toastClose",
    },
  },
} as const;
// Show one notice as `key`, after clearing every other: one at a time.
export function show(kind: Kind, key: string, text: string, duration: number, action?: Action,
  gone?: () => void) {
  for (const t of toast.getToasts()) if (t.id !== key) toast.dismiss(t.id);
  const at = view();
  toast(<Line text={text} kind={kind} at={at} />, {
    id: key, className: kind, icon: looks[kind], duration, onDismiss: gone, onAutoClose: gone,
    action: action && <Act kind={kind} action={action} id={key} at={at} />,
  });
}
export const hide = (key: string) => toast.dismiss(key);
export const hideAll = () => void toast.dismiss();
type Action = { label: string; onClick: () => void };
// Whether a notice is its glyph alone: one measure (Line) that its action reads, so the two never disagree.
type View = { get: () => boolean; set: (glyph: boolean) => void; subscribe: (fn: () => void) => () => void };
function view(): View {
  let glyph = false;
  const subs = new Set<() => void>();
  return {
    get: () => glyph,
    set: (now) => {
      if (now === glyph) return;
      glyph = now;
      for (const fn of subs) fn();
    },
    subscribe: (fn) => (subs.add(fn), () => void subs.delete(fn)),
  };
}
// The shape an action wears where the notice is its glyph alone: Undo's arrow, or Needs you's bubble.
const marks: Record<Kind, React.ReactNode> = { undo: <UndoArrow />, needsYou: <AlertCircle />, background: <XCircle /> };
// The notice's one action, right after its line: the same button at every width, never moved or hidden. With room it
// says its word; as a glyph it wears its shape, its word its name and tooltip.
function Act({ kind, action, id, at }: { kind: Kind; action: Action; id: string; at: View }) {
  const glyph = useSyncExternalStore(at.subscribe, at.get);
  return (
    <button className="sq row toastAction" aria-label={action.label} title={glyph ? action.label : undefined}
      onClick={() => { action.onClick(); toast.dismiss(id); }}>
      {glyph ? marks[kind] : action.label}
    </button>
  );
}
// The word a focused notice says before its own (BRAND.md glyphs): what went wrong is Failed. Undo's and a person
// needed's words already say what they are.
const said = { undo: "", needsYou: "", background: "Failed" } as const;
// The notice's line, which the live region reads whole. Cut short, or shown as its glyph alone where the title's box
// has no room, its whole text opens in a sheet below the bar while the notice holds focus or the pointer, or after a
// click. The sheet holds words only, and reaches no further than the chat pane; both are measured again as the window
// changes. Esc closes it wherever focus is.
function Line({ text, kind, at }: { text: string; kind: Kind; at: View }) {
  const ref = useRef<HTMLSpanElement>(null);
  const [pill, find] = useState<HTMLElement | null>(null);
  const [sheet, show] = useState<{ room?: number } | null>(null);
  // Held by focus, the pointer or a click; Esc lets go.
  const held = useRef(false);
  const check = useRef<() => void>(undefined);
  const glyph = useSyncExternalStore(at.subscribe, at.get);
  useLayoutEffect(() => find(ref.current?.closest<HTMLElement>("[data-sonner-toast]") ?? null), []);
  // Its name follows its words, shown again under the same id too.
  useEffect(() => pill?.setAttribute("aria-label", said[kind] ? said[kind] + ": " + text : text), [pill, text, kind]);
  useLayoutEffect(() => {
    if (!pill) return;
    let closing = 0;
    // Whether the line is cut, read only once the notice's form (glyph or line) is in place, never before it changes:
    // a glyph's line is clipped to nothing.
    const fits = () => {
      const now = measure(pill);
      show(held.current && (pill.hasAttribute("data-glyph") || now.cut) ? { room: now.room } : null);
    };
    check.current = fits;
    const again = () => {
      const now = (pill.parentElement ?? pill).getBoundingClientRect().width < 160;
      pill.toggleAttribute("data-glyph", now);
      at.set(now);
      fits();
    };
    const hold = () => {
      window.clearTimeout(closing);
      held.current = true;
      again();
    };
    const free = () => {
      held.current = false;
      again();
    };
    // The pointer leaving closes it a moment later, unless it comes back to the notice or its sheet, or the notice
    // holds focus.
    const away = () => {
      window.clearTimeout(closing);
      closing = window.setTimeout(() => !pill.contains(document.activeElement) && free(), leaveDelay);
    };
    const left = (e: Event) => !pill.contains((e as FocusEvent).relatedTarget as Node | null) && free();
    const key = (e: KeyboardEvent) => e.key === "Escape" && held.current && free();
    const events: [string, (e: Event) => void][] = [["mouseenter", hold], ["mouseleave", away], ["focusin", hold], ["focusout", left], ["click", hold]];
    for (const [name, fn] of events) pill.addEventListener(name, fn);
    document.addEventListener("keydown", key);
    window.addEventListener("resize", again);
    const watch = typeof ResizeObserver === "undefined" ? undefined : new ResizeObserver(again);
    const pane = document.querySelector(".pane.center");
    if (pane) watch?.observe(pane);
    if (pill.parentElement) watch?.observe(pill.parentElement);
    again();
    return () => {
      window.clearTimeout(closing);
      for (const [name, fn] of events) pill.removeEventListener(name, fn);
      document.removeEventListener("keydown", key);
      window.removeEventListener("resize", again);
      watch?.disconnect();
      check.current = undefined;
    };
  }, [pill, at]);
  // The action takes its new form (word or shape) in the same commit: read the line again beside it.
  useLayoutEffect(() => check.current?.(), [glyph]);
  return (
    <span ref={ref} title={text}>
      {text}
      {pill && sheet && createPortal(
        <div className="toastFull" style={sheet.room === undefined ? undefined : ({ "--sheet-room": sheet.room + "px" } as CSSProperties)}>
          <i className="toastGap" />
          <span aria-hidden="true">{text}</span>
        </div>,
        pill,
      )}
    </span>
  );
}
// How long the sheet waits after the pointer leaves before it closes.
export const leaveDelay = 400;
// The notice is a glyph where its dock (the toaster, as wide as the title's box allows) is under 160 px (Line again).
// Its line is cut where, beside its action, it ends in an ellipsis. `room` runs from where the notice starts to the
// chat pane's right edge: as far as the sheet may reach.
function measure(pill: HTMLElement) {
  const line = pill.querySelector(".toastTitle");
  const cut = !!line && line.scrollWidth > line.clientWidth;
  const pane = document.querySelector(".pane.center")?.getBoundingClientRect();
  return { cut, room: pane && Math.round(pane.right - pill.getBoundingClientRect().left) };
}
