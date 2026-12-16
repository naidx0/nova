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

  function finish() {
    const previous = recording;
    recording = undefined;
    previous?.done?.();
  }
  ipc.on("teach.ready", (event) => {
    if (fromPage(event) && !recording.done) send("teach.state", recording.id);
  });
  ipc.on("teach.step", (event, id, step) => {
    if (fromPage(event) && id === recording.id && recording.remaining-- > 0)
      emit({ topic: "teach.step", id, step });
  });
  ipc.on("teach.stopped", (event, id) => {
    if (fromPage(event) && id === recording.id && recording.done) finish();
  });
  return {
    attach(contents, view) {
      page = { contents, view };
      contents.on("did-navigate-in-page", (_, _url, mainFrame) => {
        if (page?.contents === contents && mainFrame && ownsPage() && !recording.done)
          send("teach.navigate");
      });
    },
    detach(contents) {
      if (page?.contents !== contents) return;
      page = undefined;
      if (recording?.done) finish();
    },
    control(view, id, mode) {
      if (typeof view !== "string" || !view || view.length > 128 ||
        typeof id !== "string" || id.length !== 36 || /[^a-f0-9-]/.test(id) ||
        !["start", "stop", "cancel"].includes(mode)) throw Error("Invalid Teach session");
      if (mode === "start") {
        if (recording || (page && page.view !== view)) throw Error("The Browser is busy");
        recording = { view, id, remaining: 2000 };
        if (ownsPage()) send("teach.state", id);
      } else if (recording?.view === view && recording.id === id) {
        if (mode === "stop" && recording.stopping) return recording.stopping;
        if (mode === "stop" && ownsPage() && send("teach.stop", id)) {
          recording.stopping = new Promise((resolve) => {
            const timer = setTimeout(() => {
              if (recording?.id === id) finish();
            }, 500);
            recording.done = () => { clearTimeout(timer); resolve(); };
          });
          return recording.stopping;
        }
        if (ownsPage()) send("teach.state", null);
        finish();
      }
    },
  };
}

module.exports = { teachCapture };
