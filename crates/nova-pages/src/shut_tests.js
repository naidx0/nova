// The page around a small page, as small as `AROUND` in `shut.rs` lets it be: its frame, a clock that goes when it is told to, and
// an engine that says there was a press when the test says so. No engine of the web is needed for the order of these.
const later = [], listens = [], frame = {}, port = {};
let clock = 0, title = "";
const engine = { isActive: false };
Object.assign(globalThis, {
  performance: { now: () => clock }, navigator: { userActivation: engine },
  setTimeout: (does, wait = 0, ...with_) => later.push({ at: clock + wait, does, with_ }),
  addEventListener: (_, does) => listens.push(does),
  document: { querySelector: () => ({ contentWindow: frame }), set title(it) { title = it; } },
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
// The first thing that the frame sends is the end of its line, and all that needs a press comes on that.
const begins = () => listens.forEach((does) => does({ source: frame, data: 0, ports: [port] }));
const comes = (...all) => all.forEach((data) => port.onmessage({ data }));
const press = { press: 1 }, back = { back: 1 }, says = (say) => ({ say }), opens = { open: 1 };
// What the window has heard: how often something was said, the last words, and how often the whole was asked for.
const heard = () => { const it = title ? JSON.parse(decodeURIComponent(title.slice(5))) : { said: 0, words: "", opens: 0 }; return `${it.said} ${it.words} ${it.opens}`; };
