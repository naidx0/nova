// The phone page starts here. It gives the app's own code the `window.nova` it calls, over the link to one computer
// (link.ts), then draws the app. A scanned code is read from the address and taken out of it at once.
import init, { device_key, read_code, Remote } from "./dist/seq_remote.js";
import { Link, type LinkState, type Wire } from "./link";
import { codeIn, current, deviceKey, deviceName, introduce, remember, saved, use, type Computer } from "./store";

const ready = init();
const scanned = location.hash.length > 1 ? codeIn(location.hash) : "";
const pasted = history.state?.pasted;
if (scanned) history.replaceState(null, "", location.pathname);

/** The computer a code names, with the one-time secret that lets this device in. */
export async function pairing(text: string) {
  await ready;
  const { secret, host, relay } = JSON.parse(read_code(codeIn(text)));
  return { computer: { host, relay: relay ?? null, name: "" } as Computer, secret: secret as string };
}

export type Session = { computer?: Computer; link?: Link; bad?: string };
export function connect(computer: Computer, secret?: string) {
  use(computer.host);
  const confirm = !!secret && (pasted !== computer.host || saved().computers.length > 0);
  const link = new Link(async () => {
    await ready;
    const wire = await Remote.connect(deviceKey(device_key), computer.host, computer.relay ?? undefined, deviceName(), secret) as Wire;
    // The code is spent once it lets this device in; its key opens every later connection.
    secret = undefined;
    return wire;
  }, welcome => {
    link.others = [];
    const seen = new Set([computer.host]);
    for (const peer of (welcome.roster?.computers ?? []).slice(0, 16)) {
      if (!/^[a-f0-9]{64}$/.test(peer.host) || seen.has(peer.host) || typeof peer.name !== "string") continue;
      seen.add(peer.host);
      const other = introduce({ host: peer.host as string, relay: null, name: peer.name.slice(0, 40) as string });
      if (!other) continue;
      link.others.push({ ...other, open: () => new Link(async () =>
        Remote.connect(deviceKey(device_key), other.host, undefined, deviceName(), undefined)) });
    }
    remember({ ...computer, name: welcome.host });
  }, confirm);
  const none = () => Promise.reject(new Error("Do this on the computer."));
  window.nova = {
    platform: "web",
    call: link.call,
    listen: link.listen,
    openExternal: async (url: string) => void window.open(url, "_blank", "noopener"),
    clipboardImage: async () => null,
    filePath: () => "",
    saveImage: none,
    roomLink: async () => undefined,
    folder: none,
    openHtml: none,
    previewDocument: none,
    outputAction: none,
    openFile: none,
    showFile: none,
    googleSignin: none,
    cancelGoogle: async () => {},
    preview: async () => {},
    teachControl: none,
  };
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") void link.check();
  });
  window.addEventListener("online", () => void link.check());
  void link.run();
  return link;
}
export type { LinkState };

async function start() {
  let session: Session = {};
  if (scanned) {
    try {
      const { computer, secret } = await pairing(scanned);
      session = { computer, link: connect(computer, secret) };
    } catch {
      session = { bad: "That code is damaged. Show a new one on the computer and scan it again." };
    }
  } else {
    const computer = current();
    if (computer) session = { computer, link: connect(computer) };
  }
  const { mount } = await (session.link ? import("./app") : import("./welcome"));
  mount(session);
}
void start();
