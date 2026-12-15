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
// An artifact's page sits on Nova's own surface: theme.css's --bg, --t1, --t2, --s1, --sky and --line2 (a test holds
// them equal). The browser's default is black ink on a transparent page, which over a dark pane is unreadable.
const SURFACES = {
  light: { bg: "#ffffff", fg: "#141414", muted: "#525252", code: "#f3f3f3", link: "#6e56cf", line: "rgba(0, 0, 0, 0.13)" },
  dark: { bg: "#141414", fg: "#f5f5f5", muted: "#b0b0b0", code: "#1f1f1f", link: "#a594ff", line: "rgba(255, 255, 255, 0.13)" },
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
function failure(code, description, url, mainFrame) {
  if (!mainFrame || code === -3) return null;
  return { url: String(url || ""), description: String(description || "The page did not load") };
}
module.exports = { VIEWPORTS, fit, ring, level, snapshot, artifact, SURFACES, failure };
