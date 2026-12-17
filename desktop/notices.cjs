// OS notifications for what moved while the window was away (workbench.tsx tell). Never while the window is in front,
// where its toaster already says it; one per thread, its next replacing it; every one still out withdrawn when the
// window comes back; a click brings the window forward on what it is about. The renderer's words are checked here:
// only a page the window can open, and single lines within their caps.
const pages = new Set(["Thread", "Pilots"]);
const line = (value, max) =>
  typeof value === "string" ? value.replace(/[\u0000-\u001f\u007f\s]+/g, " ").trim().slice(0, max) : "";

function notifier({ Notification, window, open }) {
  // Held until clicked, replaced or withdrawn, never dropped on "close": on Windows a toast that times out fires
  // "close" and moves to the Action Center, where its click needs this reference and only close() removes it.
  const live = new Map();
  const away = (win) => !win.isFocused() || !win.isVisible() || win.isMinimized();
  return {
    show(spec) {
      const win = window();
      const title = line(spec?.title, 64);
      const body = line(spec?.body, 160);
      const thread = line(spec?.thread, 128);
      const page = spec?.page;
      if (!win || win.isDestroyed() || !away(win)) return false;
      if (!title || !thread || !pages.has(page) || !Notification.isSupported()) return false;
      live.get(thread)?.close();
      live.delete(thread);
      const note = new Notification({ title, body });
      live.set(thread, note);
      note.on("click", () => {
        if (live.get(thread) === note) live.delete(thread);
        open(page, thread);
      });
      note.show();
      return true;
    },
    clear() {
      const out = [...live.values()];
      live.clear();
      for (const note of out) note.close();
    },
  };
}

module.exports = { notifier };
