// What goes wrong in a page is said to Nova, and never to the page. A page that throws the same thing without end is heard
// a few times a second.
(() => {
  let left = 20, last = "";
  // On Windows the engine gives us the way to say it a moment after the document began. Until then all wait in one list, so
  // that the first error is told first.
  const waits = [];
  let times = 0;
  const goes = () => {
    if (globalThis.novaLogs) for (const words of waits.splice(0)) novaLogs(words);
    else if (times++ < 60) setTimeout(goes, times < 30 ? 10 : 100);
    else waits.length = 0;
  };
  const tell = (words) => { if (waits.push(words) === 1) goes(); };
  const say = (what) => {
    const words = JSON.stringify(what);
    if (words === last && what.console === undefined) return;
    last = words;
    if (left === 20) setTimeout(() => { left = 20; last = ""; }, 1000);
    if (left-- > 0) tell(words);
  };
  const cut = (words) => String(words).slice(0, 500);
  addEventListener("error", (e) => {
    if (e instanceof ErrorEvent) say({ error: cut(e.message), at: e.filename ? `${e.filename}:${e.lineno}` : "" });
  }, true);
  addEventListener("unhandledrejection", (e) => {
    const why = e.reason;
    let words = "";
    try { words = typeof why === "string" ? why : why?.message; } catch {}
    say({ error: typeof words === "string" && words ? cut(words) : "A promise was broken and nobody caught it", at: "" });
  });
  addEventListener("securitypolicyviolation", (e) => {
    say({ blocked: cut(e.blockedURI), why: `the page's own rule ${cut(e.effectiveDirective)}` });
  });
  // Any site can send this, so it is heard on this computer alone, as in `console.js`.
  const here = location.protocol === "file:" || /^(localhost|.+\.localhost|127\.\d+\.\d+\.\d+|\[::1\])$/.test(location.hostname);
  if (here) addEventListener("nova-console", (e) => {
    if (typeof e.detail !== "string") return;
    const thrown = /^uncaught: (.*?) @ (.*)$/s.exec(e.detail);
    say(thrown ? { error: cut(thrown[1]), at: thrown[2] } : { console: cut(e.detail) });
  });
})();
