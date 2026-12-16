// What a turn made, opened: a step's picture from the computer that runs the thread (`thread_file`), never from this
// one's disk, and an artifact in the pane. It comes with the Markdown renderer, after the first paint.
import { useEffect, useState } from "react";
import type { Panel, TurnArtifact } from "./api";
import { artifactGlyph, type ThreadHost } from "./message";
import { ImageGlyph } from "./icons";

export const HOST_OFFLINE = "Host computer offline";
// This module comes with the Markdown renderer, which loads with no app state: it reaches the bridge when asked, and
// reads a failure's words as `api.ts`'s `reason` does.
const reason = (e: unknown) => String(e).split("Error: ").at(-1)!;
// A picture of a thread another computer runs, as a data: URL; anything but a picture is refused.
export async function hostPicture(thread: string, path: string): Promise<{ src?: string; error?: string }> {
  try {
    const r = await window.nova.call("thread_file", { thread, path });
    return /^image\/(?:png|jpeg|gif|webp)$/.test(r.mime) ? { src: "data:" + r.mime + ";base64," + r.data } : { error: "Not a picture" };
  } catch (e) {
    return { error: reason(e) };
  }
}
// [`hostPicture`] for a view, or why it cannot be shown: with that computer off it says so at once, and asks again
// once it is back.
export function useHostPicture(host: ThreadHost | null | undefined, path: string) {
  const [shown, show] = useState<{ src?: string; error?: string }>({});
  const thread = host?.thread;
  const offline = !!thread && !host?.online;
  useEffect(() => {
    if (!thread || !path || offline) return;
    let live = true;
    show({});
    void hostPicture(thread, path).then((r) => live && show(r));
    return () => {
      live = false;
    };
  }, [thread, offline, path]);
  return offline ? { error: HOST_OFFLINE } : shown;
}
// A picture a step of another computer's thread read. With that computer off its place says so; one that cannot be
// read otherwise shows nothing, as a local one would.
export default function HostPicture({ host, path }: { host: ThreadHost; path: string }) {
  const { src, error } = useHostPicture(host, path);
  if (error === HOST_OFFLINE) return <p className="stepMissing" role="status">{HOST_OFFLINE}</p>;
  return src ? <img className="stepPicture" src={src} alt="" decoding="async" /> : null;
}
// A turn's artifact in the pane, once its content (`content`, read by the caller) is in: a page or drawing in the
// sandboxed Browser, anything else as a document. When it cannot be read the pane says why (Host computer offline).
export async function openArtifact(a: TurnArtifact, content: Promise<string | null>, open: (p: Panel) => void) {
  const name = a.title || a.path;
  const from = a.thread ? { thread: a.thread } : {};
  let page;
  try {
    page = (await content) ?? undefined;
  } catch (e) {
    return open({ tool: "Preview", name, markdown: reason(e) });
  }
  open(
    a.kind === "html" || a.language === "html" || artifactGlyph(a) === ImageGlyph || a.path.endsWith(".html")
      ? { tool: "Browser", name, html: page, source: page, ...from }
      : { tool: "Preview", name, markdown: page, source: page, ...from },
  );
}
