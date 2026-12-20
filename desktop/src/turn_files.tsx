// What a turn made, opened: a step's picture from the computer that runs the thread (`thread_file`), never from this
// one's disk, and an artifact in the pane. It comes with the Markdown renderer, after the first paint.
import { useContext, useEffect, useState } from "react";
import type { Panel, TurnArtifact } from "./api";
import { artifactGlyph, Host, type ThreadHost } from "./message";
import { ImageGlyph } from "./icons";
import { binaryKind, fileKind } from "./file_kind";

export const HOST_OFFLINE = "Host computer offline";
// This module comes with the Markdown renderer, which loads with no app state: it reaches the bridge when asked, and
// reads a failure's words as `api.ts`'s `reason` does.
const reason = (e: unknown) => String(e).split("Error: ").at(-1)!;
// A picture of a thread, as a data: URL, from where the thread runs: one a step read (`thread_file`) or one the person
// pasted into a prompt (`pasted_picture`). Anything but a picture is refused.
type PictureRpc = "thread_file" | "pasted_picture";
export async function hostPicture(thread: string, path: string, method: PictureRpc = "thread_file"): Promise<{ src?: string; error?: string }> {
  try {
    const r = await window.nova.call(method, { thread, path });
    return /^image\/(?:png|jpeg|gif|webp)$/.test(r.mime) ? { src: "data:" + r.mime + ";base64," + r.data } : { error: "Not a picture" };
  } catch (e) {
    return { error: reason(e) };
  }
}
// [`hostPicture`] for a view, or why it cannot be shown: with that computer off it says so at once, and asks again
// once it is back.
export function useHostPicture(host: ThreadHost | null | undefined, path: string) {
  return usePicture(host?.thread, !!host?.thread && !host?.online, path, "thread_file");
}
function usePicture(thread: string | undefined, offline: boolean, path: string, method: PictureRpc) {
  const [shown, show] = useState<{ src?: string; error?: string }>({});
  useEffect(() => {
    if (!thread || !path || offline) return;
    let live = true;
    show({});
    void hostPicture(thread, path, method).then((r) => live && show(r));
    return () => {
      live = false;
    };
  }, [thread, offline, path, method]);
  return offline ? { error: HOST_OFFLINE } : shown;
}
// A picture the person pasted into a prompt, read from where the thread runs, never from a file of the same path here.
// With that computer off its place says so; one that cannot be read otherwise (gone, or refused) shows nothing.
export function PastedPicture({ thread, path }: { thread: string; path: string }) {
  const host = useContext(Host);
  const { src, error } = usePicture(thread, !!host && !host.online, path, "pasted_picture");
  if (error === HOST_OFFLINE) return <p className="pastedMissing" role="status">{HOST_OFFLINE}</p>;
  return src ? <img className="pastedPicture" src={src} alt="Pasted picture" decoding="async" /> : null;
}
// A page a turn changed, from the Changes list: read from where the thread runs and drawn in the sandboxed Browser as
// an artifact is, its source a click away (`file`). A file the host does not show as a page opens its diff as before;
// with the host off the pane says so. `live`: the thread is still the one shown; a page that comes after the person
// moved on is dropped, never opened over another thread.
export async function openPage(thread: string, name: string, open: (p: Panel) => void, live: () => boolean) {
  const title = name.split("/").at(-1) || name;
  let r;
  try {
    r = await window.nova.call("thread_file", { thread, path: name });
  } catch (e) {
    if (!live()) return;
    return open(reason(e) === HOST_OFFLINE ? { tool: "Preview", name: title, markdown: HOST_OFFLINE } : { tool: "Changes", name });
  }
  if (!live()) return;
  if (r.mime !== "text/html") return open({ tool: "Changes", name });
  const html = new TextDecoder().decode(Uint8Array.from(atob(r.data), (c) => c.charCodeAt(0)));
  open({ tool: "Browser", name: title, html, source: html, file: name });
}
// A picture a step of another computer's thread read. With that computer off its place says so; one that cannot be
// read otherwise shows nothing, as a local one would.
export default function HostPicture({ host, path }: { host: ThreadHost; path: string }) {
  const { src, error } = useHostPicture(host, path);
  if (error === HOST_OFFLINE) return <p className="stepMissing" role="status">{HOST_OFFLINE}</p>;
  return src ? <img className="stepPicture" src={src} alt="" decoding="async" /> : null;
}
// What the harness's `artifact` tool publishes with a view of its own (docs/CORE-API.md "Harness tools").
const PUBLISHED = new Set(["csv", "json", "svg"]);
const namesBlocks = (text?: string) => {
  try {
    return Array.isArray(JSON.parse(text ?? "").blocks);
  } catch {
    return false;
  }
};
// A turn's artifact in the pane, once its content (`content`, read by the caller) is in: a file with a view of its
// own by its type (a picture, a PDF, a film or a sound read from where the thread runs, a drawing, table or notebook
// from the artifact's own text), a page or other drawing in the sandboxed Browser, anything else as a document. When
// it cannot be read the pane says why (Host computer offline).
export async function openArtifact(a: TurnArtifact, content: Promise<string | null>, open: (p: Panel) => void) {
  const name = a.title || a.path;
  const from = a.thread ? { thread: a.thread } : {};
  // A published table, JSON or drawing has no file: its title with its type's suffix names the view to draw it in.
  const suffix = "." + a.language;
  const path = a.path || (PUBLISHED.has(a.language ?? "") ? (name.toLowerCase().endsWith(suffix) ? name : name + suffix) : "");
  const kind = path ? fileKind(path) : null;
  if (kind && binaryKind(kind)) {
    content.catch(() => {});
    return open({ tool: "Preview", name, path, ...from });
  }
  let page;
  try {
    page = (await content) ?? undefined;
  } catch (e) {
    return open({ tool: "Preview", name, markdown: reason(e) });
  }
  // Markdown and a page of blocks (JSON naming its blocks, drawn by blocks.tsx) stay documents.
  if (kind && kind !== "markdown" && !(kind === "json" && namesBlocks(page)))
    return open({ tool: "Preview", name, path, artifactId: a.id, source: page, ...from });
  open(
    a.kind === "html" || a.language === "html" || artifactGlyph(a) === ImageGlyph || a.path.endsWith(".html")
      ? { tool: "Browser", name, html: page, source: page, ...from }
      : { tool: "Preview", name, markdown: page, source: page, ...from },
  );
}
