const { ipcRenderer } = require("electron");
window.chrome = { webview: { postMessage: (words) => ipcRenderer.send("log", words) } };
