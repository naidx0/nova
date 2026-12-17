import assert from "node:assert/strict";
import { EventEmitter } from "node:events";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const desktop = new URL("../", import.meta.url);
const require = createRequire(new URL("main.cjs", desktop));
// product-copy: begin
const bridgeName = "nova";
// product-copy: end

function load(file: string, platform: string, modules: Record<string, unknown>) {
  runInNewContext(readFileSync(new URL(file, desktop), "utf8"), {
    Buffer,
    console,
    AbortSignal,
    __dirname: fileURLToPath(desktop),
    process: { platform, execPath: "/electron", argv: [], env: { NOVA_DISABLE_UPDATE_CHECK: "1" } },
    require: (name: string) => name in modules ? modules[name] : require(name),
    window: { addEventListener() {} },
  }, { filename: file });
}

async function nativeBadge(platform: string, delay: boolean | "fail" | "early" = false) {
  let ready!: () => void;
  let shown = false;
  const calls: unknown[] = [];
  const quit = new EventEmitter();
  const handlers = new Map<string, (...args: any[]) => any>();
  const frame = { url: new URL("dist/index.html", desktop).href };
  let loading = delay === "early";
  const contents = Object.assign(new EventEmitter(), {
    mainFrame: frame, setWindowOpenHandler() {}, isLoadingMainFrame: () => loading,
    send(topic: string) { if (!loading) calls.push(topic); },
  });
  const win = Object.assign(new EventEmitter(), {
    webContents: contents,
    async loadURL() {
      if (loading) {
        await new Promise<void>((resolve) => setImmediate(resolve));
        loading = false;
        contents.emit("did-finish-load");
      }
    },
    isDestroyed: () => false,
    show() { shown = true; },
    setOverlayIcon: (icon: unknown, description: string) => calls.push([icon ? "overlay" : null, description]),
  });
  const app = Object.assign(quit, {
    isPackaged: true,
    getPath: () => "/profile",
    setAsDefaultProtocolClient() {},
    setAppUserModelId() {},
    requestSingleInstanceLock: () => true,
    whenReady: async () => {},
    quit() {
      if (delay === "fail" || delay === "early") calls.push("quit");
      else throw new Error("mock host could not start");
    },
    dock: { setBadge: (label: string) => calls.push(label) },
    setBadgeCount: (count: number) => calls.push(count),
  });
  class Socket extends EventEmitter {
    constructor() {
      super();
      ready = () => { this.emit("open"); };
      if (!delay) queueMicrotask(ready);
    }
    terminate() {}
  }
  load("main.cjs", platform, {
    electron: {
      app,
      BrowserWindow: function () { return win; },
      ipcMain: { on() {}, handle: (name: string, handler: (...args: any[]) => any) => handlers.set(name, handler) },
      Menu: { setApplicationMenu() {} },
      nativeImage: { createFromBitmap: (pixels: Buffer) => pixels },
      systemPreferences: { getAccentColor: () => "6e56cfff" },
      session: { defaultSession: Object.assign(new EventEmitter(), {
        setPermissionRequestHandler() {},
        setPermissionCheckHandler() {},
      }) },
    },
    "node:child_process": { spawn: () => Object.assign(new EventEmitter(), {
      stdin: Object.assign(new EventEmitter(), { write() {}, end() {} }),
    }) },
    "node:readline": { createInterface: () => {
      const lines = new EventEmitter();
      if (delay === "fail") ready = () => lines.emit("line", "invalid");
      else queueMicrotask(() => lines.emit("line", delay === "early" ? "invalid" : "8080"));
      return lines;
    } },
    ws: Socket,
    "./updater.cjs": { poll() {} },
  });
  await new Promise<void>((resolve) => setImmediate(resolve));
  if (delay === "early") {
    await new Promise<void>((resolve) => setImmediate(resolve));
    assert.ok(shown);
  } else if (delay) {
    try { assert.ok(shown, "the window shows while the engine handshake is blocked"); }
    finally { ready(); }
    await new Promise<void>((resolve) => setImmediate(resolve));
  }
  const handle = handlers.get("setBadge");
  assert.ok(handle, "the main window registers the badge IPC");
  const sender = { sender: contents, senderFrame: frame };
  return {
    calls, rpc: () => handlers.get("rpc")!(sender, "home"), set: (count: unknown) => handle(sender, count),
    handle, close: () => win.emit("close"), quit: () => quit.emit("before-quit"),
  };
}

test("Dock badge validates its sender and count, caps its label, and updates once per visible change", async () => {
  const { calls, set, handle, quit } = await nativeBadge("darwin");
  assert.throws(() => handle({}, 3), /Unexpected sender/);
  set(2);
  for (const invalid of [-1, NaN, 1.2, Infinity, Number.MAX_SAFE_INTEGER + 1, "8", null, {}])
    set(invalid);
  set(2);
  set(100);
  set(1200);
  set(0);
  set(0);
  set(1);
  quit();
  set(3);
  assert.deepEqual(calls, ["2", "99+", "", "1", ""]);
});

test("taskbar overlay clears on close and Linux count is capped", async () => {
  const win = await nativeBadge("win32");
  win.set(3);
  win.set(3);
  win.set(0);
  win.set(4);
  win.close();
  win.quit();
  assert.deepEqual(win.calls, [["overlay", "3 unread items"], [null, ""], ["overlay", "4 unread items"], [null, ""]]);

  const linux = await nativeBadge("linux");
  linux.set(1500);
  linux.set(1200);
  linux.set(0);
  assert.deepEqual(linux.calls, [999, 0]);
});

test("home snapshots add approvals and unread Pilot messages and clear each once settled or read", async () => {
  let bridge!: Window[typeof bridgeName];
  const counts: unknown[] = [];
  const home = (pending: object[], unread: number) => ({
    pending, pilots: [{ last: { unread } }, { last: null }],
    channels: [{ last: { unread: 23 } }],
  });
  let snapshot = home([{}], 2);
  let nextHome: Promise<typeof snapshot> | undefined;
  load("preload.cjs", "darwin", { electron: {
    contextBridge: { exposeInMainWorld: (name: string, api: Window[typeof bridgeName]) => {
      assert.equal(name, bridgeName);
      bridge = api;
    } },
    ipcRenderer: { once() {}, invoke: async (channel: string, ...args: unknown[]) => {
      if (channel === "rpc" && args[0] === "home") {
        const reply = nextHome ?? snapshot;
        nextHome = undefined;
        return reply;
      }
      if (channel === "setBadge") counts.push(args[0]);
    } },
  } });
  assert.ok(bridge.setBadge, "the preload exposes the numeric badge IPC");
  for (const bad of [-1, NaN, 1.2, Infinity, Number.MAX_SAFE_INTEGER + 1, "5"])
    await bridge.setBadge(bad as number);
  assert.deepEqual(counts, [], "invalid counts never reach IPC");

  assert.equal(await bridge.call("home"), snapshot);
  await bridge.call("home");
  snapshot = home([], 2);
  await bridge.call("home");
  let finishOldRead!: (home: typeof snapshot) => void;
  nextHome = new Promise((resolve) => { finishOldRead = resolve; });
  const oldRead = bridge.call("home");
  const oldSnapshot = snapshot;
  snapshot = home([], 0);
  await bridge.call("home");
  finishOldRead(oldSnapshot);
  assert.equal(await oldRead, oldSnapshot, "the older reply still reaches its caller");
  assert.deepEqual(counts, [3, 2, 0]);
});

test("the window shows before the engine handshake finishes", async () => {
  await nativeBadge("darwin", true);
});

test("a rejected handshake keeps the open window offline and refuses RPCs", async () => {
  const { calls, rpc } = await nativeBadge("darwin", "fail");
  assert.deepEqual(calls, ["offline"]);
  await assert.rejects(rpc(), /Engine disconnected/);
});

test("a failure before preload delivers offline once the window loads", async () => {
  const { calls, rpc } = await nativeBadge("darwin", "early");
  assert.deepEqual(calls, ["offline"]);
  await assert.rejects(rpc(), /Engine disconnected/);
});
