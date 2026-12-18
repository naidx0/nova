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
