const { contextBridge, ipcRenderer } = require("electron");
// Only a real paste in the composer grants a single native image read.
let paste;
// A disconnection is terminal. A renderer still starting up must hear it too.
let disconnected = false;
ipcRenderer.once("offline", () => { disconnected = true; });
window.addEventListener("paste", (event) => {
  if (event.isTrusted && event.target?.matches?.(".composer textarea")) paste = event;
}, true);
window.addEventListener("paste", () => { paste = undefined; });
let badge, homeRead = 0;
async function setBadge(count) {
  if (!Number.isSafeInteger(count) || count < 0) return;
  const next = Math.min(count, 999);
  if (badge === next) return;
  badge = next;
  try {
    await ipcRenderer.invoke("setBadge", next);
  } catch (err) {
    if (badge === next) badge = undefined;
    throw err;
  }
}
// Follow the workbench's home reads in the preload so the badge rides the existing event refresh and ships outside
// the renderer's launch chunk. A late reply must not bring back a count from before an approval was answered.
async function readHome(params) {
  const read = ++homeRead;
  const home = await ipcRenderer.invoke("rpc", "home", params);
  if (read === homeRead) {
    const count = home.pilots.reduce((sum, pilot) => sum + (pilot.last?.unread ?? 0), home.pending.length);
    void setBadge(count).catch(() => {});
  }
  return home;
}
contextBridge.exposeInMainWorld("nova", {
  clipboardImage: () => {
    if (!paste?.eventPhase) return Promise.resolve(null);
    paste = undefined;
    return ipcRenderer.invoke("clipboardImage");
  },
  saveImage: (bytes) => ipcRenderer.invoke("saveImage", bytes),
  roomLink: () => ipcRenderer.invoke("roomLink"),
  connectLink: () => ipcRenderer.invoke("connectLink"),
  connectCheck: (host) => ipcRenderer.invoke("connectCheck", host),
  platform: process.platform,
  call: (method, params = {}) => method === "home" ? readHome(params) : ipcRenderer.invoke("rpc", method, params),
  folder: (project) => ipcRenderer.invoke("folder", project),
  preview: (spec) => ipcRenderer.invoke("preview", spec),
  teachControl: (view, id, mode) => ipcRenderer.invoke("teachControl", view, id, mode),
  previewConsole: (op) => ipcRenderer.invoke("previewConsole", op),
  googleSignin: (client) => ipcRenderer.invoke("googleSignin", client),
  cancelGoogle: () => ipcRenderer.invoke("cancelGoogle"),
  openExternal: (url) => ipcRenderer.invoke("openExternal", url),
  openHtml: (html) => ipcRenderer.invoke("openHtml", html),
  previewDocument: (bytes, name) => ipcRenderer.invoke("previewDocument", bytes, name),
  openFile: (spec) => ipcRenderer.invoke("openFile", spec),
  showFile: (spec) => ipcRenderer.invoke("showFile", spec),
  update: (op, arg) => ipcRenderer.invoke("update", op, arg),
  notify: (notice) => ipcRenderer.invoke("notify", notice),
  setBadge,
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
