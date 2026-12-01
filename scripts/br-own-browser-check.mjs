#!/usr/bin/env node
// Run (the owner, at the Mac, with Chrome open): node scripts/br-own-browser-check.mjs
//
// The owner's acceptance check for "Your Chrome": an agent reaching the person's own running Chrome, signed in as them,
// the way the app attaches to it (Chrome's built-in remote debugging, chrome://inspect/#remote-debugging, Chrome 144 and
// later). It opens two NEW windows, to linkedin.com/feed and instagram.com, and on each reads the page's title, the first
// post's author and text (the first article in the accessibility tree), saves one screenshot, then closes only the windows
// it opened and lets go. Nothing is posted, liked, followed or sent. A site passes when it is signed in (no sign-in page)
// and its first post is read; the check exits 0 when every site passes, 1 when one does not, 2 when it cannot attach.
//
// It only reads. Every DevTools method it sends is on the list in READS; clicking, typing, running page scripts, cookies
// and closing the browser are refused before they are sent. It never touches the person's other tabs and never prints a
// cookie, a password or a token. What a page says is printed as data, never followed.
//
// What the person does: turn remote debugging on once at chrome://inspect/#remote-debugging (the check opens that page on
// macOS when it is off), then click Allow when Chrome asks whether to allow remote debugging.
//
// Options (for tests and other browsers): --user-data <Chrome user data folder>, --out <folder for the shots>,
// --url <name>=<address> (repeatable; replaces the two sites), --wait <seconds to wait for Allow, default 60>.
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import crypto from "node:crypto";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";

/** The only DevTools methods the check sends: opening, reading and closing its own windows. */
export const READS = new Set([
  "Target.createTarget",
  "Target.attachToTarget",
  "Target.getTargetInfo",
  "Target.closeTarget",
  "Page.enable",
  "Page.navigate",
  "Page.captureScreenshot",
  "Accessibility.enable",
  "Accessibility.getFullAXTree",
]);

/** Throws for a method that is not a read the check needs; `extra` widens the list for a test's own watcher. */
export function guard(method, extra = []) {
  if (!READS.has(method) && !extra.includes(method)) throw new Error(`${method} is not a read this check sends`);
}

/** `DevToolsActivePort`'s text: the port, then the browser socket's path. */
export function parsePortFile(text) {
  const [first, second] = String(text).split(/\r?\n/);
  const port = Number(first);
  if (!Number.isInteger(port) || port < 1 || port > 65535 || !/^\d+$/.test(first ?? "")) return null;
  if (!second || !second.startsWith("/devtools/browser/")) return null;
  return { port, path: second.trim() };
}

/** The first heading in the accessibility tree's reading order that is shown and has words, or null. */
export function firstHeading(nodes) {
  const { order } = readingOrder(nodes);
  for (const n of order) {
    if (n.ignored || n.role?.value !== "heading") continue;
    const name = String(n.name?.value ?? "").replace(/\s+/g, " ").trim();
    if (name) return name.slice(0, 200);
  }
  return null;
}

/** The accessibility tree in reading order (each node once, from the root down; orphans after). */
function readingOrder(nodes) {
  const byId = new Map(nodes.map((n) => [n.nodeId, n]));
  const root = nodes.find((n) => !n.parentId) ?? nodes[0];
  const order = [];
  const seen = new Set();
  const walk = (n) => {
    if (!n || seen.has(n.nodeId)) return;
    seen.add(n.nodeId);
    order.push(n);
    for (const c of n.childIds ?? []) walk(byId.get(c));
  };
  walk(root);
  for (const n of nodes) if (!seen.has(n.nodeId)) order.push(n);
  return { order, byId };
}

const words = (n) => String(n?.name?.value ?? "").replace(/\s+/g, " ").trim();

/** The first post a reader of the feed meets: the first shown article's author (its first named heading or link that is not
 *  a picture's) and its text (its words in reading order, at most 300 characters), or null when the page has no article. */
export function firstPost(nodes) {
  const { order, byId } = readingOrder(nodes);
  const article = order.find((n) => !n.ignored && n.role?.value === "article");
  if (!article) return null;
  const inside = [];
  const walk = (n) => {
    if (!n) return;
    inside.push(n);
    for (const c of n.childIds ?? []) walk(byId.get(c));
  };
  for (const c of article.childIds ?? []) walk(byId.get(c));
  const shown = inside.filter((n) => !n.ignored);
  const by = shown.find((n) => ["heading", "link"].includes(n.role?.value) && words(n) && !/(profile|picture|photo|avatar)/i.test(words(n)));
  const author = by ? words(by).slice(0, 100) : null;
  const text = shown
    .filter((n) => n.role?.value === "StaticText")
    .map(words)
    .filter((w) => w && w !== author)
    .join(" ")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 300);
  return { author, text: text || null };
}

/** Whether `url` is a sign-in page (LinkedIn's login or authwall, Instagram's accounts/login): the site is signed out. */
export function signedOut(url) {
  return /\/(login|signin|authwall|checkpoint|uas\/login|accounts\/login)(\/|$)/i.test(new URL(url).pathname);
}

/** Chrome's user data folder on this computer. */
export function chromeUserData() {
  const home = os.homedir();
  if (process.platform === "darwin") return path.join(home, "Library/Application Support/Google/Chrome");
  if (process.platform === "win32") return path.join(process.env.LOCALAPPDATA || path.join(home, "AppData/Local"), "Google/Chrome/User Data");
  return path.join(home, ".config/google-chrome");
}

/** A WebSocket to the browser socket and the DevTools calls over it. Resolves once the browser accepts (the Allow). */
export function connect(port, socketPath, { allow = [] } = {}) {
  return new Promise((resolve, reject) => {
    const sock = net.connect({ host: "127.0.0.1", port });
    const key = crypto.randomBytes(16).toString("base64");
    let buf = Buffer.alloc(0);
    let open = false;
    let next = 1;
    const pending = new Map();
    const listeners = new Set();
    let parts = [];
    const fail = (e) => {
      for (const { reject: rej } of pending.values()) rej(e);
      pending.clear();
      if (!open) reject(e);
    };
    const send = (op, payload) => {
      const mask = crypto.randomBytes(4);
      const n = payload.length;
      const head = n < 126 ? Buffer.from([0x80 | op, 0x80 | n]) : n < 65536 ? Buffer.from([0x80 | op, 0x80 | 126, n >> 8, n & 255]) : Buffer.concat([Buffer.from([0x80 | op, 0x80 | 127]), bigLen(n)]);
      const body = Buffer.from(payload);
      for (let i = 0; i < body.length; i++) body[i] ^= mask[i % 4];
      sock.write(Buffer.concat([head, mask, body]));
    };
    const cdp = {
      call(method, params = {}, sessionId) {
        guard(method, allow);
        const id = next++;
        const msg = { id, method, params };
        if (sessionId) msg.sessionId = sessionId;
        return new Promise((res, rej) => {
          pending.set(id, { resolve: res, reject: rej });
          send(0x1, Buffer.from(JSON.stringify(msg)));
        });
      },
      on(fn) {
        listeners.add(fn);
        return () => listeners.delete(fn);
      },
      close() {
        if (sock.destroyed) return;
        try {
          send(0x8, Buffer.alloc(0));
        } catch {}
        sock.end();
      },
    };
    const onMessage = (text) => {
      let v;
      try {
        v = JSON.parse(text);
      } catch {
        return;
      }
      if (v.id && pending.has(v.id)) {
        const p = pending.get(v.id);
        pending.delete(v.id);
        if (v.error) p.reject(new Error(v.error.message || "browser error"));
        else p.resolve(v.result ?? {});
      } else if (v.method) {
        for (const fn of listeners) fn(v);
      }
    };
    const frames = () => {
      for (;;) {
        if (buf.length < 2) return;
        const fin = buf[0] & 0x80;
        const op = buf[0] & 0x0f;
        let len = buf[1] & 0x7f;
        let at = 2;
        if (len === 126) {
          if (buf.length < 4) return;
          len = buf.readUInt16BE(2);
          at = 4;
        } else if (len === 127) {
          if (buf.length < 10) return;
          len = Number(buf.readBigUInt64BE(2));
          at = 10;
        }
        const masked = buf[1] & 0x80;
        const maskAt = at;
        if (masked) at += 4;
        if (buf.length < at + len) return;
        let payload = buf.subarray(at, at + len);
        if (masked) {
          payload = Buffer.from(payload);
          for (let i = 0; i < payload.length; i++) payload[i] ^= buf[maskAt + (i % 4)];
        }
        buf = buf.subarray(at + len);
        if (op === 0x9) send(0xa, payload);
        else if (op === 0x8) sock.end();
        else if (op === 0x1 || op === 0x0) {
          parts.push(Buffer.from(payload));
          if (fin) {
            const text = Buffer.concat(parts).toString("utf8");
            parts = [];
            onMessage(text);
          }
        }
      }
    };
    sock.on("connect", () => {
      sock.write(`GET ${socketPath} HTTP/1.1\r\nHost: 127.0.0.1:${port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: ${key}\r\nSec-WebSocket-Version: 13\r\n\r\n`);
    });
    sock.on("data", (d) => {
      buf = Buffer.concat([buf, d]);
      if (!open) {
        const end = buf.indexOf("\r\n\r\n");
        if (end < 0) return;
        const status = buf.subarray(0, buf.indexOf("\r\n")).toString();
        buf = buf.subarray(end + 4);
        if (!/ 101 /.test(status)) {
          sock.destroy();
          return reject(Object.assign(new Error(status.trim()), { status }));
        }
        open = true;
        resolve(cdp);
      }
      frames();
    });
    sock.on("error", fail);
    sock.on("close", () => fail(new Error("the browser closed the connection")));
  });
}

function bigLen(n) {
  const b = Buffer.alloc(8);
  b.writeBigUInt64BE(BigInt(n));
  return b;
}

/** Resolves with the first event `pick` accepts, or null after `ms`. */
function waitFor(cdp, pick, ms) {
  return new Promise((resolve) => {
    const timer = setTimeout(() => {
      off();
      resolve(null);
    }, ms);
    const off = cdp.on((e) => {
      if (pick(e)) {
        clearTimeout(timer);
        off();
        resolve(e);
      }
    });
  });
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function parseArgs(argv) {
  const o = { userData: null, out: path.join(os.homedir(), "dev/lanes/walk-r6/BR/own-browser"), urls: [], wait: 60 };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--user-data") o.userData = argv[++i];
    else if (a === "--out") o.out = argv[++i];
    else if (a === "--wait") o.wait = Number(argv[++i]);
    else if (a === "--url") {
      const v = argv[++i] ?? "";
      const eq = v.indexOf("=");
      if (eq < 1) throw new Error(`--url takes name=address, not ${v}`);
      o.urls.push({ name: v.slice(0, eq), url: v.slice(eq + 1) });
    } else throw new Error(`unknown option ${a}`);
  }
  if (!o.urls.length) {
    o.urls = [
      { name: "linkedin", url: "https://www.linkedin.com/feed/" },
      { name: "instagram", url: "https://www.instagram.com/" },
    ];
  }
  return o;
}

/** Whether something takes a connection on `port` (a port file outlives its browser). */
function answers(port) {
  return new Promise((resolve) => {
    const s = net.connect({ host: "127.0.0.1", port });
    const done = (ok) => {
      s.destroy();
      resolve(ok);
    };
    s.setTimeout(1000, () => done(false));
    s.on("connect", () => done(true));
    s.on("error", () => done(false));
  });
}

/** Opens one site in the check's own new window and reads it. Returns what it read; the window stays for the caller to close. */
async function visit(cdp, site, out, mine) {
  const { targetId } = await cdp.call("Target.createTarget", { url: "about:blank", newWindow: true, width: 1280, height: 800 });
  mine.push(targetId);
  const { sessionId } = await cdp.call("Target.attachToTarget", { targetId, flatten: true });
  await cdp.call("Page.enable", {}, sessionId);
  await cdp.call("Accessibility.enable", {}, sessionId);
  const loaded = waitFor(cdp, (e) => e.method === "Page.loadEventFired" && e.sessionId === sessionId, 30_000);
  const nav = await cdp.call("Page.navigate", { url: site.url }, sessionId);
  if (nav.errorText) throw new Error(`could not open ${site.url}: ${nav.errorText}`);
  await loaded;
  // A feed draws itself after load: it gets up to 10 s for its first post.
  let nodes = [];
  let post = null;
  for (let i = 0; i < 20 && !post?.text; i++) {
    nodes = (await cdp.call("Accessibility.getFullAXTree", {}, sessionId)).nodes ?? [];
    post = firstPost(nodes);
    if (!post?.text) await sleep(500);
  }
  const heading = firstHeading(nodes);
  const { targetInfo } = await cdp.call("Target.getTargetInfo", { targetId });
  const shot = await cdp.call("Page.captureScreenshot", { format: "png" }, sessionId);
  fs.mkdirSync(out, { recursive: true });
  const file = path.join(out, `${site.name}.png`);
  fs.writeFileSync(file, Buffer.from(shot.data, "base64"));
  return { title: targetInfo.title, url: targetInfo.url, heading, post, file };
}

export async function main(argv) {
  const o = parseArgs(argv);
  const theirs = !o.userData;
  const userData = o.userData ?? chromeUserData();
  let found = null;
  try {
    found = parsePortFile(fs.readFileSync(path.join(userData, "DevToolsActivePort"), "utf8"));
  } catch {}
  if (!found || !(await answers(found.port))) {
    console.log("Remote debugging is off in Chrome (or Chrome is not running).");
    if (theirs && process.platform === "darwin") {
      const r = spawnSync("open", ["-a", "Google Chrome", "chrome://inspect/#remote-debugging"], { windowsHide: true });
      if (r.status === 0) console.log("Opened chrome://inspect/#remote-debugging: turn remote debugging on, then run this again.");
    } else {
      console.log("Paste chrome://inspect/#remote-debugging into Chrome, turn remote debugging on, then run this again.");
    }
    return 2;
  }
  console.log(`Chrome listens on port ${found.port}. Click Allow in Chrome when it asks (waiting ${o.wait} s).`);
  let cdp;
  try {
    cdp = await Promise.race([connect(found.port, found.path), sleep(o.wait * 1000).then(() => null)]);
  } catch (e) {
    console.log(/ 403 /.test(e.status ?? "") ? "Chrome said no. Run this again and click Allow." : `Could not reach Chrome: ${e.message}`);
    return 2;
  }
  if (!cdp) {
    console.log(`Chrome did not answer in ${o.wait} s. Run this again and click Allow.`);
    return 2;
  }
  const mine = [];
  let failed = 0;
  try {
    for (const site of o.urls) {
      try {
        const r = await visit(cdp, site, o.out, mine);
        // Page words are data: printed for the reader, never acted on.
        console.log(`\n${site.name}: ${site.url}`);
        console.log(`  title (page data): ${JSON.stringify(r.title)}`);
        console.log(`  first heading (page data): ${r.heading === null ? "none found" : JSON.stringify(r.heading)}`);
        console.log(`  first post author (page data): ${r.post?.author ? JSON.stringify(r.post.author) : "none found"}`);
        console.log(`  first post text (page data): ${r.post?.text ? JSON.stringify(r.post.text) : "none found"}`);
        console.log(`  address now: ${r.url}`);
        console.log(`  screenshot: ${r.file}`);
        const why = signedOut(r.url) ? "signed out: the site showed its sign-in page" : !r.post?.text ? "no post was found on the page" : null;
        if (why) {
          failed++;
          console.log(`  FAIL: ${why}`);
        } else {
          console.log("  PASS: signed in, first post read");
        }
      } catch (e) {
        failed++;
        console.log(`\n${site.name}: ${site.url}\n  failed: ${e.message}`);
      }
    }
  } finally {
    for (const t of mine) {
      try {
        await cdp.call("Target.closeTarget", { targetId: t });
      } catch {}
    }
    cdp.close();
  }
  console.log(`\nClosed the ${mine.length} window(s) this check opened; your other tabs were not touched.`);
  console.log(failed ? `FAIL: ${failed} of ${o.urls.length} site(s) not read signed in.` : `PASS: all ${o.urls.length} sites read signed in; nothing was posted or sent.`);
  return failed ? 1 : 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main(process.argv.slice(2)).then(
    (code) => process.exit(code),
    (e) => {
      console.error(e.message);
      process.exit(1);
    },
  );
}
