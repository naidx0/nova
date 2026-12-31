// A page as small as `inside.js` lets it be: a form with a name and a password, a clock that goes when it is told to, and a
// site that listens. No engine of the web is needed for the order in which things are said.
const listens = {}, later = [];
let clock = 0;
Object.assign(globalThis, {
  window: globalThis, top: globalThis, location: { pathname: "/", href: "http://careless.example/" },
  performance: { now: () => clock },
  setTimeout: (does, wait = 0, ...with_) => later.push({ at: clock + wait, does, with_ }), clearTimeout() {},
  addEventListener: (kind, does) => (listens[kind] ||= []).push(does),
  MutationObserver: class { observe() {} disconnect() {} }, PerformanceObserver: class { observe() {} },
  URLSearchParams: class { constructor(it) { this.it = it; } toString() { return `s=${encodeURIComponent(this.it.s)}`; } },
  InputEvent: class { constructor(type) { this.type = type; } },
  getComputedStyle: () => ({ visibility: "visible" }),
});
const passes = (time) => {
  for (const end = clock + time; ;) {
    const next = later.filter((it) => it.at <= end).sort((a, b) => a.at - b.at)[0];
    clock = next?.at ?? end;
    if (!next) return;
    later.splice(later.indexOf(next), 1);
    next.does(...next.with_);
  }
};
// To Nova's corner first, then to the site, as the engine goes through them.
const happens = (type, target, more = {}) => {
  let stopped = false;
  const e = { type, target, isTrusted: true, composedPath: () => [target], preventDefault() {}, stopImmediatePropagation() { stopped = true; }, ...more };
  for (const does of [...(listens[type] ?? []), target[`on${type}`]]) if (!stopped) does?.(e);
};
const element = (of) => ({
  nodeType: 1, isConnected: true, disabled: false, autocomplete: "", value: "", getClientRects: () => [{ width: 9, height: 9 }],
  compareDocumentPosition: () => 4, getAttribute: () => null, closest: () => null,
  dispatchEvent(e) { happens(e.type, this, { isTrusted: false }); }, ...of,
});
const form = element({
  localName: "form",
  // By a script nobody hears of it but `formdata`.
  submit() { happens("formdata", form); sends(); }, requestSubmit() { happens("submit", form); },
  onsubmit() { form.submit(); },
});
const name = element({ localName: "input", type: "text", form }), pass = element({ localName: "input", type: "password", form });
form.elements = [name, pass];
globalThis.document = {
  readyState: "complete", hidden: false,
  querySelectorAll: (path) => path === "input" ? [name, pass] : [], querySelector: () => pass,
};
// One that an editor of a site makes of any part of the page.
const paper = element({ localName: "div", isContentEditable: true, value: undefined, textContent: "" });
delete paper.value;
// What Nova hears of a hand that writes.
const tells = () => { globalThis.novaTyped = (what) => order.push(`typed ${what || "here"}`); };
const key = (it, key, more) => happens("keydown", it, { key, ...more });
// What happened, in its order: what Nova was told of the password, and when the site had it for its address.
const order = [];
const sends = () => order.push(`site ${pass.value}`);
const hears = () => { globalThis.novaSigns = (what) => { const it = JSON.parse(what), all = it.writes ?? it.hides; if (all) order.push(`nova ${all[0]}`); }; };
const writes = (words) => { for (const end of Array(words.length).keys()) { pass.value = words.slice(0, end + 1); happens("input", pass); } };
