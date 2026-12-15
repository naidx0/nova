const { contextBridge, ipcRenderer } = require("electron");
contextBridge.exposeInMainWorld("nova", {
  platform: process.platform,
  call: (method, params = {}) => ipcRenderer.invoke("rpc", method, params),
  folder: (project) => ipcRenderer.invoke("folder", project),
  preview: (spec) => ipcRenderer.invoke("preview", spec),
  previewConsole: (op) => ipcRenderer.invoke("previewConsole", op),
  googleSignin: (client) => ipcRenderer.invoke("googleSignin", client),
  cancelGoogle: () => ipcRenderer.invoke("cancelGoogle"),
  openExternal: (url) => ipcRenderer.invoke("openExternal", url),
  update: (op, arg) => ipcRenderer.invoke("update", op, arg),
  listen: (fn) => {
    const event = (_, data) => fn(data);
    const offline = () => fn({ topic: "offline" });
    ipcRenderer.on("event", event).on("offline", offline);
    return () => {
      ipcRenderer.off("event", event).off("offline", offline);
    };
  },
});
