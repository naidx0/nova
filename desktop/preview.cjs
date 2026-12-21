// The Browser tool's build preview, as rules main.cjs applies and tests read without Electron.
const { createHash } = require("node:crypto");
const { closeSync, constants, fstatSync, lstatSync, openSync, readSync, realpathSync } = require("node:fs");
const { mkdtemp, writeFile } = require("node:fs/promises");
const { tmpdir } = require("node:os");
const { pathToFileURL } = require("node:url");
const { join, posix, win32 } = require("node:path");

// Device widths in CSS pixels. Desktop fills the pane.
const VIEWPORTS = { desktop: 0, tablet: 768, phone: 390 };
// The page's bounds in the pane `rect`: a device width sits centred, and a pane narrower than the device is filled.
function fit(rect, viewport) {
  const want = VIEWPORTS[viewport] || 0;
  if (!want || want >= rect.width) return { ...rect };
  return { x: rect.x + Math.floor((rect.width - want) / 2), y: rect.y, width: want, height: rect.height };
}

const LEVELS = ["debug", "info", "warning", "error"];
// Electron names a console level ("warning") where older releases numbered it (2).
function level(raw) {
  if (typeof raw === "number") return LEVELS[raw] || "info";
  if (raw === "warn") return "warning";
  return LEVELS.includes(raw) ? raw : "info";
}

const KEEP = 100;
const TEXT = 2000;
// One page's console lines and failed loads: the last KEEP, each at most TEXT characters.
function ring() {
  const entries = [];
  return {
    push(kind, text, source, line) {
      entries.push({
        level: kind,
        text: String(text).slice(0, TEXT),
        source: source ? String(source).slice(0, TEXT) + (line ? ":" + line : "") : undefined,
        at: Date.now(),
      });
      if (entries.length > KEEP) entries.shift();
    },
    list: () => entries.slice(),
    clear() {
      entries.length = 0;
    },
    counts() {
      let errors = 0;
      let warnings = 0;
      for (const e of entries) {
        if (e.level === "error") errors++;
        else if (e.level === "warning") warnings++;
      }
      return { errors, warnings, total: entries.length };
    },
  };
}

// What an agent reads of the preview page. It runs in the page as source text, so it stands alone. A password, card
// number, one-time code or hidden field gives no value, only that it is there.
function snapshot() {
  const secret = /password|cc-|one-time-code/i;
  const cut = (s, n) => String(s == null ? "" : s).slice(0, n);
  const fields = Array.from(document.querySelectorAll("input, textarea, select"))
    .slice(0, 200)
    .map((el) => {
      const type = el.type || undefined;
      const hidden = type === "password" || type === "hidden" || secret.test(el.autocomplete || "");
      const label = cut(el.labels && el.labels[0] ? el.labels[0].innerText : el.placeholder, 200).trim();
      const field = { tag: String(el.tagName).toLowerCase(), type, name: cut(el.name || el.id, 200) || undefined };
      if (label) field.label = label;
      if (hidden) field.secret = true;
      else field.value = cut(el.value, 200);
      return field;
    });
  return {
    url: location.href,
    title: document.title,
    text: cut(document.body ? document.body.innerText : "", 20000),
    fields,
  };
}
// An artifact's page sits on Nova's own surface: theme.css's --bg, --t1, --t2, --s1, --plan and --line2 (a test holds
// them equal). The browser's default is black ink on a transparent page, which over a dark pane is unreadable.
const SURFACES = {
  light: { bg: "#ffffff", fg: "#141414", muted: "#474747", code: "#f3f3f3", link: "#6e56cf", line: "rgba(0, 0, 0, 0.13)" },
  dark: { bg: "#0b0b0b", fg: "#f5f5f5", muted: "#bdbdbd", code: "#141414", link: "#a594ff", line: "rgba(255, 255, 255, 0.14)" },
};
// Whether a page has dark styles of its own: a prefers-color-scheme query or a color-scheme that names dark.
function darkAware(html) {
  if (/prefers-color-scheme\s*:\s*dark|color-scheme\s*:[^;}"'<]*\bdark\b/i.test(html)) return true;
  return (html.match(/<meta\b[^>]*>/gi) || []).some((m) => /color-scheme/i.test(m) && /content\s*=\s*["']?[^"'>]*\bdark/i.test(m));
}
// Whether a page sets colours of its own, or loads styling Nova cannot read (a stylesheet, a script such as a CSS
// framework): such a page was drawn for the browser's light default.
function coloured(html) {
  if (/<link\b[^>]*\bstylesheet\b/i.test(html) || /<script\b[^>]*\bsrc\s*=/i.test(html)) return true;
  if (/<[a-z][^>]*\s(?:bgcolor|color|text)\s*=/i.test(html)) return true;
  const styles = [
    ...[...html.matchAll(/<style\b[^>]*>([\s\S]*?)<\/style>/gi)].map((m) => m[1]),
    ...[...html.matchAll(/\sstyle\s*=\s*(?:"([^"]*)"|'([^']*)')/gi)].map((m) => m[1] ?? m[2]),
  ].join(";");
  return /(?:^|[\s;{])(?:color|background(?:-color)?)\s*:/i.test(styles);
}
// The page an HTML artifact is shown as, and whether it is dark. Nova's base comes first in the head with no
// specificity, so any rule of the page's own wins. A page with no colours of its own wears the app's theme (`dark`)
// whole; one coloured for a light page keeps a light surface under its ink in either theme; one with dark styles of its
// own sits on the surface the computer's setting (`system`) picks, since its prefers-color-scheme follows that.
function artifact(html, dark, system = dark) {
  const own = coloured(html);
  const mode = (!own ? dark : darkAware(html) && system) ? "dark" : "light";
  const s = SURFACES[mode];
  // The browser's 8px body margin set a page against the pane's divider: 24px each side, unless the page sets its own.
  let base = `:where(:root){color-scheme:${mode};background:${s.bg};color:${s.fg}}:where(body){margin:16px 24px}`;
  if (!own)
    base +=
      ':where(body){font:14px/1.55 system-ui,-apple-system,"Segoe UI",sans-serif}' +
      `:where(a){color:${s.link}}:where(table){border-collapse:collapse}` +
      `:where(th,td){border:1px solid ${s.line};padding:4px 8px;text-align:left}` +
      `:where(pre,code){font-family:ui-monospace,Menlo,Consolas,monospace;background:${s.code};border-radius:4px}` +
      ":where(code){padding:1px 4px}:where(pre){padding:10px 12px;overflow:auto}:where(pre code){padding:0}" +
      `:where(hr){border:0;border-top:1px solid ${s.line}}:where(small,figcaption,caption){color:${s.muted}}`;
  const tag = "<style data-nova-base>" + base + "</style>";
  const page = /<head(?:\s[^>]*)?>/i.test(html)
    ? html.replace(/<head(?:\s[^>]*)?>/i, (m) => m + tag)
    : /<html(?:\s[^>]*)?>/i.test(html)
      ? html.replace(/<html(?:\s[^>]*)?>/i, (m) => m + "<head>" + tag + "</head>")
      : "<!doctype html><html><head>" + tag + "</head><body>" + html + "</body></html>";
  return { html: page, dark: mode === "dark" };
}
// A failed load the Browser shows in the page's place: the page's own frame, never a load the next navigation replaced
// (-3) or a frame inside the page.
function previewDisplayUrl(raw) {
  const url = URL.parse(raw);
  return url && (url.protocol === "http:" || url.protocol === "https:") ? url.origin + url.pathname : null;
}

// Sign-in pages that ask for a passkey or security key. The preview is a sandbox that denies every permission and has no
// passkey prompt, so such a page waits forever; the person finishes it in their own browser, where their passkeys live.
const SIGN_IN_HOSTS = new Set(["accounts.google.com", "appleid.apple.com", "login.microsoftonline.com"]);
function needsOwnBrowser(raw) {
  const url = URL.parse(String(raw || ""));
  if (!url || url.protocol !== "https:") return false;
  if (url.hostname === "github.com") return /^\/(login|session|sessions)(\/|$)/.test(url.pathname);
  return SIGN_IN_HOSTS.has(url.hostname);
}

function failure(code, description, url, mainFrame) {
  if (!mainFrame || code === -3) return null;
  return { url: String(url || ""), description: String(description || "The page did not load") };
}

// Which page of the preview the engine knows: a number that moves on with every new page, address and close, and
// whether the engine recorded the page now shown. A look is answered only for that page, asked about it, so nothing of a
// page the engine never recorded (its state update failed or has not landed) reaches an agent.
function pages() {
  let now = 0;
  let told = -1;
  return {
    get now() {
      return now;
    },
    move: () => ++now,
    told(gen, ok) {
      if (gen === now) told = ok ? gen : -1;
    },
    check(gen) {
      if (gen !== now) throw Error("The preview changed while it was inspected");
      if (told !== now) throw Error("The preview's page was not recorded; nothing of it is shared");
    },
  };
}

// What a session lets a page do. `app` is the app's own page, the one the main window loads, and only a session given it
// grants anything: that page may write to the clipboard, and its top frame may take the screen to expand an artifact.
// Every other permission, page and frame is denied, the build preview's included.
function permits(permission, details, app) {
  if (!app) return false;
  const url = String(details?.requestingUrl || "").split(/[?#]/)[0];
  if (url !== app || details?.isMainFrame !== true) return false;
  return permission === "clipboard-sanitized-write" || permission === "fullscreen";
}

// The plugin-enabled view admits only this document and Chromium's PDF viewer resources.
// Ordinary web and artifact previews have no plugins.
const PDF_VIEWER = "chrome-extension://mhjfbmdgcfjbbpaeojofohoefgiehjai/";
function admits(url, target, pdf) {
  if (url === target) return true;
  if (pdf) return url.startsWith(PDF_VIEWER) || url.startsWith("chrome://resources/");
  return /^https?:/.test(url) || /^(blob|data):/.test(url);
}

// A PDF for the preview view, which Chromium's viewer reads only from a file: a new folder only this user can read
// holding a file made new (as writePage), at most 8 MiB (what the engine reads whole) and a PDF by its first bytes. The
// file keeps its name, so the viewer's bar says which document it is.
const DOCUMENT_MAX = 8 * 1024 * 1024;
async function writeDocument(bytes, root = tmpdir(), name = "") {
  const head = bytes instanceof Uint8Array ? Buffer.from(bytes.subarray(0, 5)).toString("latin1") : "";
  if (head !== "%PDF-" || bytes.length > DOCUMENT_MAX) throw Error("Not a PDF");
  const file = join(await mkdtemp(join(root, "doc-")), /^[\w .()-]{1,80}\.pdf$/i.test(name) ? name : "document.pdf");
  await writeFile(file, bytes, { flag: "wx", mode: 0o600 });
  return file;
}

// A file of a thread opened by the system's own app, or shown in its folder (`reveal`). Only the engine names the
// file (`file_locate`: inside the thread's folder or the chosen project, never a secret, never a copy of another
// computer's thread) and says whether its app may open it: a program, a script or a shortcut is only shown.
async function systemOpen(spec, reveal, request, shell) {
  const path = spec?.path;
  if (typeof path !== "string" || !path) throw Error("Missing path");
  const found = await request("file_locate", { thread: spec.thread, project: spec.project, path });
  if (reveal) return shell.showItemInFolder(found.path);
  if (found.opens !== true) throw Error("Nova never opens a program or a script: it shows it in its folder instead");
  return checkedFile(found, () => openDocument(shell, found.path));
}

async function openDocument(shell, path) {
  const failed = await shell.openPath(path);
  if (failed) throw Error(failed);
}

async function checkedFile(found, dispatch) {
  // shell.openPath takes a name, not a descriptor. Recheck synchronously up to dispatch, keeping
  // the handle open through the call. The OS still controls how the receiving app resolves the name.
  const changed = Error("The file changed. Show it in its folder instead.");
  let fd;
  try {
    if (realpathSync.native(found.path) !== found.path) throw changed;
    fd = openSync(found.path, constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK);
    const stat = fstatSync(fd, { bigint: true });
    const bundle = process.platform === "darwin" && found.opens === false && /\.app$/i.test(found.path) && stat.isDirectory();
    if ((!stat.isFile() && !bundle) || Number(stat.size) !== found.size ||
        (found.opens && process.platform !== "win32" && (stat.mode & 0o111n)))
      throw changed;
    if (found.modified !== null && Number(stat.mtimeMs) !== found.modified) throw changed;
    if (found.opens) {
      const head = Buffer.alloc(Math.min(found.size, 8192));
      if (readSync(fd, head, 0, head.length, 0) !== head.length || createHash("sha256").update(head).digest("hex") !== found.probe)
        throw changed;
    }
    const current = lstatSync(found.path, { bigint: true });
    if (current.dev !== stat.dev || current.ino !== stat.ino || current.ctimeNs !== stat.ctimeNs ||
        current.mode !== stat.mode || realpathSync.native(found.path) !== found.path) throw changed;
  } catch {
    if (fd !== undefined) closeSync(fd);
    throw changed;
  }
  try {
    return await dispatch();
  } finally {
    closeSync(fd);
  }
}

// Rust returns ordinary drive paths. Only accept an expanded 8.3 component when both names
// identify the same entry without following a junction or symlink.
function outputPaths(file, platform = process.platform, real = realpathSync.native, stat = lstatSync) {
  const windows = platform === "win32";
  const paths = windows ? win32 : posix;
  const outside = Error("Outside the output folder");
  const plain = (name) => {
    if (windows) {
      name = name.replace(/^\\\\\?\\/, "");
      if (!/^[a-z]:\\/i.test(name)) throw outside;
    }
    if (!paths.isAbsolute(name) || name.split(/[\\/]/).includes("..")) throw outside;
    return name;
  };
  const checked = (input) => {
    const name = plain(input);
    const resolved = plain(real(name));
    if (name === resolved) return resolved;
    if (!windows) throw outside;
    const parts = name.split("\\"), actual = resolved.split("\\");
    if (parts.length !== actual.length) throw outside;
    for (let i = 0; i < parts.length; i++) {
      if (parts[i].toLowerCase() === actual[i].toLowerCase()) continue;
      if (!/~\d+(?:\.[^.]+)?$/.test(parts[i])) throw outside;
      const entry = (names) => stat(names.slice(0, i + 1).join("\\"), { bigint: true });
      const a = entry(parts), b = entry(actual);
      if (a.isSymbolicLink() || b.isSymbolicLink() || !a.ino || a.dev !== b.dev || a.ino !== b.ino) throw outside;
    }
    return resolved;
  };
  const root = checked(file.root), path = checked(file.path);
  const below = paths.relative(root, path);
  if (!below || paths.isAbsolute(below) || /^\.\.(?:[\\/]|$)/.test(below)) throw outside;
  return { ...file, root, path };
}

// Only stored ids cross IPC. Resolve afresh even after a system chooser or app lookup.
async function outputAction(ref, action, app, request, os) {
  const resolve = async () => outputPaths(await request("output_file", ref));
  let file = await resolve();
  const { path } = file;
  const policy = async () => os.policy([file.root, ...await os.roots()]);
  const handlers = async () => {
    const rows = await os.apps(path).catch(() => []);
    const allowed = await policy();
    const unique = new Map();
    for (const { id, name } of rows) if (allowed(id)) unique.set(id, name);
    const names = [...unique.values()];
    return [...unique].map(([id, name]) => ({
      id, name: names.indexOf(name) === names.lastIndexOf(name) ? name : name + " (" + id + ")",
    }));
  };
  let allowed;
  if (action === "with") {
    if (file.opens !== true) throw Error("Cannot open this file");
    if (app === undefined) {
      app = await os.choose(path);
      if (!app) return;
    } else if (!(await handlers()).some(({ id }) => id === app)) throw Error("Unknown application");
    allowed = await policy();
    file = await resolve();
    if (file.path !== path || file.opens !== true) throw Error("The file changed");
  }
  return checkedFile(file, () => {
    switch (action) {
      case "open":
        if (file.opens === true) return openDocument(os.shell, path);
        return os.shell.showItemInFolder(path);
      case "show": return os.shell.showItemInFolder(path);
      case "apps": return file.opens === true ? handlers() : [];
      case "with":
        if (!allowed(app)) throw Error("Application outside the allowed folders");
        return os.openWith(path, app);
      case "path": return os.clipboard.writeText(path);
      case "copy":
        if (os.platform === "darwin") return os.clipboard.writeBuffer("public.file-url", Buffer.from(pathToFileURL(path).href));
        if (os.platform === "win32") return os.copyFile(path);
        break;
      case "look":
        if (os.platform === "darwin") return os.win.previewFile(path);
        if (os.platform === "win32") return file.stored ? { stored: true } : { path };
        break;
      case "share":
        if (os.platform === "darwin") return os.share(path);
    }
    throw Error("Unsupported file action");
  });
}

// An artifact's page for the system browser: a new folder only this user can read (mkdtemp makes it 0700) holding a
// file made new (`wx` never opens one already there, a link included), so no other process can plant or read it.
const PAGE_MAX = 32 * 1024 * 1024;
async function writePage(html, root = tmpdir()) {
  if (typeof html !== "string" || Buffer.byteLength(html, "utf8") > PAGE_MAX) throw Error("Not a page");
  const file = join(await mkdtemp(join(root, "page-")), "page.html");
  await writeFile(file, html, { flag: "wx", mode: 0o600 });
  return file;
}

// Closing a tab must detach its native view immediately, even while Chromium is clearing storage.
function previewQueue(load, close) {
  let shown = Promise.resolve(), generation = 0;
  return (spec) => {
    if (!spec) {
      generation++;
      return close();
    }
    const at = generation;
    const current = () => at === generation;
    shown = shown.catch(() => {}).then(() => current() && load(spec, current));
    return shown;
  };
}

module.exports = {
  previewQueue,
  VIEWPORTS, fit, ring, level, snapshot, artifact, SURFACES, permits, writePage, failure, pages, previewDisplayUrl, needsOwnBrowser,
  admits, writeDocument, systemOpen, outputAction, outputPaths,
};
