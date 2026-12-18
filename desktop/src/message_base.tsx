// What the window draws and reads at launch, before the transcript's renderers (message.tsx) load: the contexts
// they read, the notices, the offline banner over a thread and two small formatters. message.tsx says them again.
import type { Data } from "./api";
import { createContext, useEffect, useState } from "react";
// The window's notices (toaster.tsx), and the only way to them: Undo after Settle or Archive, a thread or a room that
// needs the person, and what went wrong out of their sight. One at a time, one line, where it covers no work. The
// toaster loads after the first paint; a notice raised before it is up waits for it, so none is lost.
let sonner: typeof import("./toaster") | undefined;
let up = () => {};
const mounted = new Promise<void>((resolve) => (up = resolve));
export const loadToasts = () => import("./toaster").then((m) => (sonner = m));
// How long a notice stays: two seconds and a quarter-second a word, at most fifteen.
export const toastTime = (...text: (string | undefined)[]) =>
  Math.min(15000, 2000 + 240 * text.join(" ").trim().split(/\s+/).filter(Boolean).length);
// An error stays twice as long, and at least eight seconds.
export const errorTime = (...text: (string | undefined)[]) => Math.max(8000, 2 * toastTime(...text));
// A notice with a button stays long enough to reach it.
const actionTime = (text: string) => Math.max(6000, toastTime(text));
// The same notice raised again within this gap of the last is one notice, changed in place: a burst reads once.
export const noticeGap = 4000;
const last = new Map<string, { at: number; key: string }>();
let made = 0;
// Every show and every withdrawal waits for the toaster in turn, so a notice withdrawn after it was raised never shows.
const whenUp = (fn: () => void) => void Promise.all([loadToasts(), mounted]).then(fn);
// What went wrong while the window was away waits for it to come back; the rest is news only in the moment.
let held: { id: string; raise: () => void } | undefined;
const away = () => typeof document === "undefined" || !document.hasFocus();
const back = () => {
  const h = held;
  held = undefined;
  h?.raise();
};
type Kind = import("./toaster").Kind;
function raise(kind: Kind, id: string, text: string, duration: number, action?: { label: string; onClick: () => void }, gone?: () => void) {
  if (away()) {
    if (kind !== "background") return;
    held = { id, raise: () => raise(kind, id, text, duration, action, gone) };
    window.addEventListener("focus", back, { once: true });
    return;
  }
  whenUp(() => {
    const now = Date.now(), was = last.get(id);
    const key = was && now - was.at < noticeGap && sonner!.live(was.key) ? was.key : id + "/" + ++made;
    last.set(id, { at: now, key });
    sonner!.show(kind, key, text, duration, action, gone);
  });
}
export const notice = {
  undo: (id: string, text: string, undo: () => void) => raise("undo", id, text, actionTime(text), { label: "Undo", onClick: undo }),
  needsYou: (id: string, text: string, open: () => void) =>
    raise("needsYou", id, text, actionTime(text), { label: "Open", onClick: open }),
  // `gone`: it closed, by its time or the person.
  background: (id: string, text: string, gone?: () => void) => raise("background", id, text, errorTime(text), undefined, gone),
};
// The notice `id` no longer holds: it leaves, or never comes if it was waiting for the window.
export function withdraw(id: string) {
  if (held?.id === id) held = undefined;
  whenUp(() => {
    const was = last.get(id);
    if (was) sonner!.hide(was.key);
  });
}
export function Toasts({ theme }: { theme: "light" | "dark" }) {
  const [ready, set] = useState(!!sonner);
  useEffect(() => {
    if (!ready) void loadToasts().then(() => set(true));
    else up();
  }, [ready]);
  if (!sonner) return null;
  return <sonner.Toaster theme={theme} {...sonner.toaster} />;
}
// A web link in a reply opens in the app's Browser tool: the window itself never navigates.
export const Follow = createContext<(url: string) => void>(() => {});
// The open project's files, so inline code or a link in a message that names one of them opens it in Files. `root`:
// the thread's folder on this computer, which an absolute link inside it names a file of.
export type ProjectFileList = { list: string[]; root?: string; open: (path: string, line?: number) => void };
export const ProjectFiles = createContext<ProjectFileList | null>(null);
// The open thread when another computer runs it: what its turns made comes from there (`thread_file`), never from a
// file of the same name on this computer. `online`: that computer is linked now.
export type ThreadHost = { thread: string; online: boolean };
export const Host = createContext<ThreadHost | null | undefined>(null);
// At the top of a thread another computer runs while that computer cannot be reached: what it shows may be behind.
export function OfflineBanner({ host }: { host?: ThreadHost | null }) {
  if (!host || host.online) return null;
  return (
    <div className="hostOffline" role="status">
      <b>Host computer offline</b>
      <span>This thread runs on another computer. It shows here again once that computer is back.</span>
    </div>
  );
}
export const duration = (n: number) =>
  n >= 3600
    ? Math.floor(n / 3600) + "h " + Math.floor((n % 3600) / 60) + "m"
    : n >= 60
      ? Math.floor(n / 60) + "m " + (n % 60) + "s"
      : n + "s";
// The events a turn's live reply ends on. A stopped turn ends on its `exit` alone: it sends no `done`.
export const endsStream = (event?: Record<string, any>) =>
  ["done", "error", "exit"].includes(event?.type ?? "");

// Cache plain messages too, but notice a replaced body. Both entries expire with the snapshot.
const bodies = new WeakMap<Data, Data | null>();
const sources = new WeakMap<Data, string>();
export function parsedBody(row: Data) {
  const { body } = row;
  if (typeof body !== "string") return null;
  if (sources.get(row) === body) return bodies.get(row)!;
  let value: Data | null = null;
  try {
    const event = JSON.parse(body);
    if (event && typeof event === "object") value = event;
  } catch { /* Older messages are plain text. */ }
  sources.set(row, body);
  bodies.set(row, value);
  return value;
}

// Only agent events are encoded. A user's example can itself be valid JSON.
export function storedText(row: Record<string, any>) {
  if (row.role === "user") return row.body;
  const event = parsedBody(row);
  if (event?.type === "text" && typeof event.delta === "string")
    return event.delta;
  if (event?.type === "thinking") return event.text;
  if (event?.type === "step")
    return [event.label, event.target, event.detail]
      .filter(Boolean)
      .join("  ");
  if (event?.type === "error")
    return event.message || event.error || row.body;
  if (["done", "session", "usage", "result"].includes(event?.type)) return "";
  return row.body;
}
