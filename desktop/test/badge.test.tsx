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

async function startHost(platform: string, delay: boolean | "fail" | "early" = false) {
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
  const sender = { sender: contents, senderFrame: frame };
  return { calls, handlers, rpc: () => handlers.get("rpc")!(sender, "home"), quit: () => quit.emit("before-quit") };
}

// Notifications are popups only. Neither unread Pilot messages nor approvals should badge the app icon.
test("the host keeps popup IPC without a Dock, taskbar or app badge", async () => {
  for (const platform of ["darwin", "win32", "linux"]) {
    const { handlers, calls, quit } = await startHost(platform);
    assert.throws(() => handlers.get("notify")!({}, {}), /Unexpected sender/);
    assert.equal(handlers.has("setBadge"), false);
    quit();
    assert.deepEqual(calls, []);
  }
  assert.doesNotMatch(readFileSync(new URL("main.cjs", desktop), "utf8"), /\b(?:setBadgeCount|setBadge|setOverlayIcon)\b/);
});

test("reading home only requests home and popups still use notify", async () => {
  let bridge!: Window[typeof bridgeName];
  const channels: string[] = [];
  const snapshot = { pending: [{}], pilots: [{ last: { unread: 2 } }] };
  load("preload.cjs", "darwin", { electron: {
    contextBridge: { exposeInMainWorld: (name: string, api: Window[typeof bridgeName]) => {
      assert.equal(name, bridgeName);
      bridge = api;
    } },
    ipcRenderer: { once() {}, invoke: async (channel: string, method: unknown) => {
      channels.push(channel);
      if (channel === "rpc" && method === "home") return snapshot;
      return channel === "notify";
    } },
  } });
  assert.equal(await bridge.call("home"), snapshot);
  assert.equal(await bridge.notify!({ title: "Ready", body: "Done", page: "Chat", thread: "7" }), true);
  assert.deepEqual(channels, ["rpc", "notify"]);
  assert.ok(!("setBadge" in bridge));
});

test("the window shows before the engine handshake finishes", async () => {
  await startHost("darwin", true);
});

test("a rejected handshake keeps the open window offline and refuses RPCs", async () => {
  const { calls, rpc } = await startHost("darwin", "fail");
  assert.deepEqual(calls, ["offline"]);
  await assert.rejects(rpc(), /Engine disconnected/);
});

test("a failure before preload delivers offline once the window loads", async () => {
  const { calls, rpc } = await startHost("darwin", "early");
  assert.deepEqual(calls, ["offline"]);
  await assert.rejects(rpc(), /Engine disconnected/);
});
