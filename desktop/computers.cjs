// Windows onto the person's other computers. Each is the same page as this computer's own window, over a connection of
// its own: the background host (crates/seq-bridge/src/computers.rs) passes its calls to that computer unchanged and
// says when the link is online, away or refused. Nothing that computer sends is kept here: its page's storage is in
// memory and ends with the window.
const DROPPED = "The connection dropped. Check the thread before you send it again.";
// A picture goes in parts small enough that a slow link still carries what the person types in between.
const PART = 512 * 1024;
// URL normalizes short IPv4 and mapped IPv6 addresses before this check.
const LOOPBACK = /^(?:(?:.*\.)?localhost\.?|127(?:\.\d+){3}|0\.0\.0\.0|\[::(?:1|ffff:7f[0-9a-f]{2}:[0-9a-f]+)?\])$/i;

const off = (why) => (at) => {
  throw Error(why.replaceAll("{name}", at.name));
};
const FILE = off("That file is on {name}. Open it there.");
const PAGE = "Nova shows pages, PDFs and previews of {name} only on {name} itself.";

// What each native call does in a window onto another computer: `fn` is what this computer's own window gets. A call
// with no line here is refused.
const there = {
  rpc: (at, _, method, params) => {
    if (typeof method !== "string" || method.startsWith("host.")) throw Error("Unexpected method");
    return at.request(method, params);
  },
  // The clipboard, the browser and the notification centre in front of the person are this computer's.
  clipboardImage: (_, fn) => fn(),
  connectCheck: (_, fn, host) => fn(host),
  notify: (at, _, notice) => at.notices.show({ ...notice, title: at.name + ": " + String(notice?.title ?? "") }),
  openExternal: (at, fn, url) =>
    LOOPBACK.test(new URL(url).hostname) ? off("That address is on {name}. Open it there.")(at) : fn(url),
  saveImage: async (at, _, bytes) => {
    if (!(bytes instanceof Uint8Array) || !bytes.length) throw Error("Use a PNG, JPEG, GIF or WebP image.");
    const all = Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    let name;
    for (let i = 0; i < all.length; i += PART)
      name = await at.request("picture_save", {
        name, at: i, data: all.subarray(i, i + PART).toString("base64"), done: i + PART >= all.length,
      });
    return name;
  },
  // Links this computer was opened with are for its own window.
  roomLink: () => undefined,
  connectLink: () => undefined,
  cancelGoogle: () => undefined,
  previewConsole: () => [],
  preview: (at, _, spec) => {
    if (!spec) return;
    if (spec.html != null || spec.doc != null) return off(PAGE)(at);
    at.tell({ topic: "preview.failed", url: String(spec.url ?? ""), description: PAGE.replaceAll("{name}", at.name) });
  },
  previewDocument: off(PAGE),
  openHtml: off(PAGE),
  teachControl: off("Teach records the preview on {name} itself."),
  outputAction: FILE,
  openFile: FILE,
  showFile: FILE,
  folder: off("The folder picker shows this computer's folders. Open the folder in Nova on {name} first, then it is listed here."),
  googleSignin: off("Sign in with Google in Nova on {name} itself."),
};

/**
 * `dial(key)` gives the loopback socket for one computer, `list()` the known ones, `frame(computer)` a window like the
 * app's own, `load(win)` its page, `connection()` what it calls over, `notifier(window, open)` its OS notifications.
 */
function computers({ dial, list, frame, connection, notifier, load }) {
  const open = new Map();
  const of = (contents) => [...open.values()].find((at) => at.win.webContents === contents);

  function front({ win }) {
    if (win.isMinimized()) win.restore();
    win.show();
    win.focus();
  }

  async function connect(at, key) {
    let first;
    const ready = new Promise((ok, no) => (first = { ok, no }));
    // Nobody may be asking yet when it is refused.
    ready.catch(() => {});
    let state = "connecting";
    let why = "";
    at.request = async (method, params) => {
      if (state === "connecting") await ready;
      if (state !== "online") throw Error(why);
      return at.link.request(method, params);
    };
    // `offline` until `online` again. What was on its way is lost and said so: the host never sends it again.
    const lose = (next, said) => {
      const was = state;
      if (was === "refused") return;
      why = said;
      at.link.drop(DROPPED);
      if (next === "refused" || was !== "connecting") state = next;
      if (next === "refused") first.no(Error(said));
      at.lost = { topic: "offline", payload: { why: said } };
      at.tell(at.lost);
    };
    at.refused = () => state === "refused";
    at.link.link = (news) => {
      if (news.at === "away")
        lose("away", at.name + " is not connected right now. Nova keeps trying. " + String(news.why ?? ""));
      else if (news.at === "refused") lose("refused", String(news.why ?? ""));
      else if (news.at === "online") {
        state = "online";
        first.ok();
        // Only a window that was told it is offline has something to read again.
        if (at.lost) at.tell({ topic: "online" });
        at.lost = undefined;
      }
    };
    const gone = () => lose("refused", "Nova stopped on this computer. Close this window and open it again.");
    try {
      const socket = await dial(key);
      if (at.win.isDestroyed()) return socket.terminate();
      at.link.open(socket);
      socket.on("error", gone).on("close", gone);
      socket.resume();
    } catch {
      gone();
    }
  }

  return {
    of,
    there,
    async open(key) {
      const known = (await list()).find((c) => c.key === key);
      if (!known) throw Error("That computer is not in your list any more.");
      const before = open.get(key);
      if (before && !before.refused()) return front(before);
      before?.win.destroy();
      const at = { name: known.name, link: connection(), win: frame(known) };
      at.tell = (event) => {
        if (!at.win.isDestroyed()) at.win.webContents.send("event", event);
      };
      at.link.event = at.tell;
      at.notices = notifier(() => at.win, (page, thread) => {
        front(at);
        at.tell({ topic: "notice", payload: { page, thread } });
      });
      open.set(key, at);
      at.win.on("focus", () => at.notices.clear());
      at.win.on("closed", () => {
        if (open.get(key) === at) open.delete(key);
        at.notices.clear();
        at.link.end();
      });
      at.win.webContents.on("render-process-gone", () => at.win.destroy());
      void connect(at, key);
      await load(at.win);
      if (at.win.isDestroyed()) return;
      // What went wrong before the page was there to hear it.
      if (at.lost) at.tell(at.lost);
      at.win.show();
    },
    /** This computer's own window closed, and Nova with it. */
    close() {
      for (const at of [...open.values()]) at.win.destroy();
    },
  };
}

module.exports = { computers };
