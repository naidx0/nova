// The page of the specimen in a window of Electron: electron.exe <this folder> <log> --title <title>
const { app, BrowserWindow, ipcMain } = require("electron");
const { appendFileSync } = require("node:fs");
const path = require("node:path");

const [log, , title] = process.argv.slice(process.argv.indexOf(__dirname) + 1);
// Nothing of it stays, and it never meets the data of another program.
app.setPath("userData", path.join(path.dirname(log), "data"));
ipcMain.on("log", (_, words) => appendFileSync(log, `${process.hrtime.bigint()} ${words}\n`));
app.on("window-all-closed", () => app.quit());
app.whenReady().then(() => {
  const preload = path.join(__dirname, "preload.js");
  const window = new BrowserWindow({ width: 700, height: 600, title, webPreferences: { preload, contextIsolation: false } });
  window.on("page-title-updated", (event) => event.preventDefault());
  window.loadFile(path.join(__dirname, "../../../examples/specimen/page.html"));
});
