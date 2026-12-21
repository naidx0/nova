const { contextBridge, ipcRenderer, webFrame, webUtils } = require("electron");
// Cmd (macOS) or Ctrl with =, +, - or 0, keypad included, zooms the window. A terminal or editor that already
// handled the key keeps it. Handling the key here also keeps macOS's View menu from zooming a second time.
const zoomStep = { "=": 0.5, "+": 0.5, "-": -0.5, _: -0.5, 0: 0 };
window.addEventListener("keydown", (event) => {
  const mod = process.platform === "darwin" ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  const step = zoomStep[event.key];
  if (!mod || event.altKey || event.isComposing || event.defaultPrevented || step === undefined) return;
  event.preventDefault();
  // Chromium's page zoom runs from 25% to 500%.
  webFrame.setZoomLevel(step ? Math.min(8.5, Math.max(-7.5, webFrame.getZoomLevel() + step)) : 0);
});
// Only a real paste in the composer grants a single native image read.
let paste;
// A disconnection is terminal. A renderer still starting up must hear it too.
let disconnected = false;
ipcRenderer.once("offline", () => { disconnected = true; });
window.addEventListener("paste", (event) => {
  if (event.isTrusted && event.target?.matches?.(".composer textarea")) paste = event;
}, true);
window.addEventListener("paste", () => { paste = undefined; });
contextBridge.exposeInMainWorld("nova", {
  clipboardImage: () => {
    if (!paste?.eventPhase) return Promise.resolve(null);
    paste = undefined;
    return ipcRenderer.invoke("clipboardImage");
  },
  filePath: (file) => webUtils.getPathForFile(file),
  saveImage: (bytes) => ipcRenderer.invoke("saveImage", bytes),
  roomLink: () => ipcRenderer.invoke("roomLink"),
  connectLink: () => ipcRenderer.invoke("connectLink"),
  connectCheck: (host) => ipcRenderer.invoke("connectCheck", host),
  platform: process.platform,
  call: (method, params = {}) => ipcRenderer.invoke("rpc", method, params),
  folder: (project) => ipcRenderer.invoke("folder", project),
  preview: (spec) => ipcRenderer.invoke("preview", spec),
  teachControl: (view, id, mode) => ipcRenderer.invoke("teachControl", view, id, mode),
  previewConsole: (op) => ipcRenderer.invoke("previewConsole", op),
  googleSignin: (client) => ipcRenderer.invoke("googleSignin", client),
  cancelGoogle: () => ipcRenderer.invoke("cancelGoogle"),
  openExternal: (url) => ipcRenderer.invoke("openExternal", url),
  openHtml: (html) => ipcRenderer.invoke("openHtml", html),
  previewDocument: (bytes, name) => ipcRenderer.invoke("previewDocument", bytes, name),
  outputAction: (ref, action, id) => ipcRenderer.invoke("outputAction", ref, action, id),
  openFile: (spec) => ipcRenderer.invoke("openFile", spec),
  showFile: (spec) => ipcRenderer.invoke("showFile", spec),
  update: (op, arg) => ipcRenderer.invoke("update", op, arg),
  notify: (notice) => ipcRenderer.invoke("notify", notice),
  listen: (fn) => {
    const event = (_, data) => fn(data);
    const offline = () => fn({ topic: "offline" });
    ipcRenderer.on("event", event).on("offline", offline);
    if (disconnected) offline();
    return () => {
      ipcRenderer.off("event", event).off("offline", offline);
    };
  },
});
