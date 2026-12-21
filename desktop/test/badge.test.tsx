import assert from "node:assert/strict";
import { EventEmitter, once } from "node:events";
import { mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import { runInNewContext } from "node:vm";

const desktop = new URL("../", import.meta.url);
const require = createRequire(new URL("main.cjs", desktop));
// product-copy: begin
const bridgeName = "nova";
// product-copy: end

function load(file: string, platform: string, modules: Record<string, unknown>, argv: string[] = []) {
  runInNewContext(readFileSync(new URL(file, desktop), "utf8"), {
    Buffer,
    console,
    AbortController,
    AbortSignal,
    setTimeout,
    clearTimeout,
    __dirname: fileURLToPath(desktop),
    process: { platform, execPath: "/electron", argv, env: { NOVA_DISABLE_UPDATE_CHECK: "1" } },
    require: (name: string) => name in modules ? modules[name] : require(name),
    window: { addEventListener() {} },
  }, { filename: file });
}

async function startHost(
  platform: string, delay: boolean | "fail" | "early" = false,
  modules: Record<string, unknown> = {}, clearStorageData?: () => Promise<void>,
  persistent = false,
) {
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
      if (persistent) {
        quit.emit("before-quit", { preventDefault() {} });
        return;
      }
      if (delay === "fail" || delay === "early") calls.push("quit");
      else throw new Error("mock host could not start");
    },
    dock: { setBadge: (label: string) => calls.push(label) },
    setBadgeCount: (count: number) => calls.push(count),
  });
  class Socket extends EventEmitter {
    static OPEN = 1;
    readyState = Socket.OPEN;
    send(frame: string) {
      const { id, method } = JSON.parse(frame);
      calls.push(method);
      queueMicrotask(() => this.emit("message", JSON.stringify({ id, result: true })));
    }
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
      session: { fromPartition: () => Object.assign(new EventEmitter(), {
        setPermissionRequestHandler() {}, setPermissionCheckHandler() {}, clearStorageData, clearCache() {},
        webRequest: { onBeforeRequest() {} },
      }), defaultSession: Object.assign(new EventEmitter(), {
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
    "./host.cjs": { attachOrSpawn: async () => new Socket() },
    "./updater.cjs": { poll() {} },
    ...modules,
  }, persistent ? [] : ["--ephemeral"]);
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
  return { calls, handlers, sender, win, rpc: () => handlers.get("rpc")!(sender, "home"),
    quit: () => quit.emit("before-quit", { preventDefault() {} }),
    closeLast: () => quit.emit("window-all-closed") };
}

function persistentDiscovery(publishAt: number, exitCode: number | null = null) {
  let elapsed = 0;
  const child = Object.assign(new EventEmitter(), { exitCode: null as number | null, signalCode: null, unref() {} });
  const descriptor = { port: 8080, pid: 42, host_generation: "a".repeat(32), profile: null };
  class Socket extends EventEmitter {
    readyState = 1;
    constructor() {
      super();
      queueMicrotask(() => this.emit("open"));
    }
    send(frame: string) {
      const { id, method } = JSON.parse(frame);
      const result = method === "host.hello" ? descriptor : method;
      queueMicrotask(() => this.emit("message", JSON.stringify({ id, result })));
    }
    terminate() {}
  }
  const module = { exports: {} as any };
  const modules: Record<string, unknown> = {
    "node:child_process": { spawn: () => child },
    "node:timers/promises": { async setTimeout(ms: number) {
      elapsed += ms;
      if (exitCode !== null && child.exitCode === null) {
        child.exitCode = exitCode;
        child.emit("exit", exitCode, null);
      }
      if (elapsed > 45000) throw Error("Discovery did not settle");
    } },
    "node:fs/promises": { async readFile() {
      if (elapsed < publishAt) throw Error("Descriptor missing");
      return JSON.stringify(descriptor);
    } },
    "node:net": { createConnection() {
      const pipe = Object.assign(new EventEmitter(), { setEncoding() { return this; }, destroy() {} });
      const identity = { ...descriptor, data: fileURLToPath(desktop).slice(0, -1), credential: "b".repeat(64) };
      queueMicrotask(() => pipe.emit("data", JSON.stringify(identity) + "\n"));
      return pipe;
    } },
    ws: Socket,
  };
  runInNewContext(readFileSync(new URL("host.cjs", desktop), "utf8"), {
    module, AbortSignal, AbortController, Date: { now: () => elapsed },
    process: { platform: "darwin" },
    require: (name: string) => name in modules ? modules[name] : require(name),
  });
  return { host: module.exports, elapsed: () => elapsed };
}

test("a live persistent host publishing at 41s answers the first RPC without going offline", async () => {
  const { host } = persistentDiscovery(41000);
  const { calls, rpc } = await startHost("darwin", false, {
    "./host.cjs": { attachOrSpawn: (binary: string, env: object, signal: AbortSignal) =>
      host.attachOrSpawn(binary, { ...env, SEQUENCE_DATA: fileURLToPath(desktop) }, signal) },
  }, undefined, true);
  assert.equal(await rpc(), "home");
  assert.deepEqual(calls, []);
});

test("a persistent host exiting with an error ends discovery on the first poll", async () => {
  const { host, elapsed } = persistentDiscovery(Infinity, 7);
  await assert.rejects(host.attachOrSpawn("fake", { SEQUENCE_DATA: fileURLToPath(desktop) }), /exited.*7/);
  assert.equal(elapsed(), 100);
});

test("closing the last window or quitting cancels persistent discovery", async () => {
  for (const action of ["closeLast", "quit"] as const) {
    let discovery!: AbortSignal;
    const session = await startHost("darwin", false, {
      "./host.cjs": { attachOrSpawn: (_: string, env: object, signal: AbortSignal) => {
        discovery = signal;
        return new Promise(() => {});
      } },
    }, undefined, true);
    session[action]();
    assert.ok(discovery.aborted);
  }
});

test("last window detaches even without a close event, only explicit Quit stops the host", async () => {
  const start = () => startHost("win32", false, {}, undefined, true);
  const last = await start();
  assert.throws(() => last.handlers.get("rpc")!(last.sender, "host.stop"), /Unexpected method/);
  last.closeLast();
  await new Promise<void>(resolve => setImmediate(resolve));
  assert.deepEqual(last.calls, []);
  await assert.rejects(last.rpc(), /Engine disconnected/);
  const explicit = await start();
  explicit.quit();
  await new Promise<void>(resolve => setImmediate(resolve));
  assert.deepEqual(explicit.calls, ["host.stop"]);
});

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

test("a delayed Expand write cannot replace the PDF reopened in Files during cleanup", async (t) => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), "pdf-order-")));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const events = new EventEmitter();
  const host = require("./preview.cjs");
  const { handlers, sender, win } = await startHost("darwin", false, {
    "./preview.cjs": {
      ...host,
      async writeDocument(bytes: Uint8Array, _: unknown, name: string) {
        if (name === "expand.pdf") await once(events, "finishExpand");
        return host.writeDocument(bytes, root, name);
      },
    },
    "node:fs/promises": {
      async rm(folder: string, options: Parameters<typeof rm>[1]) {
        if (folder === first) {
          events.emit("cleaning");
          await once(events, "finishCleanup");
        }
        return rm(folder, options);
      },
    },
  }, async () => {
    events.emit("clearing");
    await once(events, "finishClear");
  });
  const open = (name: string) => handlers.get("previewDocument")!(sender, Buffer.from("%PDF-1.7"), name);
  const original = await open("files.pdf");
  const first = dirname(fileURLToPath(original));
  // A previously accepted view is still waiting for Chromium to clear its session.
  const clearing = once(events, "clearing");
  const loading = handlers.get("preview")!(sender, { doc: original });
  await clearing;
  const expanded = open("expand.pdf").catch((error: Error) => error.message);
  const cleaning = once(events, "cleaning");
  const reopened = open("files.pdf");
  await cleaning;
  events.emit("finishExpand");
  const result = await expanded;
  events.emit("finishCleanup");
  const current = fileURLToPath(await reopened);
  events.emit("finishClear");
  const loadError = await loading.catch((error: Error) => error.message);
  assert.equal(basename(current), "files.pdf");
  assert.notEqual(dirname(current), first);
  assert.deepEqual(readdirSync(root), [basename(dirname(current))]);
  assert.equal(readFileSync(current, "utf8"), "%PDF-1.7");
  assert.equal(result, "No such document");
  assert.equal(loadError, "No such document");
  await assert.rejects(handlers.get("preview")!(sender, { doc: original }), /No such document/);
  win.emit("close");
  assert.deepEqual(readdirSync(root), []);
});
