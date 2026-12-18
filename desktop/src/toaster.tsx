// The toaster, loaded after the first paint with sonner (message_base.tsx loadToasts), so none of it weighs on the
// launch. It holds one notice at a time: a one-line pill that stands in for the thread's title in the top bar, so it
// covers no control and moves nothing. Each is the update sheet's glass (theme.css .toast).
// Only message_base.tsx `notice` reaches it.
import { useEffect, useRef, useState } from "react";
import { Toaster, toast, type ToasterProps } from "sonner";
import { AlertCircle, X, glyph } from "./icons";

export { Toaster };
// Phosphor Regular x-circle: the brand book's xc (Failed). The chat bubble with dots (AlertCircle) means Needs you
// alone, and only a needs-you notice wears it.
const XCircle = glyph(
  "M165.66,101.66,139.31,128l26.35,26.34a8,8,0,0,1-11.32,11.32L128,139.31l-26.34,26.35a8,8,0,0,1-11.32-11.32L116.69,128,90.34,101.66a8,8,0,0,1,11.32-11.32L128,116.69l26.34-26.35a8,8,0,0,1,11.32,11.32ZM232,128A104,104,0,1,1,128,24,104.11,104.11,0,0,1,232,128Zm-16,0a88,88,0,1,0-88,88A88.1,88.1,0,0,0,216,128Z",
);
export type Kind = "undo" | "needsYou" | "background";
// What each kind wears: Undo is the plain line; a person needed, the Needs you glyph in violet; what went wrong out
// of sight, the Failed glyph.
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
      actionButton: "sq row toastAction", closeButton: "sq ghost toastClose",
    },
  },
} as const;
// Show one notice as `key`, after clearing every other: one at a time.
export function show(kind: Kind, key: string, text: string, duration: number, action?: { label: string; onClick: () => void },
  gone?: () => void) {
  for (const t of toast.getToasts()) if (t.id !== key) toast.dismiss(t.id);
  toast(<Line text={text} />, { id: key, className: kind, icon: looks[kind], duration, action, onDismiss: gone, onAutoClose: gone });
}
export const hide = (key: string) => toast.dismiss(key);
export const hideAll = () => void toast.dismiss();
// The notice's line. Cut short, its whole text opens below the bar while the notice has focus (Tab) or the pointer,
// and Esc closes it. The live region reads the line, which holds the whole text, so the copy below is hidden from it.
function Line({ text }: { text: string }) {
  const at = useRef<HTMLSpanElement>(null);
  const [open, show] = useState(false);
  useEffect(() => {
    const pill = at.current?.closest("[data-sonner-toast]");
    if (!pill) return;
    const line = pill.querySelector(".toastTitle");
    const on = () => show(!!line && line.scrollWidth > line.clientWidth);
    const off = () => show(false);
    const left = (e: Event) => !pill.contains((e as FocusEvent).relatedTarget as Node | null) && off();
    const key = (e: Event) => (e as KeyboardEvent).key === "Escape" && off();
    const events: [string, (e: Event) => void][] = [["mouseenter", on], ["mouseleave", off], ["focusin", on], ["focusout", left], ["keydown", key]];
    for (const [name, fn] of events) pill.addEventListener(name, fn);
    return () => { for (const [name, fn] of events) pill.removeEventListener(name, fn); };
  }, []);
  return (
    <span ref={at} title={text}>
      {text}
      {open && <span className="toastFull" aria-hidden="true">{text}</span>}
    </span>
  );
}
