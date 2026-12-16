import { reason, rpc, type SessionPreview } from "./api";

// A guest's workbench with its host gone says so, and never shows this computer's files in their place.
export function offline(error?: string) {
  if (error === "Host offline")
    return { title: "Host offline", body: "Files, changes, the terminal and the preview come back when the host reconnects." };
  if (error?.includes("shared thread is unavailable")) return { title: "Session ended", body: "The host stopped sharing this thread." };
}

// A guest of a shared coding thread watches the host's terminal in it: its output only, never a keystroke back.
export function watchTerminal(
  thread: string,
  show: (text: string, reset: boolean) => void,
  end: (why: string) => void,
) {
  let live = true;
  let handle = "";
  let cursor = 0;
  let timer: ReturnType<typeof setTimeout>;
  async function poll() {
    try {
      const out = handle
        ? await rpc("session.terminal.read", { thread, handle, cursor })
        : await rpc("session.terminal.open", { thread });
      if (!live) return;
      show(out.data, !!handle && out.reset);
      handle ||= out.handle!;
      cursor = out.cursor;
      if (!out.open) return end("The host's terminal ended");
      timer = setTimeout(poll, 700);
    } catch (e) {
      if (live) end(offline(reason(e))?.title ?? reason(e));
    }
  }
  void poll();
  return () => {
    live = false;
    clearTimeout(timer);
    if (handle) void rpc("session.terminal.close", { thread, handle }).catch(() => {});
  };
}

// The host's shared preview, polled: the guest names no address, the host decides which page it is.
export function watchPreview(thread: string, show: (frame: SessionPreview) => void, fail: (why: string) => void) {
  let live = true;
  let handle = "";
  let timer: ReturnType<typeof setTimeout>;
  async function poll() {
    try {
      const next = handle ? await rpc("session.preview.read", { thread, handle }) : await rpc("session.preview.open", { thread });
      if (!live) return;
      handle = next.handle;
      show(next);
    } catch (e) {
      handle = "";
      if (live) fail(reason(e));
    }
    if (live) timer = setTimeout(poll, 2500);
  }
  void poll();
  return () => {
    live = false;
    clearTimeout(timer);
    if (handle) void rpc("session.preview.close", { thread, handle }).catch(() => {});
  };
}
