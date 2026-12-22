const {
  app,
  clipboard,
  BrowserWindow,
  WebContentsView,
  ipcMain,
  dialog,
  Menu,
  ShareMenu,
  nativeTheme,
  Notification,
  session,
  shell,
} = require("electron");
const { spawn } = require("node:child_process");
const { randomBytes } = require("node:crypto");
const { mkdtempSync, mkdirSync, existsSync, readFileSync, rmSync, writeFileSync } = require("node:fs");
const { mkdir, readdir, rm, unlink, writeFile } = require("node:fs/promises");
const { tmpdir } = require("node:os");
const { join, basename, dirname } = require("node:path");
const { pathToFileURL } = require("node:url");
const { once } = require("node:events");
const { createInterface } = require("node:readline");
const WebSocket = require("ws");
const host = require("./host.cjs");
const { connection } = require("./connection.cjs");
const { computers } = require("./computers.cjs");

const { googleLogin } = require("./google.cjs");
const {
  previewQueue, fit, ring, level, snapshot, artifact, SURFACES, permits, writePage, failure, pages, previewDisplayUrl, needsOwnBrowser,
  admits, writeDocument, systemOpen, outputAction,
} = require("./preview.cjs");
const { teachCapture } = require("./teach_capture.cjs");
const updater = require("./updater.cjs");
const { notifier } = require("./notices.cjs");
let google;
// A development host runs on a throwaway profile, never the person's data: the one SEQUENCE_DEBUG_PROFILE names, else a
// fresh one. The debug engine refuses to start without one.
const profile =
  process.env.SEQUENCE_DEBUG_PROFILE ||
  (app.isPackaged ? undefined : mkdtempSync(join(tmpdir(), "nova-dev-")));
if (profile) app.setPath("userData", join(profile, "electron"));
// A disposable development profile has no stable address to reattach to.
const persistent = !process.argv.includes("--ephemeral") &&
  (app.isPackaged && !profile || process.argv.includes("--persist") && !!process.env.SEQUENCE_DEBUG_PROFILE);
// The engine's environment. A packaged app's is the person's own. A development engine's home is inside the profile,
// so CLI homes and usage logs are the profile's too; SEQUENCE_DATA stays as given, and one outside the profile is a
// conflict the engine refuses.
// Where pasted pictures are saved (saveImage). The engine reads a thread's own pasted pictures only from here
// (SEQUENCE_ATTACHMENTS), for this window and for another of the person's computers.
const attachments = () => join(app.getPath("userData"), "attachments");
function engineEnv() {
  // NOVA_UPDATE_FEED_URL points the engine's update check at a mirror or a local copy (SEQUENCE_UPDATE_FEED).
  const feed = {
    SEQUENCE_ATTACHMENTS: attachments(),
    ...(process.env.NOVA_UPDATE_FEED_URL && { SEQUENCE_UPDATE_FEED: process.env.NOVA_UPDATE_FEED_URL }),
  };
  if (app.isPackaged) return { ...process.env, ...feed };
  const home = join(profile, "home");
  mkdirSync(home, { recursive: true });
  return {
    ...process.env,
    SEQUENCE_DEBUG_PROFILE: profile,
    HOME: home,
    USERPROFILE: home,
    ...feed,
  };
}
// An engine that never gives its port or accepts the socket leaves the window offline.
const startup = () => ({ signal: AbortSignal.timeout(15000) });
const entry = pathToFileURL(join(__dirname, "dist", "index.html")).href;
// Nova's own icon (icon.mjs), never Electron's: Windows draws the window's in the taskbar, and a source run's Dock shows
// Electron's own until it is set.
const appIcon = join(__dirname, "icons", process.platform === "win32" ? "nova.ico" : "nova.png");
// Windows groups taskbar buttons and Alt+Tab by this id; left unset, Nova shares Electron's default identity.
if (process.platform === "win32") app.setAppUserModelId("app.sequence.next");
let win,
  child,
  socket,
  pane,
  source,
  sandbox,
  closing = false,
  // The Browser's page: the width it is shown at, the address the person opened, and its console.
  viewport = "desktop",
  opened,
  logged,
  noted;
const logs = ring();
const page = pages();
const teach = teachCapture(ipcMain, (event) => {
  if (win && !win.isDestroyed()) win.webContents.send("event", event);
});
let paneTeachView, paneTarget, teachPreload, failedTarget = "";
// The thread whose Browser tab shows the page: a live coding thread's guests see only their own thread's preview.
let paneThread = null;
// The PDF the preview view may show (previewDocument): its private file's URL, and the folder that holds it.
let documentUrl, documentFolder, documentRequest;
const own = connection();
const discovery = new AbortController();
function stop(quit) {
  if (closing) return;
  // Explicit Quit arrives before the window closes. An ordinary close already detached.
  if (persistent && quit && socket?.readyState === WebSocket.OPEN) {
    quit.preventDefault();
    if (!stoppingHost) {
      stoppingHost = true;
      const timer = setTimeout(() => { stop(); app.quit(); }, 5000);
      request("host.stop", {}).catch(() => {}).finally(() => {
        clearTimeout(timer);
        stop();
        app.quit();
      });
    }
    return;
  }
  closing = true;
  discovery.abort();
  google?.cancel();
  own.end();
  child?.stdin.end();
  // Let the engine close its PTYs and reap their shells before forcing a hung process down.
  if (child?.exitCode === null) {
    const timer = setTimeout(() => child.kill(), 3000);
    child.once("exit", () => clearTimeout(timer));
  }
}
let stoppingHost = false;
// The engine is running until its exit event: an engine that never started (no pid) is not.
const running = () =>
  child?.pid !== undefined && child.exitCode === null && child.signalCode === null;
function lost() {
  if (closing) return;
  stop();
  if (win && !win.isDestroyed()) {
    const contents = win.webContents;
    const offline = () => contents.send("offline");
    if (contents.isLoadingMainFrame()) contents.once("did-finish-load", offline);
    else offline();
  } else if (running()) child.once("exit", () => app.exit(1));
  else app.exit(1);
}
async function engine() {
  const binary = join(
    app.isPackaged
      ? dirname(process.execPath)
      : join(__dirname, "..", "target", "debug"),
    process.platform === "win32" ? "seq-bridge.exe" : "seq-bridge",
  );
  if (persistent) {
    socket = await host.attachOrSpawn(binary, engineEnv(), discovery.signal);
    if (closing) return socket.terminate();
  } else {
    await ephemeralEngine(binary);
  }
  socket.on("error", lost).on("close", lost);
  own.open(socket);
  if (!persistent) await once(socket, "open", startup());
}
async function ephemeralEngine(binary) {
  child = spawn(binary, ["--ephemeral"], {
    env: engineEnv(),
    windowsHide: true,
    stdio: ["pipe", "pipe", "inherit"],
  });
  child.on("exit", lost).on("error", lost);
  child.stdin.on("error", lost);
  const credential = randomBytes(32).toString("hex");
  const lines = createInterface({ input: child.stdout });
  child.stdin.write(credential + "\n");
  const [port] = await once(lines, "line", startup());
  if (closing || !/^\d+$/.test(port)) throw Error("Invalid bridge endpoint");
  socket = new WebSocket("ws://127.0.0.1:" + port, {
    headers: { Authorization: "Bearer " + credential },
    perMessageDeflate: false,
  });
}
own.event = (event) => {
  if (event?.topic === "preview.inspect") inspect(event.payload ?? {});
  if (win && !win.isDestroyed()) win.webContents.send("event", event);
};
let connected;
async function request(method, params) {
  await connected;
  if (closing) throw Error("Engine disconnected");
  return own.request(method, params);
}
const isolated = {
  contextIsolation: true,
  sandbox: true,
  nodeIntegration: false,
  webSecurity: true,
};
function lock(s, app) {
  s.setPermissionRequestHandler((_, permission, done, details) => done(permits(permission, details, app)));
  s.setPermissionCheckHandler((_, permission, _origin, details) => permits(permission, details, app));
  s.on("will-download", (event) => event.preventDefault());
}
function dispose() {
  if (!pane) return;
  win.contentView.removeChildView(pane);
  teach.detach(pane.webContents);
  pane.webContents.close();
  if (teachPreload) sandbox.unregisterPreloadScript(teachPreload);
  pane = source = undefined;
  paneTeachView = paneTarget = teachPreload = undefined;
  paneThread = null;
  tell(true);
}
const origin = (url) => {
  try {
    return new URL(url).origin;
  } catch {
    return "";
  }
};
// The engine keeps what an agent may inspect: the page, its width, and whether it is still on the site the person
// opened. An artifact's page is none of these. Each new page, address and close moves the page on (`moved`); a look is
// answered only once the engine recorded the page it is about.
function tell(moved) {
  const gen = moved ? page.move() : page.now;
  const url = pane && /^https?:\/\//.test(source) ? source : null;
  request("preview.state", {
    gen,
    url,
    viewport,
    opened: !!url && origin(url) === origin(opened),
    thread: url ? paneThread : null,
  }).then(
    () => page.told(gen, true),
    () => page.told(gen, false),
  );
}
// The page's console counts reach the Browser's Console pill at most every 150 ms, however fast the page logs.
function note() {
  if (noted) return;
  noted = setTimeout(() => {
    noted = undefined;
    if (win && !win.isDestroyed())
      win.webContents.send("event", { topic: "preview.console", ...logs.counts() });
  }, 150);
}
// What goes wrong in the page: console lines, loads that fail, the page's own process ending.
function watch(contents) {
  contents.on("console-message", (event, oldLevel, oldText, oldLine, oldSource) => {
    logs.push(
      level(event.level ?? oldLevel),
      event.message ?? oldText,
      event.sourceId ?? oldSource,
      event.lineNumber ?? oldLine,
    );
    note();
  });
  contents.on("did-fail-load", (_, code, description, url, mainFrame) => {
    // -3 is a load the next navigation replaced, not a failure.
    if (code === -3) return;
    const displayUrl = previewDisplayUrl(url);
    logs.push("error", (mainFrame ? "The page failed to load: " : "A load failed: ") + description, displayUrl);
    note();
    // The page itself did not load: its blank pane steps aside and the Browser shows why, with a Retry.
    const failed = failure(code, description, url, mainFrame);
    if (!failed || pane?.webContents !== contents) return;
    pane?.setVisible(false);
    failedTarget = url;
    if (win && !win.isDestroyed()) win.webContents.send("event", { topic: "preview.failed", ...failed, url: displayUrl ?? "" });
  });
  contents.on("render-process-gone", (_, details) => {
    logs.push("error", "The page stopped: " + details.reason);
    note();
  });
}
// An agent's look at the preview, asked by the engine once it has checked the page may be shared. The snapshot runs in
// a world of its own, so the page's scripts cannot see or change it.
const PEEK = 1001;
async function inspect({ id, what, gen } = {}) {
  let result, error;
  try {
    page.check(gen);
    if (!pane || !/^https?:\/\//.test(source)) throw Error("No build preview is open");
    const contents = pane.webContents;
    if (what === "screenshot") {
      const image = await contents.capturePage();
      const small = image.getSize().width > 1280 ? image.resize({ width: 1280 }) : image;
      result = { mime: "image/jpeg", data: small.toJPEG(80).toString("base64") };
    } else if (what === "dom")
      result = await contents.executeJavaScriptInIsolatedWorld(PEEK, [
        { code: "(" + snapshot.toString() + ")()" },
      ]);
    else if (what === "console") result = { entries: logs.list() };
    else result = { url: source, title: contents.getTitle(), viewport, ...logs.counts() };
    // Re-check after async capture so navigation during capture never returns new-page data under the old gen.
    page.check(gen);
  } catch (err) {
    result = undefined;
    error = String(err?.message || err);
  }
  request("preview.answer", { id, gen, result, error }).catch(() => {});
}
async function preview(spec, current) {
  const { url, html, rect, viewport: width = "desktop" } = spec;
  // A PDF is shown by Chromium's own viewer from the private file previewDocument wrote, and only that one.
  const doc = spec.doc == null ? undefined : String(spec.doc);
  if (doc !== undefined && (doc !== documentUrl || html != null)) throw Error("No such document");
  const teachView = html == null && !doc ? spec.teachView : undefined;
  // An artifact wears Nova's theme unless its own colours need a light page (preview.cjs `artifact`).
  const page = html != null ? artifact(String(html), !!spec.dark, nativeTheme.shouldUseDarkColors) : undefined;
  const dark = page ? page.dark : !!spec.dark;
  const requested = html == null && failedTarget && url && url === previewDisplayUrl(failedTarget)
    ? failedTarget
    : url;
  failedTarget = "";
  const target = page
    ? "data:text/html;charset=utf-8," + encodeURIComponent(page.html)
    : doc ?? new URL(requested).href;
  if (html == null && !doc && !/^https?:\/\//.test(target))
    throw Error("Only HTTP and HTTPS pages are supported");
  const bg = SURFACES[dark ? "dark" : "light"].bg;
  if (!pane || paneTarget !== target || paneTeachView !== teachView) {
    dispose();
    // One in-memory session serves every preview and is wiped between pages: a session made per page is never freed.
    if (!sandbox) {
      sandbox = session.fromPartition("preview");
      lock(sandbox);
    }
    await Promise.all([sandbox.clearStorageData(), sandbox.clearCache()]);
    if (!current()) return;
    if (doc !== undefined && doc !== documentUrl) throw Error("No such document");
    sandbox.webRequest.onBeforeRequest((d, next) => {
      const safe = admits(d.url, target, !!doc);
      next({ cancel: !safe });
    });
    if (teachView) teachPreload = sandbox.registerPreloadScript({
      type: "frame",
      filePath: join(__dirname, "dist", "teach_preload.cjs"),
    });
    // Chromium's PDF viewer is a plugin: only a PDF's view has plugins at all.
    pane = new WebContentsView({
      webPreferences: { ...isolated, session: sandbox, plugins: !!doc },
    });
    paneTeachView = teachView;
    paneTarget = target;
    if (teachView) teach.attach(pane.webContents, teachView);
    pane.setBackgroundColor(bg);
    if (target !== logged) {
      logs.clear();
      logged = target;
      note();
    }
    const contents = pane.webContents;
    watch(contents);
    if (doc) {
      // Inline navigations need not reach webRequest. Only the viewer's subframes need its resources.
      const restrict = (navigation) => {
        if (navigation.isMainFrame ? navigation.url !== target : !admits(navigation.url, target, true)) navigation.preventDefault();
      };
      contents.on("will-frame-navigate", restrict);
      contents.on("will-redirect", restrict);
    }
    contents.setWindowOpenHandler(({ url: nextUrl }) => {
      if (!doc && /^https?:\/\//.test(nextUrl)) contents.loadURL(nextUrl).catch(() => {});
      return { action: "deny" };
    });
    const reportUrl = (_, nextUrl) => {
      source = nextUrl;
      tell(true);
      const url = previewDisplayUrl(nextUrl);
      failedTarget = "";
      if (win && !win.isDestroyed() && url)
        win.webContents.send("event", { topic: "preview.url", url });
      // The page the person came from is where they start again in their own browser (its address, never the sign-in's).
      if (win && !win.isDestroyed())
        win.webContents.send("event", {
          topic: "preview.signin",
          url: needsOwnBrowser(nextUrl) ? previewDisplayUrl(nextUrl) : "",
          from: previewDisplayUrl(opened) ?? "",
        });
    };
    contents.on("did-navigate", (event, nextUrl) => {
      if (pane?.webContents === contents) reportUrl(event, nextUrl);
    });
    contents.on("did-navigate-in-page", (event, nextUrl, mainFrame) => {
      if (pane?.webContents !== contents) return;
      if (mainFrame) reportUrl(event, nextUrl);
      else tell(true);
    });
    win.contentView.addChildView(pane);
    source = target;
    opened = html == null ? target : undefined;
    viewport = width;
    paneThread = html == null && spec.thread ? String(spec.thread) : null;
    tell(true);
    pane.webContents.loadURL(target).catch(() => {});
  } else {
    pane.setBackgroundColor(bg);
    const thread = html == null && spec.thread ? String(spec.thread) : null;
    if (thread !== paneThread) {
      paneThread = thread;
      tell(true);
    }
  }
  const [w, h] = win.getContentSize();
  if (
    ![rect.x, rect.y, rect.width, rect.height].every(Number.isInteger) ||
    rect.x < 0 ||
    rect.y < 0 ||
    rect.width < 0 ||
    rect.height < 0 ||
    rect.x + rect.width > w + 1 ||
    rect.y + rect.height > h + 1
  )
    return dispose();
  pane.setBounds(fit(rect, width));
  if (viewport !== width) {
    viewport = width;
    tell();
  }
}
// Updates. A packaged app's version is its own; a source run's is the workspace's (Cargo.toml), which releases follow.
function appVersion() {
  if (app.isPackaged) return app.getVersion();
  const cargo = readFileSync(join(__dirname, "..", "Cargo.toml"), "utf8");
  return /^version\s*=\s*"([^"]+)"/m.exec(cargo)?.[1] ?? "0.0.0";
}
// Test and capture harnesses set NOVA_DISABLE_UPDATE_CHECK=1, so they never read the feed. A source run may read a
// recorded check from a local file (NOVA_UPDATE_FIXTURE) in place of the engine's, to show the update screens without
// a release; it reads no network, so it is read even then.
const updatesOff = process.env.NOVA_DISABLE_UPDATE_CHECK === "1";
const fixture = app.isPackaged ? undefined : process.env.NOVA_UPDATE_FIXTURE;
let found, installing, poller;
// The check last started: the window's first ask waits for it, so an answer sent before it listened is not lost.
let lastCheck = Promise.resolve();
function tellUi(topic, payload) {
  if (win && !win.isDestroyed()) win.webContents.send("event", { topic, payload });
}
async function checkUpdates() {
  if (updatesOff && !fixture) throw Error("Update checks are disabled.");
  // A network error leaves the verified offer alone. A refused feed withdraws it.
  const checked = fixture
    ? JSON.parse(readFileSync(fixture, "utf8"))
    : await request("update_check", { current: appVersion() });
  found = updater.rollup(checked, appVersion()) ?? undefined;
  tellUi("update://available", updater.offerOf(found) ?? null);
  if (!checked || checked.refused || !Array.isArray(checked.releases))
    throw Error("Nova could not verify the update feed.");
  return updater.offerOf(found) ?? null;
}
const resumeFile = () => join(app.getPath("userData"), "resume.json");
async function installUpdate(resume) {
  if (installing) throw Error("An update is already installing");
  installing = true;
  try {
    return await updater.install({
      found,
      resume,
      platform: process.platform,
      packaged: app.isPackaged,
      pid: process.pid,
      execPath: process.execPath,
      request,
      exists: existsSync,
      saveResume: (state) => writeFileSync(resumeFile(), JSON.stringify(state)),
      launch: updater.start,
      quit: () => setTimeout(() => app.quit(), 300),
    });
  } catch (err) {
    installing = false;
    throw err;
  }
}
function takeResume() {
  try {
    const state = updater.resumeState(JSON.parse(readFileSync(resumeFile(), "utf8")));
    rmSync(resumeFile(), { force: true });
    return state;
  } catch {
    return null;
  }
}
const imageLimit = 25 * 1024 * 1024;
async function saveImage(bytes) {
  if (!(bytes instanceof Uint8Array) || !bytes.length || bytes.length > imageLimit)
    throw Error("Images must be at most 25 MB.");
  const data = Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const ext = data.subarray(0, 8).equals(Buffer.from([137, 80, 78, 71, 13, 10, 26, 10])) ? "png"
    : data[0] === 255 && data[1] === 216 && data[2] === 255 ? "jpg"
    : /^GIF8[79]a/.test(data.toString("latin1", 0, 6)) ? "gif"
    : data.toString("latin1", 0, 4) === "RIFF" && data.toString("latin1", 8, 12) === "WEBP" ? "webp"
    : null;
  if (!ext) throw Error("Use a PNG, JPEG, GIF or WebP image.");
  const dir = attachments();
  await mkdir(dir, { recursive: true, mode: 0o700 });
  const name = Date.now() + "-" + randomBytes(12).toString("hex") + "." + ext;
  const path = join(dir, name);
  await writeFile(path, data, { flag: "wx", mode: 0o600 });
  const files = (await readdir(dir)).filter((f) => /^\d{13}-[a-f0-9]{24}\.(png|jpg|gif|webp)$/.test(f)).sort().reverse();
  for (const [i, file] of files.entries())
    if (i >= 500 || Number(file.slice(0, 13)) < Date.now() - 30 * 86400000)
      await unlink(join(dir, file)).catch(() => {});
  return path;
}
function permit(ev, win) {
  if (
    ev.sender !== win.webContents ||
    ev.senderFrame !== win.webContents.mainFrame ||
    ev.senderFrame.url !== entry
  )
    throw Error("Unexpected sender");
}
// `fn` serves this computer's own window. One onto another computer gets what computers.cjs says, or a refusal.
function handle(name, fn) {
  ipcMain.handle(name, (ev, ...args) => {
    const at = others.of(ev.sender);
    permit(ev, at ? at.win : win);
    if (!at) return fn(...args);
    const does = others.there[name];
    if (!does) throw Error("This works only in this computer's own window.");
    return does(at, fn, ...args);
  });
}
/** A window with the app's page: this computer's own, or one onto `computer`. */
function frame(computer) {
  const mac = process.platform === "darwin";
  const win = new BrowserWindow({
    title: computer?.name ?? "Nova",
    width: 1440,
    height: 940,
    minWidth: 940,
    minHeight: 660,
    show: false,
    autoHideMenuBar: true,
    icon: appIcon,
    // macOS draws its own lights, centred in the 48px strip theme.css keeps for them (--mac-bar); elsewhere the
    // window's controls overlay the header's right end.
    titleBarStyle: mac ? "hiddenInset" : "hidden",
    ...(mac
      ? { trafficLightPosition: { x: 16, y: 18 } }
      : { titleBarOverlay: { height: 40, color: "#00000000", symbolColor: "#888888" } }),
    webPreferences: {
      ...isolated,
      preload: join(__dirname, "preload.cjs"),
      ...(computer && {
        session: inMemory(computer),
        additionalArguments: ["--nova-computer=" + encodeURIComponent(computer.name)],
      }),
    },
  });
  // The page's own title would hide whose window it is.
  if (computer) win.on("page-title-updated", (event) => event.preventDefault());
  win.webContents.setWindowOpenHandler(() => ({ action: "deny" }));
  // Back and Forward the window hears itself: a keyboard's browser keys and a mouse's side buttons as app commands
  // (Windows, Linux), and a trackpad swipe (macOS).
  const nav = (by) => win.webContents.send("event", { topic: "nav", payload: { by } });
  win.on("app-command", (_, command) => {
    if (command === "browser-backward") nav(-1);
    else if (command === "browser-forward") nav(1);
  });
  win.on("swipe", (_, direction) => {
    if (direction === "left") nav(-1);
    else if (direction === "right") nav(1);
  });
  win.webContents.on("will-navigate", (e) => e.preventDefault());
  return win;
}
// The page of another computer keeps nothing here: its storage is in memory, one for every such window's computer, and
// is wiped when the window closes.
const memory = new Map();
function inMemory(computer) {
  let box = memory.get(computer.key);
  if (!box) {
    box = session.fromPartition("computer-" + computer.key);
    lock(box, entry);
    memory.set(computer.key, box);
  }
  return box;
}
const others = computers({
  dial: (key) => host.attach(engineEnv(), undefined, key),
  list: async () => (await request("computers.list", {})).computers,
  frame: (computer) => {
    const win = frame(computer);
    win.on("closed", () => void inMemory(computer).clearStorageData());
    return win;
  },
  load: (win) => win.loadURL(entry),
  connection,
  notifier: (window, open) => notifier({ Notification, window, open }),
});
const roomLinks = require("./room_links.cjs");
const wake = (topic, payload) => () => {
  if (!win || win.isDestroyed()) return;
  if (win.isMinimized()) win.restore();
  win.show();
  win.focus();
  win.webContents.send("event", { topic, payload });
};
// A click on an OS notification brings the window forward on the thread, Pilot or channel it is about.
const notices = notifier({ Notification, window: () => win, open: (page, thread) => wake("notice", { page, thread })() });
const links = roomLinks.inbox(process.argv, wake("room-link"));
const connectLinks = roomLinks.connectInbox(process.argv, wake("connect-link"));
const openLink = (url) => {
  links.open(url);
  connectLinks.open(url);
};
app.on("open-url", (urlEvent, url) => {
  urlEvent.preventDefault();
  openLink(url);
});
app.on("second-instance", (_, argv) => argv.forEach(openLink));
app.on("before-quit", stop);
app.on("before-quit", () => poller?.stop());
// Quit waits for the engine, at most until stop()'s kill. An engine left running holds the instance lock on
// Windows, and quitting past a hung one also hangs Electron on the engine's open pipes.
let held = false;
app.on("before-quit", (event) => {
  if (!running()) return;
  event.preventDefault();
  if (!held) child.once("exit", () => app.quit());
  held = true;
});
app.on("window-all-closed", () => {
  // A renderer can close the last window without a BrowserWindow close event.
  stop();
  app.quit();
});
if (process.argv.includes("--stop-host")) {
  host.stop(engineEnv()).then(() => app.exit(0), () => app.exit(1));
} else if (!app.requestSingleInstanceLock()) app.quit();
else app
  .whenReady()
  .then(async () => {
    if (app.isPackaged && !profile) app.setAsDefaultProtocolClient("sequence");
    // The window and the engine start together. Only RPCs wait for authentication.
    connected = engine().catch(lost);
    lock(session.defaultSession, entry);
    if (process.platform !== "darwin") Menu.setApplicationMenu(null);
    // A packaged Nova.app shows its bundle's own nova.icns; only a source run would show Electron's.
    if (!app.isPackaged) app.dock?.setIcon(join(__dirname, "icons", "nova.png"));
    win = frame();
    win.webContents.on("render-process-gone", () => {
      stop();
      app.quit();
    });
    win.on("close", () => {
      notices.clear();
      others.close();
      dispose();
      stop();
      documentRequest = documentUrl = undefined;
      if (documentFolder) rmSync(documentFolder, { recursive: true, force: true });
    });
    // Back in front, the window's own toaster has the news: what is still in the notification centre goes.
    win.on("focus", notices.clear);
    handle("rpc", (method, params) => {
      if (typeof method !== "string" || method.startsWith("host.")) throw Error("Unexpected method");
      return request(method, params);
    });
    handle("openComputer", others.open);
    handle("roomLink", links.take);
    handle("connectLink", connectLinks.take);
    handle("connectCheck", (host) => roomLinks.checkConnect(host, fetch));
    handle("saveImage", saveImage);
    handle("notify", notices.show);
    handle("clipboardImage", () => {
      const image = clipboard.readImage();
      if (image.isEmpty()) return null;
      const png = image.toPNG();
      if (png.length > imageLimit) throw Error("Images must be at most 25 MB.");
      return png;
    });
    handle("cancelGoogle", () => google?.cancel());
    handle("googleSignin", async (client) => {
      google?.cancel();
      const flow = googleLogin(client, (url) => shell.openExternal(url));
      google = flow;
      try {
        const credential = await flow.result;
        return await request("connect.signin_poll", { credential });
      } finally {
        if (google === flow) google = undefined;
      }
    });
    // A PDF for the preview view: written to a private file of its own, which replaces the last one.
    handle("previewDocument", async (bytes, name) => {
      // Files can reopen while Expand is still writing. Only the newest request may publish a URL.
      const ticket = Symbol();
      documentRequest = ticket;
      documentUrl = undefined;
      const file = await writeDocument(bytes, undefined, name);
      const remove = (folder) => rm(folder, { recursive: true, force: true }).catch(() => {});
      if (ticket !== documentRequest) {
        await remove(dirname(file));
        throw Error("No such document");
      }
      const last = documentFolder;
      documentFolder = dirname(file);
      if (last) await remove(last);
      if (ticket !== documentRequest) throw Error("No such document");
      documentUrl = pathToFileURL(file).href;
      return documentUrl;
    });
    // A thread's file opened by the system's own app, or shown in its folder: the engine names it (preview.cjs).
    handle("outputAction", (ref, action, id) => outputAction(ref, action, id, request, {
      ...require("./output.cjs").native(process.platform),
      roots: async () => [...await request("output_handler_roots", {}), app.getPath("userData"), app.getAppPath()],
      platform: process.platform, win, shell, clipboard,
      share: (path) => new ShareMenu({ filePaths: [path] }).popup({ window: win }),
    }));
    handle("openFile", (spec) => systemOpen(spec, false, request, shell));
    handle("showFile", (spec) => systemOpen(spec, true, request, shell));
    // Previews run one at a time: a page is only shown once the last one's session is wiped.
    handle("preview", previewQueue(preview, dispose));
    handle("teachControl", (view, id, mode) => teach.control(view, id, mode));
    handle("previewConsole", (op) => {
      if (op === "clear") {
        logs.clear();
        note();
      }
      return logs.list();
    });
    handle("update", (op, arg) =>
      updater.answer(op, arg, {
        version: appVersion,
        lastCheck: () => lastCheck,
        found: () => found,
        refresh: () => (poller ? poller.now() : checkUpdates()),
        install: installUpdate,
        resume: takeResume,
      }),
    );
    handle("openExternal", (url) => {
      const href = new URL(url).href;
      if (!/^https?:\/\//.test(href))
        throw Error("Only HTTP and HTTPS links are supported");
      return shell.openExternal(href);
    });
    // An artifact's page in the system browser: a private file (preview.cjs writePage) handed to whatever opens .html.
    handle("openHtml", async (html) => {
      const failed = await shell.openPath(await writePage(html));
      if (failed) throw Error(failed);
    });
    handle("folder", async (project) => {
      const {
        filePaths: [path],
      } = await dialog.showOpenDialog(win, { properties: ["openDirectory"] });
      if (path && project)
        await request("project", { path, name: basename(path) });
      return path;
    });
    await win.loadURL(entry);
    if (win.isDestroyed()) return;
    win.show();
    await connected;
    if (closing) return;
    // At launch and every four hours; Check now in the sheet shares a check already out.
    poller = updater.poll(() => (lastCheck = checkUpdates()));
    win.on("focus", () => poller.focus()?.catch(() => {}));
  })
  .catch(() => {
    console.error("Nova could not start");
    app.quit();
  });
