// The Browser tool's build preview, as rules main.cjs applies and tests read without Electron.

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
module.exports = { VIEWPORTS, fit, ring, level, snapshot };
