// docs/brand/v2 is the app's brand book. Its tokens.json must equal the custom properties desktop/src/theme.css declares
// for light (:root) and dark (:root[data-theme="dark"]), its Pilots must be desktop/src/bots.json's shapes, every
// token and colour BRAND.md names must be one theme.css has, and every blueprint row it gives must be what theme.css
// sets, so the book cannot drift from the app. The desktop's TypeScript names no raw colour, and every colour token
// has a dark value.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (f) => readFileSync(path.join(ROOT, f), "utf8");
const CSS = read("desktop/src/theme.css");
const TOKENS = JSON.parse(read("docs/brand/v2/tokens.json"));
const BOOK = read("docs/brand/v2/BRAND.md");

/** The custom properties a top-level `selector { ... }` block of `css` declares, values with whitespace collapsed. */
function themeTokens(css, selector) {
  const start = css.indexOf(`\n${selector} {`);
  assert.ok(start >= 0, `theme.css has a ${selector} block`);
  const body = css.slice(start, css.indexOf("\n}", start)).replace(/\/\*[\s\S]*?\*\//g, "");
  return Object.fromEntries([...body.matchAll(/^\s*(--[\w-]+):\s*([^;]+);/gm)].map((m) => [m[1], m[2].replace(/\s+/g, " ").trim()]));
}

test("tokens.json is theme.css's light and dark tokens, exactly", () => {
  const light = themeTokens(CSS, ":root");
  const dark = themeTokens(CSS, ':root[data-theme="dark"]');
  assert.ok(Object.keys(light).length > 50 && Object.keys(dark).length > 30, "the scan found the theme");
  assert.equal(light["--plan"], "#6e56cf");
  assert.equal(dark["--plan"], "#a594ff");
  assert.deepEqual(TOKENS.light, light, "tokens.json light drifted from theme.css :root");
  assert.deepEqual(TOKENS.dark, dark, "tokens.json dark drifted from theme.css dark");
  // Negative control: one changed value in the CSS is caught.
  const drifted = themeTokens(CSS.replace("--plan: #a594ff;", "--plan: #a594fe;"), ':root[data-theme="dark"]');
  assert.notDeepEqual(TOKENS.dark, drifted);
});

/** The custom properties `text` declares more than once, in order of their second declaration. */
function twice(text, pattern) {
  const seen = new Set(), out = [];
  for (const [, name] of text.matchAll(pattern)) {
    if (seen.has(name)) out.push(name);
    seen.add(name);
  }
  return out;
}

test("no theme block or tokens.json section declares a token twice: the later one would win unseen", () => {
  const css = (selector) => {
    const start = CSS.indexOf(`\n${selector} {`);
    return CSS.slice(start, CSS.indexOf("\n}", start)).replace(/\/\*[\s\S]*?\*\//g, "");
  };
  const declared = /^\s*(--[\w-]+):/gm;
  const json = read("docs/brand/v2/tokens.json");
  const section = (name) => json.slice(json.indexOf(`"${name}": {`), json.indexOf("}", json.indexOf(`"${name}": {`)));
  const keyed = /^\s*"(--[\w-]+)":/gm;
  for (const [where, text, pattern] of [[":root", css(":root"), declared], ["dark", css(':root[data-theme="dark"]'), declared],
    ["tokens.json light", section("light"), keyed], ["tokens.json dark", section("dark"), keyed]])
    assert.deepEqual(twice(text, pattern), [], `${where} declares these twice`);
  // Negative control: a planted second declaration is caught.
  assert.deepEqual(twice(":root {\n  --plan: #6e56cf;\n  --f12: 12px;\n  --plan: #000000;\n", declared), ["--plan"]);
});

test("the book's Pilots are bots.json's ten shapes and ten colour classes theme.css draws", () => {
  const shapes = JSON.parse(read("desktop/src/bots.json")).shapes.map((s) => s.id);
  assert.equal(shapes.length, 10);
  assert.deepEqual(TOKENS.pilots.shapes, shapes);
  for (const s of shapes) assert.ok(BOOK.includes(s), `BRAND.md names the ${s} shape`);
  assert.equal(TOKENS.pilots.colours.length, 10);
  for (const { class: cls, token } of TOKENS.pilots.colours) {
    const rule = CSS.match(new RegExp(`\\.${cls}\\s*\\{[^}]*\\}`))?.[0] ?? "";
    assert.ok(rule.includes(`var(${token})`), `.${cls} is drawn in ${token}: ${rule}`);
  }
});

/** The tokens and colours `book` names that theme.css does not declare. */
function unknown(book) {
  const all = new Set([...Object.keys(TOKENS.light), ...Object.keys(TOKENS.dark)]);
  const values = new Set([...Object.values(TOKENS.light), ...Object.values(TOKENS.dark)].join(" ").toLowerCase().match(/#[0-9a-f]{6}\b|rgba\([^)]*\)/g));
  const named = [...new Set([...book.matchAll(/`(--[\w-]+)`/g)].map((m) => m[1]))];
  const colours = [...new Set(book.toLowerCase().match(/#[0-9a-f]{6}\b|rgba\([^)]*\)/g))];
  return { named, colours, missing: [...named.filter((t) => !all.has(t)), ...colours.filter((c) => !values.has(c))] };
}

test("every token and colour BRAND.md names is one theme.css declares", () => {
  const { named, colours, missing } = unknown(BOOK);
  assert.ok(named.length > 40 && colours.length > 20, `the scan found the book's tokens and colours: ${named.length}, ${colours.length}`);
  assert.deepEqual(missing, [], "BRAND.md names tokens or colours theme.css does not have");
  // Negative control: a made-up token and colour are caught.
  assert.deepEqual(unknown("`--plan` `--made-up` #6e56cf #123456").missing, ["--made-up", "#123456"]);
});

/** `text` split on `sep` outside parentheses and quotes. */
function splitTop(text, sep) {
  const out = [];
  let depth = 0, quote = "", start = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (quote) quote = c === quote ? "" : quote;
    else if (c === '"' || c === "'") quote = c;
    else if (c === "(" || c === "[") depth++;
    else if (c === ")" || c === "]") depth--;
    else if (c === sep && depth === 0) out.push(text.slice(start, i)), (start = i + 1);
  }
  return [...out, text.slice(start)];
}

/** What `css` gives each selector: the declarations of every rule naming it, @media blocks included, merged in source
 *  order so a later rule wins, as the cascade does for equal specificity. */
function cssRules(css) {
  const rules = new Map();
  const clean = css.replace(/\r\n/g, "\n").replace(/\/\*[\s\S]*?\*\//g, "");
  for (const [, head, body] of clean.matchAll(/([^{};]*)\{([^{}]*)\}/g)) {
    const sets = {};
    for (const d of splitTop(body, ";")) {
      const colon = d.indexOf(":");
      if (colon > 0) sets[d.slice(0, colon).trim()] = d.slice(colon + 1).replace(/\s+/g, " ").trim();
    }
    for (const s of splitTop(head, ",")) {
      const selector = s.replace(/\s+/g, " ").trim();
      rules.set(selector, { ...rules.get(selector), ...sets });
    }
  }
  return rules;
}

/** The rows of `book`'s blueprint tables, the ones headed `| ... | Selector | `theme.css` sets |`: each row's selector
 *  and the `property: value` pairs it says theme.css sets. */
function blueprints(book) {
  const rows = [];
  let inTable = false;
  for (const raw of book.split("\n")) {
    const line = raw.trim();
    if (/\| Selector \| `theme\.css` sets \|$/.test(line)) {
      inTable = true;
      continue;
    }
    if (!line.startsWith("|")) inTable = false;
    if (!inTable || /^\|[\s|:-]+\|$/.test(line)) continue;
    const cells = line.split("|").slice(1, -1).map((c) => c.trim());
    rows.push({
      selector: cells.at(-2)?.match(/^`([^`]+)`$/)?.[1],
      sets: [...(cells.at(-1) ?? "").matchAll(/`([^`:]+):\s*([^`]+)`/g)].map((m) => [m[1].trim(), m[2].trim()]),
    });
  }
  return rows;
}

/** Each blueprint promise `css` breaks: a selector it has no rule for, or a property it sets otherwise or not at all. */
function drift(css, rows) {
  const rules = cssRules(css);
  return rows.flatMap(({ selector, sets }) => {
    const has = rules.get(selector);
    if (!has) return [`${selector}: theme.css has no rule for it`];
    return sets.filter(([p, v]) => has[p] !== v).map(([p, v]) => `${selector} { ${p}: ${v} }: theme.css has ${has[p] ?? "nothing"}`);
  });
}

test("every blueprint row in BRAND.md is what theme.css sets", () => {
  const rows = blueprints(BOOK);
  assert.ok(rows.length >= 30, `the scan found the book's blueprint rows: ${rows.length}`);
  for (const r of rows) assert.ok(r.selector && r.sets.length, `a blueprint row names one selector and what it sets: ${JSON.stringify(r)}`);
  assert.deepEqual(drift(CSS, rows), [], "BRAND.md promises what theme.css does not set");
  // Negative controls: a corner changed in the CSS, a value the CSS never sets and a selector it lacks are all caught.
  const chip = [{ selector: ".artifactChipGroup", sets: [["border-radius", "var(--pill)"]] }];
  assert.deepEqual(drift(CSS, chip), []);
  const recornered = CSS.replace(/(\n\.artifactChipGroup \{[^}]*border-radius: )var\(--pill\)/, "$1var(--r-card)");
  assert.notEqual(recornered, CSS);
  assert.equal(drift(recornered, chip).length, 1);
  assert.equal(drift(CSS, [{ selector: ".approval", sets: [["box-shadow", "var(--shadow)"]] }]).length, 1);
  assert.equal(drift(CSS, [{ selector: ".made-up", sets: [["border", "0"]] }]).length, 1);
  // The parser reads a blueprint table and nothing else.
  const table = "| Part | Selector | `theme.css` sets |\n|---|---|---|\n| A card | `.approval` | `border: 0`, `background: var(--s1)` |\n\n| `--bg` | `#ffffff` |";
  assert.deepEqual(blueprints(table), [{ selector: ".approval", sets: [["border", "0"], ["background", "var(--s1)"]] }]);
});

test("the desktop's TypeScript names no raw colour: every colour is a theme.css token", () => {
  const raw = /#[0-9a-f]{3,8}\b|\b(?:rgba?|hsla?|oklch)\(/i;
  const files = readdirSync(path.join(ROOT, "desktop/src"), { recursive: true }).filter((f) => /\.tsx?$/.test(f));
  assert.ok(files.length > 20, `the scan found the desktop's sources: ${files.length}`);
  const hits = files.filter((f) => raw.test(read(path.join("desktop/src", f))));
  assert.deepEqual(hits, [], "a raw colour in desktop/src: use var(--token) or a class");
  // Negative control: each spelling of a raw colour is caught, a token is not.
  for (const s of ['color: "#6e56cf"', "fill: '#fff'", "rgba(0, 0, 0, 0.1)", "hsl(250 50% 60%)", "oklch(0.6 0.2 290)"]) assert.ok(raw.test(s), s);
  assert.ok(!raw.test('background: "var(--s2)"'));
});

test("every colour token has a dark value, save the avatar tile's fixed ground", () => {
  const colour = /#[0-9a-f]{3,8}\b|rgba?\(/i;
  const unpaired = (light, dark) => Object.keys(light).filter((k) => colour.test(light[k]) && !(k in dark) && !k.startsWith("--avatar-"));
  assert.ok(Object.keys(TOKENS.light).filter((k) => colour.test(TOKENS.light[k])).length > 40, "the scan found the colour tokens");
  assert.deepEqual(unpaired(TOKENS.light, TOKENS.dark), [], "a light colour token with no dark value");
  // Negative control: dropping a dark value is caught.
  const { "--plan": _, ...dark } = TOKENS.dark;
  assert.deepEqual(unpaired(TOKENS.light, dark), ["--plan"]);
});

test("one name per colour: no Good Company leftovers, and done and failed have one value each", () => {
  const light = themeTokens(CSS, ":root");
  const dark = themeTokens(CSS, ':root[data-theme="dark"]');
  // --sky was Good Company's accent; in v2 the accent is --plan, so a second name for it invites drift.
  for (const t of ["--sky", "--skyw", "--onsky", "--ok18", "--bad18"]) {
    assert.ok(!(t in light) && !(t in dark), `theme.css still declares ${t}`);
    assert.ok(!new RegExp(`var\\(${t}\\)`).test(CSS), `theme.css still reads ${t}`);
  }
  // Generated pages (genui.tsx) read --ok and --bad, so they stay, with the status text colours' values. They are
  // literal, not var() aliases, because scripts/v2-checks.mjs compares theme.css with the contract by value.
  for (const set of [light, dark]) {
    assert.equal(set["--ok"], set["--add-text"]);
    assert.equal(set["--bad"], set["--del-text"]);
  }
});

/** WCAG relative luminance of a `#rrggbb` colour. */
function luminance(hex) {
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}
const contrast = (a, b) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
};
/** Each quiet text token against each surface it sits on whose contrast is under `min`. */
function lowContrast(theme, min) {
  const out = [];
  const names = Object.keys(theme);
  const inks = names.filter(k => /^--(t[2-9]|quiet)$/.test(k));
  // s3 fills controls and tracks. Quiet text sits on the other neutral surfaces.
  const surfaces = names.filter(k => /^--(bg[0-9]*|s[0-9]+|sel|hov|card[0-9]*|pop)$/.test(k) && k !== "--s3");
  assert.ok(inks.length >= 3 && surfaces.length >= 8);
  for (const text of inks)
    for (const ground of surfaces) {
      const ratio = contrast(theme[text], theme[ground]);
      if (ratio < min) out.push(`${text} on ${ground} ${ratio.toFixed(2)}`);
    }
  return out;
}

test("secondary, tertiary and muted text read clearly on every surface and row state, in both themes", () => {
  // 5:1 leaves headroom over WCAG AA (4.5:1) for the 11.5 to 12px metadata the sidebar draws in --t3.
  assert.deepEqual(lowContrast(TOKENS.light, 5), [], "light");
  assert.deepEqual(lowContrast(TOKENS.dark, 5), [], "dark");
  // Negative control: the old tertiary text on a hovered card falls short.
  assert.ok(lowContrast({ ...TOKENS.light, "--t3": "#6e6e6e" }, 5).length > 0);
});

test("the dark ground is a deep obsidian that steps up by tone, never pure black", () => {
  const d = TOKENS.dark;
  const steps = ["--bg2", "--bg", "--s1", "--s2", "--s3"].map((k) => luminance(d[k]));
  for (let i = 1; i < steps.length; i++) assert.ok(steps[i] > steps[i - 1], `dark step ${i} is lighter than the one under it`);
  assert.ok(steps[0] > 0, "never pure black");
  // Deeper than the first v2 obsidian (#141414 window, #0e0e0e sidebar).
  assert.ok(luminance(d["--bg"]) < luminance("#141414") && luminance(d["--bg2"]) < luminance("#0e0e0e"));
  assert.equal(d["--pop"], d["--bg"], "menus sit on the window's own ground");
});

test("every profile palette has a swatch and a token-backed midtone", () => {
  const colors = JSON.parse(read("desktop/src/profile.ts").match(/const colors = (.*) as const/)[1]);
  assert.ok(CSS.includes(".profileColors button::before"));
  const missing = (css) => colors.filter((color) => {
    if (color === "purple") return !TOKENS.light["--avatar-mid"];
    return !css.includes(`[data-portrait="${color}"] {\n  --avatar-mid: var(--`);
  });
  assert.deepEqual(missing(CSS), []);
  assert.deepEqual(missing(CSS.replace('[data-portrait="silver"]', "")), ["silver"]);
});
