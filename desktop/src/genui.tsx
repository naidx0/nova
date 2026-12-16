// An inline visual in a reply: the compiled scene drawn in a sandboxed frame, with Preview and Source. Loaded only when
// a reply has a visual. The frame has an opaque origin and scripts only by hash: it cannot reach the app, `window.nova`,
// storage or the network, and it never sees the source, only the scene, Nova's tokens and the two packaged fonts.
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { clampHeight, reasons, type InlineV1 } from "./inline_ui";
import { compile } from "./inline_compile";
import { frameCsp, frameScript } from "./genui_csp";
import { ArtifactActions } from "./artifact_actions";
import frameJs from "./genui-frame.js?raw";
import frameCss from "./genui-frame.css?raw";

// The tokens a visual may read. Values come from the host's own computed style, never from the visual.
export const TOKENS = [
  "--bg", "--bg2", "--s1", "--s2", "--t1", "--t2", "--t3", "--line", "--line2", "--plan", "--planw", "--ok", "--bad",
  "--warn", "--add-text", "--del-text", "--chart-1", "--chart-2", "--chart-3", "--chart-4", "--chart-5", "--chart-6",
  "--sans", "--mono", "--f11", "--f12", "--f13", "--f14", "--r-card", "--r-row", "--r-ctl", "--r-sm", "--pill",
];
export type Theme = { mode: "light" | "dark"; vars: Record<string, string> };
export function snapshot(): Theme {
  const style = getComputedStyle(document.documentElement);
  const vars: Record<string, string> = {};
  for (const k of TOKENS) vars[k] = style.getPropertyValue(k).trim();
  return { mode: document.documentElement.dataset.theme === "dark" ? "dark" : "light", vars };
}

const script = frameScript(frameJs);
let hashed: Promise<string> | undefined;
// The hash the page's policy carries (vite.config.ts computes it from the same bytes at build time).
export const frameHash = () =>
  (hashed ??= crypto.subtle
    .digest("SHA-256", new TextEncoder().encode(script))
    .then((d) => btoa(String.fromCharCode(...new Uint8Array(d)))));
export const frameDoc = (hash: string) =>
  `<!doctype html><html><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${frameCsp(hash)}">` +
  `<style>${frameCss}</style></head><body><div id="root" hidden></div><script>${script}</script></body></html>`;

type Font = { family: string; data: ArrayBuffer };
let fonts: Promise<Font[]> | undefined;
const loadFonts = () => (fonts ??= import("./genui_fonts").then((m) => m.fonts, () => []));

// One observer for every card: a theme flip reaches each frame as tokens, never as a new document.
const listeners = new Set<() => void>();
let watcher: MutationObserver | undefined;
function onTheme(fn: () => void) {
  listeners.add(fn);
  if (!watcher) {
    watcher = new MutationObserver(() => listeners.forEach((l) => l()));
    watcher.observe(document.documentElement, { attributeFilter: ["data-theme"] });
  }
  return () => {
    listeners.delete(fn);
    if (!listeners.size) watcher?.disconnect(), (watcher = undefined);
  };
}

type Frame = "loading" | "ready" | "failed";
export default function GenUi({ data }: { data: InlineV1 }) {
  const result = useMemo(() => compile(data.html), [data.html]);
  const [view, setView] = useState<"preview" | "source">(result.ok ? "preview" : "source");
  const [frame, setFrame] = useState<Frame>("loading");
  const [attempt, retry] = useState(0);
  const host = useRef<HTMLDivElement>(null);
  const card = useRef<HTMLDivElement>(null);
  const scene = result.ok ? result.scene : undefined;
  useEffect(() => {
    if (!scene) return;
    let live = true,
      port: MessagePort | undefined,
      timer = 0,
      write = 0,
      pending = 0,
      applied = -1,
      seq = 0,
      loads = 0;
    const recent: number[] = [];
    const el = document.createElement("iframe");
    const fail = () => {
      if (!live) return;
      live = false;
      port?.close();
      el.remove();
      setFrame("failed");
      setView("source");
    };
    const receive = (m: unknown) => {
      if (!live || !m || typeof m !== "object") return;
      const msg = m as Record<string, unknown>;
      const keys = Object.keys(msg).sort().join(",");
      const now = performance.now();
      recent.push(now);
      while (recent[0] < now - 1000) recent.shift();
      // A frame that floods its port is faulty: it is closed, and the source shows instead.
      if (recent.length > 30) return fail();
      if (msg.v !== 1) return;
      if (msg.op === "failed" && keys === "op,reason,v") return fail();
      if (msg.op !== "size" || keys !== "h,op,seq,v") return;
      if (!Number.isSafeInteger(msg.seq) || (msg.seq as number) <= seq || !Number.isSafeInteger(msg.h)) return;
      seq = msg.seq as number;
      pending = clampHeight(msg.h as number);
      if (write) return;
      write = requestAnimationFrame(() => {
        write = 0;
        if (!live || pending === applied) return;
        const scroller = el.closest(".transcript");
        const pinned = !!scroller && scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 64;
        el.height = String((applied = pending));
        clearTimeout(timer);
        setFrame("ready");
        if (pinned && window.getSelection()?.isCollapsed && document.activeElement !== el)
          scroller!.scrollTop = scroller!.scrollHeight;
      });
    };
    // No first measure in three seconds of being seen means the frame is not drawing: show the source and Retry.
    const deadline = () => {
      timer = window.setTimeout(() => (document.visibilityState === "hidden" ? deadline() : fail()), 3000);
    };
    const load = async () => {
      if (++loads > 1) return fail();
      const font = await loadFonts();
      if (!live || !el.contentWindow) return;
      const channel = new MessageChannel();
      port = channel.port1;
      port.onmessage = (e) => receive(e.data);
      port.onmessageerror = fail;
      // The destination is opaque, so "*"; the message carries nothing private and only this frame gets the port.
      el.contentWindow.postMessage({ v: 1, op: "mount", scene, theme: snapshot(), fonts: font }, "*", [channel.port2]);
      deadline();
    };
    const off = onTheme(() => port?.postMessage({ v: 1, op: "theme", theme: snapshot() }));
    el.setAttribute("sandbox", "allow-scripts");
    el.setAttribute(
      "allow",
      "camera 'none'; microphone 'none'; geolocation 'none'; payment 'none'; fullscreen 'none'; clipboard-read 'none'; clipboard-write 'none'",
    );
    el.referrerPolicy = "no-referrer";
    el.title = data.title;
    el.className = "genuiFrame";
    el.height = String(clampHeight(data.height ?? 160));
    el.addEventListener("load", load);
    void frameHash().then((hash) => {
      if (!live) return;
      el.srcdoc = frameDoc(hash);
      host.current?.append(el);
    }, fail);
    return () => {
      live = false;
      off();
      clearTimeout(timer);
      cancelAnimationFrame(write);
      el.removeEventListener("load", load);
      port?.close();
      el.remove();
    };
  }, [scene, attempt, data.title, data.height]);
  // Source hides the frame and keeps it, so a slider keeps its value through a look at the source.
  useLayoutEffect(() => {
    const f = host.current?.querySelector("iframe");
    if (f) f.inert = view !== "preview";
  }, [view, frame]);
  const reason = !result.ok
    ? `${reasons[result.code]} (line ${result.line})`
    : frame === "failed"
      ? reasons.frame
      : undefined;
  return (
    <div className="genui" ref={card} data-state={result.ok ? frame : "failed"}>
      <div className="genuiHead">
        <span className="genuiTitle truncate">{data.title}</span>
        <div className="genuiToggle" role="group" aria-label="View">
          {(["preview", "source"] as const).map((v) => (
            <button
              key={v}
              type="button"
              aria-pressed={view === v}
              disabled={v === "preview" && (!result.ok || frame === "failed")}
              onClick={() => setView(v)}
            >
              {v === "preview" ? "Preview" : "Source"}
            </button>
          ))}
        </div>
        <ArtifactActions label="Visual actions" copy={data.html} target={card} />
      </div>
      <div className="genuiBody" ref={host} hidden={view !== "preview"} />
      {view === "source" && (
        <>
          {reason && (
            <p className="genuiReason" role="status">
              {reason}
              {frame === "failed" && result.ok && (
                <button
                  type="button"
                  onClick={() => {
                    setFrame("loading");
                    setView("preview");
                    retry((n) => n + 1);
                  }}
                >
                  Retry
                </button>
              )}
            </p>
          )}
          <pre className="genuiSource">{data.html}</pre>
        </>
      )}
    </div>
  );
}
