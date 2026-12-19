// Back and Forward across Nova's screens and threads, as a browser's: a bounded list of places and where in it the
// window stands. Going somewhere new from the middle drops the places ahead.
export type Place = { page: string; thread?: string };
export type History = { stack: Place[]; at: number };
export const LIMIT = 50;

export const start = (place: Place): History => ({ stack: [place], at: 0 });
export const here = (h: History) => h.stack[h.at];
const same = (a: Place, b: Place) => a.page === b.page && (a.thread ?? "") === (b.thread ?? "");
export function visit(h: History, place: Place): History {
  if (same(here(h), place)) return h;
  const stack = [...h.stack.slice(0, h.at + 1), place].slice(-LIMIT);
  return { stack, at: stack.length - 1 };
}
export const canBack = (h: History) => h.at > 0;
export const canForward = (h: History) => h.at < h.stack.length - 1;
export function step(h: History, by: -1 | 1): History {
  const at = h.at + by;
  return at < 0 || at >= h.stack.length ? h : { ...h, at };
}

type Keys = { key: string; metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean };
// Cmd+[ and Cmd+] on a Mac (Cmd+Left and Alt+Left move the caret there); Alt+Left and Alt+Right elsewhere.
export function navKey(e: Keys, mac: boolean): -1 | 0 | 1 {
  if (e.shiftKey) return 0;
  const way = (back: string[], forward: string[]) =>
    back.includes(e.key) ? -1 : forward.includes(e.key) ? 1 : 0;
  if (mac) return e.metaKey && !e.ctrlKey && !e.altKey ? way(["["], ["]"]) : 0;
  return e.altKey && !e.ctrlKey && !e.metaKey ? way(["ArrowLeft"], ["ArrowRight"]) : 0;
}
// A mouse's side buttons.
export const navButton = (button: number): -1 | 0 | 1 => (button === 3 ? -1 : button === 4 ? 1 : 0);
// Windows reports a side button twice, as a mouse event and as an app command: the second within `ms` is the same press.
export function navGate(ms: number) {
  let last = { by: 0, at: -Infinity };
  return (by: -1 | 0 | 1, now: number) => {
    if (!by || (by === last.by && now - last.at < ms)) return false;
    last = { by, at: now };
    return true;
  };
}

// The transcript and other page scrollers allow a horizontal swipe. Nested scrollers and
// horizontally pannable content own it even at their edges.
function ownsSwipe(target: Element) {
  if (target.closest("input, textarea, select, [contenteditable]:not([contenteditable=false]), [role=textbox], " +
      ".composer, .terminalHost, .xterm, .cm-editor, iframe, webview")) return true;
  if (target.ownerDocument.querySelector(
    ".menu, .mask, dialog[open], [role=dialog], [role=alertdialog], [role=menu], [role=listbox], [cmdk-dialog]"
  )) return true;
  for (let el: Element | null = target; el; el = el.parentElement) {
    const wide = el.scrollWidth > el.clientWidth;
    const tall = el.scrollHeight > el.clientHeight && !el.matches(".scroll:not(.scroll .scroll)");
    if (!wide && !tall) continue;
    const style = el.ownerDocument.defaultView!.getComputedStyle(el);
    if ((wide && /auto|scroll/.test(style.overflowX || style.overflow)) ||
        (tall && /auto|scroll/.test(style.overflowY || style.overflow))) return true;
  }
  return false;
}

// Chromium has no wheel end event. Keep extending the quiet period through momentum,
// including after a native swipe or a gesture that began inside another control.
export function swipeGate() {
  const quietMs = 250, thresholdPx = 80;
  let last = -Infinity, distance = 0, consumed = false;
  return (now: number, input: WheelEvent | -1 | 1, target: Element | null): -1 | 0 | 1 => {
    if (now - last > quietMs) {
      distance = 0;
      consumed = false;
    }
    last = now;
    if (consumed) return 0;
    consumed = true;
    if (typeof input === "number") return target && !ownsSwipe(target) ? input : 0;
    const { deltaX, deltaY } = input;
    if (input.defaultPrevented || input.ctrlKey || input.shiftKey || input.altKey || input.metaKey ||
        input.deltaMode !== 0 || Math.abs(deltaX) <= 2 * Math.abs(deltaY) || !target || ownsSwipe(target)) return 0;
    distance = distance * deltaX < 0 ? deltaX : distance + deltaX;
    consumed = Math.abs(distance) >= thresholdPx;
    return consumed ? (distance < 0 ? -1 : 1) : 0;
  };
}
