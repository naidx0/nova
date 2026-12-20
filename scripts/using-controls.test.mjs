// docs/USING.md's computers and updates sections name the controls a person clicks in bold. Each one must be a string the desktop
// app's sources hold, so the manual cannot describe a button, sheet or setting the app does not have.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (f) => readFileSync(path.join(ROOT, f), "utf8");

/** The text between `<!-- computers: begin` and `<!-- computers: end -->`. */
export function section(doc) {
  const start = doc.indexOf("<!-- computers: begin");
  const end = doc.indexOf("<!-- computers: end -->");
  assert.ok(start >= 0 && end > start, "USING.md marks its computers section");
  return doc.slice(start, end);
}

/** Every control a bold span names: a path like **Settings > Computers & Mesh** is one control per step. */
export function controls(text) {
  return [...text.matchAll(/\*\*([^*]+)\*\*/g)].flatMap((m) => m[1].split(" > ")).map((name) => name.trim());
}

/** The names `sources` does not hold, with JSX entities read as the characters they stand for. */
export function missing(names, sources) {
  const plain = sources.replace(/&amp;/g, "&").replace(/&rsquo;/g, "\u2019").replace(/&nbsp;/g, " ");
  return [...new Set(names)].filter((name) => !plain.includes(name));
}

function desktopSources() {
  const dir = path.join(ROOT, "desktop/src");
  return readdirSync(dir).filter((f) => /\.(tsx?|cjs)$/.test(f)).map((f) => readFileSync(path.join(dir, f), "utf8")).join("\n");
}

test("every bold control in USING.md's computers section exists in the desktop app", () => {
  const names = controls(section(read("docs/USING.md")));
  assert.ok(names.length > 20, "the scan found the section's controls: " + names.length);
  assert.deepEqual(missing(names, desktopSources()), []);
});

test("the check fails on a control the app does not have (negative control)", () => {
  const sources = desktopSources();
  const planted = "<!-- computers: begin -->\nSelect **Add a device**, then **Settings > Host for new links and shares**.\n" +
    "<!-- computers: end -->";
  const names = controls(section(planted));
  assert.deepEqual(names, ["Add a device", "Settings", "Host for new links and shares"]);
  assert.deepEqual(missing(names, sources), ["Host for new links and shares"]);
});

test("the update guide names the buttons in the desktop update sheet", () => {
  const updates = read("docs/USING.md").match(/^## Updates\r?\n([\s\S]*?)(?=^## )/m);
  assert.ok(updates, "USING.md includes the update instructions");
  // The first paragraph now describes the manual check in Settings. Install buttons still belong to the sheet.
  const [check, ...install] = updates[1].trim().split(/\r?\n\r?\n/);
  const settings = controls(check);
  assert.deepEqual(settings, ["Settings", "General", "Check for updates"]);
  assert.deepEqual(missing(settings, read("desktop/src/pages.tsx")), []);
  const names = controls(install.join("\n"));
  const sheet = read("desktop/src/update_sheet.tsx");
  assert.deepEqual(missing(names, sheet), []);
  assert.ok(names.includes("Update this computer"));
  assert.ok(names.includes("Update all online machines"));
});
