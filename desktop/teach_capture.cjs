const STOP_TIMEOUT_MS = 3000;

// Only Nova's renderer can opt in, and only that Browser view's isolated top-frame preload can submit steps.
function teachCapture(ipc, emit) {
  let page, recording;
  const send = (topic, ...args) => {
    if (!page || page.contents.isDestroyed()) return false;
    const frame = page.contents.mainFrame;
    if (!frame || !/^https?:\/\//.test(frame.url)) return false;
    frame.send(topic, ...args);
    return true;
  };
  const ownsPage = () => recording && page?.view === recording.view;
  const fromPage = (event) => ownsPage() && event.sender === page.contents &&
    event.senderFrame === page.contents.mainFrame && /^https?:\/\//.test(event.senderFrame?.url ?? "");

  function finish(stopped = false) {
    const { id, stopTimer } = recording;
    recording = undefined;
    clearTimeout(stopTimer);
    // Use the same event stream as the steps so the panel consumes them before closing the session.
    if (stopped) emit({ topic: "teach.stopped", id });
  }
  ipc.on("teach.ready", (event) => {
    if (!fromPage(event)) return;
    send("teach.state", recording.id);
    if (recording.stopTimer) send("teach.stop", recording.id);
  });
  ipc.on("teach.step", (event, id, step) => {
    if (fromPage(event) && id === recording.id && recording.remaining-- > 0)
      emit({ topic: "teach.step", id, step });
  });
  ipc.on("teach.stopped", (event, id) => {
    if (fromPage(event) && id === recording.id && recording.stopTimer) finish(true);
  });
  return {
    attach(contents, view) {
      page = { contents, view };
      contents.on("did-navigate-in-page", (_, _url, mainFrame) => {
        if (page?.contents === contents && mainFrame && ownsPage() && !recording.stopTimer)
          send("teach.navigate");
      });
    },
    detach(contents) {
      if (page?.contents !== contents) return;
      page = undefined;
      if (recording?.stopTimer) finish(true);
    },
    control(view, id, mode) {
      if (typeof view !== "string" || !view || view.length > 128 ||
        typeof id !== "string" || id.length !== 36 || /[^a-f0-9-]/.test(id) ||
        !["start", "stop", "cancel"].includes(mode)) throw Error("Invalid Teach session");
      if (mode === "start") {
        if (recording || (page && page.view !== view)) throw Error("The Browser is busy");
        recording = { view, id, remaining: 2000 };
        if (ownsPage()) send("teach.state", id);
      } else if (recording?.view !== view || recording.id !== id) {
        if (mode === "stop") throw Error("Teach is no longer recording");
      } else if (mode === "stop") {
        if (recording.stopTimer) return;
        if (ownsPage() && send("teach.stop", id)) {
          recording.stopTimer = setTimeout(() => finish(true), STOP_TIMEOUT_MS);
        } else finish(true);
      } else {
        if (ownsPage()) send("teach.state", null);
        finish();
      }
    },
  };
}

module.exports = { teachCapture };
