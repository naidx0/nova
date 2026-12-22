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
// In a window onto another of the person's computers (computers.cjs): that computer's name.
const computer = process.argv?.find((arg) => arg.startsWith("--nova-computer="))?.slice(16);
// Only a real paste in the composer grants a single native image read.
let paste;
// A disconnection is terminal. A renderer still starting up must hear it too.
let disconnected = false;
ipcRenderer.once("offline", () => { disconnected = true; });
// The link to another computer comes back, so only its last word counts.
let lost;
if (computer) ipcRenderer.on("event", (_, event) => {
  if (event?.topic === "offline") lost = event;
  else if (event?.topic === "online") lost = undefined;
});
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
  computer: computer && decodeURIComponent(computer),
  openComputer: (key) => ipcRenderer.invoke("openComputer", key),
  // A file dropped here is on this computer, which another one cannot read.
  filePath: (file) => computer ? "" : webUtils.getPathForFile(file),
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
  // Each computer's own window updates the app there.
  update: computer ? undefined : (op, arg) => ipcRenderer.invoke("update", op, arg),
  notify: (notice) => ipcRenderer.invoke("notify", notice),
  listen: (fn) => {
    const event = (_, data) => fn(data);
    const offline = () => fn({ topic: "offline" });
    ipcRenderer.on("event", event).on("offline", offline);
    if (disconnected) offline();
    if (lost) fn(lost);
    return () => {
      ipcRenderer.off("event", event).off("offline", offline);
    };
  },
});
