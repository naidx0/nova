// What the window draws and reads at launch, before the transcript's renderers (message.tsx) load: the contexts
// they read, the notices, the offline banner over a thread and two small formatters. message.tsx says them again.
import type { Data } from "./api";
import { createContext, useEffect, useState } from "react";
// The window's notices (toaster.tsx), and the only way to them: Undo after Settle, Archive or an import, a thread or a
// room that needs the person, and what went wrong out of their sight. One at a time, one line, in place of the
// thread's title in the top bar. The toaster loads after the first paint; a notice raised before it is up waits for
// it, so none is lost.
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
// Asks within this gap of each other read as one notice (workbench.tsx gather).
export const noticeGap = 4000;
// Every show and every withdrawal waits for the toaster in turn.
const whenUp = (fn: () => void) => void Promise.all([loadToasts(), mounted]).then(fn);
// Away from the window no notice shows, an error included: what must not be missed is state on its own screen.
const away = () => typeof document === "undefined" || !document.hasFocus();
let made = 0;
// The raise of each notice not yet published, and the sonner id each one shows as. Every show has its own sonner id,
// so a new one is never taken by the last one's dismissal; a newer raise or a withdrawal before publishing cancels it.
const waiting = new Map<string, number>();
const showing = new Map<string, string>();
type Kind = import("./toaster").Kind;
function raise(kind: Kind, id: string, text: string, duration: number, action?: { label: string; onClick: () => void }, gone?: () => void) {
  if (away()) return;
  const n = ++made;
  waiting.set(id, n);
  whenUp(() => {
    if (waiting.get(id) !== n) return;
    waiting.delete(id);
    // Focus may have gone while it waited its turn.
    if (away()) return;
    const key = id + "/" + n;
    showing.set(id, key);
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
// The notice `id` no longer holds: it leaves, or is never published if it has not been yet.
export function withdraw(id: string) {
  waiting.delete(id);
  whenUp(() => {
    const key = showing.get(id);
    if (key) sonner!.hide(key);
  });
}
export function Toasts({ theme }: { theme: "light" | "dark" }) {
  const [ready, set] = useState(!!sonner);
  useEffect(() => {
    if (!ready) void loadToasts().then(() => set(true));
    else up();
  }, [ready]);
  // The window losing focus takes every notice away, and any still waiting its turn.
  useEffect(() => {
    const gone = () => {
      waiting.clear();
      sonner?.hideAll();
    };
    window.addEventListener("blur", gone);
    return () => window.removeEventListener("blur", gone);
  }, []);
  if (!sonner) return null;
  return <sonner.Toaster theme={theme} {...sonner.toaster} />;
}
// A web link in a reply opens in the app's Browser tool: the window itself never navigates.
export const Follow = createContext<(url: string) => void>(() => {});
// The open project's files, so inline code or a link in a message that names one of them opens it in Files. `root`:
// the thread's folder on this computer, which an absolute link inside it names a file of.
export type ProjectFileList = { list: string[]; root?: string; open: (path: string, line?: number) => void };
export const ProjectFiles = createContext<ProjectFileList | null>(null);
// Inline and expanded previews read file bytes outside the query store.
export const FileRefresh = createContext(0);
// The open thread when another computer runs it: what its turns made comes from there (`thread_file`), never from a
// file of the same name on this computer. `online`: that computer is linked now.
export type ThreadHost = { thread: string; online: boolean; folder?: string; owner?: string };
export const Host = createContext<ThreadHost | null | undefined>(null);
// At the top of a thread another computer runs while that computer cannot be reached: who it is, when it was last
// seen, what still works here, and a way forward. Nothing here implies a live link.
export function OfflineBanner({ host, name, seen, check, computers }: {
  host?: ThreadHost | null; name?: string; seen?: string; check: () => Promise<void>; computers: () => void;
}) {
  const [retrying, setRetrying] = useState(false);
  if (!host || host.online) return null;
  async function retry() {
    setRetrying(true);
    try {
      await check();
    } finally {
      setRetrying(false);
    }
  }
  return (
    <div className="hostOffline" role="status">
      <b>{(name || "The other computer") + " is offline"}</b>
      <span>{(seen ? "Last seen " + seen + ". " : "") + "You can read this thread. Keep your draft and press Send when " +
        (name || "it") + " is online."}</span>
      <div className="hostOfflineActions">
        <button type="button" className="sq row" disabled={retrying} onClick={retry}>
          {retrying ? "Retrying…" : "Retry connection"}
        </button>
        <button type="button" className="sq row" onClick={computers}>Open Computers</button>
      </div>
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

// What a reply is in its turn, as its agent declared it: Codex's `agentMessage.phase`, or Claude's response shape
// (words before a tool call are narration, the response that ends the turn is the answer). Anything else is undeclared.
export type Phase = "commentary" | "partial_answer" | "final_answer";
export const phaseOf = (value: unknown): Phase | undefined =>
  value === "commentary" || value === "partial_answer" || value === "final_answer" ? value : undefined;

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
