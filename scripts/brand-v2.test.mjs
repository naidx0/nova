// docs/brand/v2 is the app's brand book. Its tokens.json must equal the custom properties desktop/src/theme.css declares
// for light (:root) and dark (:root[data-theme="dark"]), its Pilots must be desktop/src/bots.json's shapes, and every
// token and colour BRAND.md names must be one theme.css has, so the book cannot drift from the app.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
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

test("the book's Pilots are bots.json's ten shapes and three colour classes theme.css draws", () => {
  const shapes = JSON.parse(read("desktop/src/bots.json")).shapes.map((s) => s.id);
  assert.equal(shapes.length, 10);
  assert.deepEqual(TOKENS.pilots.shapes, shapes);
  for (const s of shapes) assert.ok(BOOK.includes(s), `BRAND.md names the ${s} shape`);
  assert.equal(TOKENS.pilots.colours.length, 3);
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
