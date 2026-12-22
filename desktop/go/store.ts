// What this device remembers: its own key and the computers it is paired with. It stays in this browser. The key is
// what a computer knows the device by, so losing it only means scanning a code again.
export type Computer = { host: string; relay: string | null; name: string };
type Saved = { key?: string; computers: Computer[]; current?: string; forgotten?: string[] };

const read = (): Saved => {
  try {
    const s = JSON.parse(localStorage.getItem("nova-go") || "{}");
    return { ...s, computers: Array.isArray(s.computers) ? s.computers : [] };
  } catch {
    return { computers: [] };
  }
};
const write = (s: Saved) => localStorage.setItem("nova-go", JSON.stringify(s));

export const saved = read;

// Thread ids and folders belong to one computer, so what is kept about them does too: a draft never shows, or is sent,
// on another one. Set once, when the page connects.
let at = "";
export const use = (host: string) => void (at = host);
const slots = (host: string) => "nova-go-" + host.slice(0, 16) + "-";
export const slot = (name: string) => slots(at) + name;
export function deviceKey(make: () => string) {
  const s = read();
  if (!s.key) write({ ...s, key: (s.key = make()) });
  return s.key;
}
/** Remember a computer, newest address first, and make it the current one. */
export function remember(c: Computer) {
  const s = read();
  write({ ...s, computers: [c, ...s.computers.filter((o) => o.host !== c.host)], current: c.host,
    forgotten: s.forgotten?.filter((host) => host !== c.host) });
}
/** Take a computer from another one's list. It never renames one that is here, nor brings back one forgotten here. */
export function introduce(c: Computer) {
  const s = read();
  if (s.forgotten?.includes(c.host)) return;
  const known = s.computers.find((o) => o.host === c.host);
  if (!known) write({ ...s, computers: [...s.computers, c] });
  return known ?? c;
}
export function choose(host: string) {
  write({ ...read(), current: host });
}
export function forget(host: string) {
  const s = read();
  const computers = s.computers.filter((c) => c.host !== host);
  write({ ...s, computers, current: s.current === host ? computers[0]?.host : s.current,
    forgotten: [...(s.forgotten ?? []).filter((h) => h !== host), host].slice(-64) });
  for (const box of [localStorage, sessionStorage])
    for (const key of Object.keys(box)) if (key.startsWith(slots(host))) box.removeItem(key);
}
export const current = () => {
  const s = read();
  return s.computers.find((c) => c.host === s.current) ?? s.computers[0];
};

/** What the computer lists this device as. */
export function deviceName(ua = navigator.userAgent, touch = navigator.maxTouchPoints) {
  if (/iPhone/.test(ua)) return "iPhone";
  if (/iPad/.test(ua) || (/Macintosh/.test(ua) && touch > 1)) return "iPad";
  if (/Android/.test(ua)) return /Mobile/.test(ua) ? "Android phone" : "Android tablet";
  return "Browser on " + (/Mac/.test(ua) ? "a Mac" : /Windows/.test(ua) ? "Windows" : /CrOS/.test(ua) ? "a Chromebook" : "Linux");
}
/** The code in a scanned or pasted link, or the bare code itself. */
export const codeIn = (text: string) => text.trim().split("#").at(-1)!.trim();
