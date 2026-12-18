import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";
const { VIEWPORTS, fit, ring, level, snapshot, artifact, SURFACES, failure, pages, needsOwnBrowser } = createRequire(import.meta.url)("../preview.cjs");

test("Desktop fills the pane; Tablet and Phone sit centred at their width, never wider than the pane", () => {
  const pane = { x: 600, y: 90, width: 700, height: 500 };
  assert.deepEqual(fit(pane, "desktop"), pane);
  assert.deepEqual(fit(pane, "phone"), { x: 755, y: 90, width: 390, height: 500 });
  // A pane narrower than the device fills it, as a phone held up to a small window would.
  assert.deepEqual(fit(pane, "tablet"), pane);
  assert.deepEqual(fit({ ...pane, width: 1001 }, "tablet"), { x: 716, y: 90, width: 768, height: 500 });
  // An unknown name is Desktop; the bounds stay whole pixels.
  assert.deepEqual(fit(pane, "watch"), pane);
  for (const name of Object.keys(VIEWPORTS))
    for (const width of [0, 389, 391, 767, 1279]) {
      const r = fit({ x: 11, y: 7, width, height: 300 }, name);
      assert.ok([r.x, r.y, r.width, r.height].every(Number.isInteger), name + " " + width);
      assert.ok(r.x >= 11 && r.x + r.width <= 11 + width, name + " " + width);
    }
});

test("the console keeps the last hundred lines of one page, each cut short, and counts what went wrong", () => {
  const logs = ring();
  logs.push("info", "boot");
  logs.push("warning", "deprecated");
  logs.push("error", "x".repeat(5000), "http://localhost:5173/src/main.ts", 12);
  assert.deepEqual(logs.counts(), { errors: 1, warnings: 1, total: 3 });
  const [, , last] = logs.list();
  assert.equal(last.text.length, 2000);
  assert.equal(last.source, "http://localhost:5173/src/main.ts:12");
  for (let n = 0; n < 250; n++) logs.push("error", "e" + n);
  const kept = logs.list();
  assert.equal(kept.length, 100);
  assert.equal(kept[0].text, "e150");
  assert.equal(kept.at(-1).text, "e249");
  assert.deepEqual(logs.counts(), { errors: 100, warnings: 0, total: 100 });
  // A copy: what a caller holds does not move under it.
  kept.length = 0;
  assert.equal(logs.list().length, 100);
  logs.clear();
  assert.deepEqual(logs.counts(), { errors: 0, warnings: 0, total: 0 });
});

test("console levels read the same from Electron's named and numbered forms", () => {
  assert.deepEqual(["debug", "info", "warning", "error"].map(level), ["debug", "info", "warning", "error"]);
  assert.deepEqual([0, 1, 2, 3].map(level), ["debug", "info", "warning", "error"]);
  assert.equal(level("warn"), "warning");
  assert.equal(level(undefined), "info");
});

test("a page snapshot for an agent never carries a password, card or one-time code", () => {
  const field = (props: Record<string, unknown>) => ({ tagName: "INPUT", type: "text", value: "", labels: [], ...props });
  const fields = [
    field({ name: "email", value: "ada@example.test", labels: [{ innerText: " Email " }] }),
    field({ type: "password", name: "pw", value: "hunter2" }),
    field({ name: "card", autocomplete: "cc-number", value: "4111111111111111" }),
    field({ name: "otp", autocomplete: "one-time-code", value: "123456" }),
    field({ type: "hidden", name: "csrf", value: "token-value" }),
    { tagName: "TEXTAREA", type: "textarea", name: "note", value: "hello", labels: [] },
  ];
  const g = globalThis as Record<string, unknown>;
  const saved = { document: g.document, location: g.location };
  g.document = {
    title: "Sign in",
    body: { innerText: "Welcome back" },
    querySelectorAll: () => fields,
  };
  g.location = { href: "http://localhost:5173/login" };
  try {
    const shot = snapshot();
    assert.equal(shot.url, "http://localhost:5173/login");
    assert.equal(shot.title, "Sign in");
    assert.equal(shot.text, "Welcome back");
    const text = JSON.stringify(shot);
    for (const secret of ["hunter2", "4111111111111111", "123456", "token-value"]) assert.ok(!text.includes(secret), secret);
    assert.deepEqual(shot.fields[0], { tag: "input", type: "text", name: "email", label: "Email", value: "ada@example.test" });
    assert.deepEqual(shot.fields.slice(1, 5).map((f: { secret?: boolean }) => f.secret), [true, true, true, true]);
    assert.equal(shot.fields[5].value, "hello");
    // The snapshot runs in the page as source text: it must stand alone.
    assert.doesNotThrow(() => new Function("return (" + snapshot.toString() + ")")());
  } finally {
    Object.assign(g, saved);
  }
});

// WCAG relative luminance and contrast of two #rrggbb colours.
function contrast(a: string, b: string) {
  const lum = (hex: string) => {
    const [r, g, bl] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
      .map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * bl;
  };
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}
const css = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8");
const token = (block: string, name: string) => {
  const start = css.indexOf(block + " {");
  return css.slice(start, css.indexOf("\n}", start)).match(new RegExp("\\n\\s*" + name + ":\\s*([^;]+);"))?.[1];
};

test("an artifact's surfaces are the app's own tokens, and their ink reads at AAA contrast on both", () => {
  for (const [mode, block] of [["light", ":root"], ["dark", ':root[data-theme="dark"]']] as const) {
    const s = SURFACES[mode];
    assert.equal(s.bg, token(block, "--bg"), mode + " --bg");
    assert.equal(s.fg, token(block, "--t1"), mode + " --t1");
    assert.equal(s.muted, token(block, "--t2"), mode + " --t2");
    assert.equal(s.code, token(block, "--s1"), mode + " --s1");
    assert.equal(s.link, token(block, "--sky"), mode + " --sky");
    assert.equal(s.line, token(block, "--line2"), mode + " --line2");
    assert.ok(contrast(s.fg, s.bg) >= 7, mode + " body text " + contrast(s.fg, s.bg));
    assert.ok(contrast(s.muted, s.bg) >= 4.5, mode + " muted text");
    assert.ok(contrast(s.link, s.bg) >= 4.5, mode + " links");
    assert.ok(contrast(s.fg, s.code) >= 7, mode + " code");
  }
});

test("an artifact's page keeps 24px of room from the pane's edges unless it sets its own", () => {
  // The browser's 8px body margin left a page's headings, diagrams and tables against the pane's divider and edge.
  const base = (html: string) => artifact(html, false).html.match(/<style data-nova-base>([^<]*)<\/style>/)![1];
  for (const html of ["<h1>Plan</h1>", "<html><head><style>h1{color:navy}</style></head><body><h1>Plan</h1></body></html>"])
    assert.match(base(html), /:where\(body\)\{margin:16px 24px\}/, "styled or not");
  // Zero specificity, first in the head: a page that sets its own margin (a full-bleed page) keeps it.
  const own = artifact("<html><head><style>body{margin:0}</style></head><body>x</body></html>", false).html;
  assert.ok(own.indexOf(":where(body){margin:16px 24px}") < own.indexOf("body{margin:0}"));
  // The pane's own preview of a document and its header take the same room.
  const css = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8");
  const rule = (selector: string) => css.slice(css.indexOf("\n" + selector + " {\n"), css.indexOf("\n}", css.indexOf("\n" + selector + " {\n")));
  assert.match(rule(".benchHead[data-artifact],\n.bench > .artifactPage"), /\n\s*padding-inline: 12px;/, "12px past the pane's own 12px");
  const bench = readFileSync(new URL("../src/workbench.tsx", import.meta.url), "utf8");
  assert.match(bench, /<div className="benchHead" data-artifact=\{artifact \|\| undefined\}>/);
  assert.match(bench, /<div className="scroll artifactPage">/);
});

test("an unstyled artifact in dark mode draws light ink on the app's dark surface, never the browser's black on dark", () => {
  const page = artifact("<!doctype html><html><head><title>Quarterly plan</title></head><body><h1>Roadmap</h1><table><tr><td>a</td></tr></table></body></html>", true);
  assert.equal(page.dark, true);
  const base = page.html.match(/<head><style data-nova-base>([^<]*)<\/style><title>Quarterly plan/)?.[1];
  assert.ok(base, "the base comes first in the head, so the page's own CSS still wins");
  assert.match(base!, /color-scheme:dark/);
  assert.match(base!, new RegExp("background:" + SURFACES.dark.bg));
  assert.match(base!, new RegExp("color:" + SURFACES.dark.fg));
  assert.match(base!, new RegExp(":where\\(a\\)\\{color:" + SURFACES.dark.link));
  assert.match(base!, /:where\(th,td\)\{border:1px solid/);
  assert.match(base!, /:where\(pre,code\)\{[^}]*background:/);
  assert.doesNotMatch(base!, /#000\b|black/);
  // Zero specificity: any rule the page writes beats the app's.
  for (const rule of base!.split("}").filter(Boolean)) assert.match(rule, /^:where\(/, rule);
  // A fragment gets a whole document around it.
  const fragment = artifact("<h1>Hi</h1>", true);
  assert.match(fragment.html, /^<!doctype html><html><head><style data-nova-base>[^<]*color-scheme:dark[^<]*<\/style><\/head><body><h1>Hi<\/h1>/);
  const bare = artifact("<html><body>x</body></html>", true);
  assert.match(bare.html, /^<html><head><style data-nova-base>/);
});

test("in light mode every artifact sits on the app's light surface", () => {
  for (const html of ["<p>plain</p>", "<style>body{color:#222}</style><p>styled</p>"]) {
    const page = artifact(html, false);
    assert.equal(page.dark, false);
    assert.match(page.html, /color-scheme:light/);
    assert.match(page.html, new RegExp("background:" + SURFACES.light.bg));
    assert.match(page.html, new RegExp("color:" + SURFACES.light.fg));
  }
});

test("a page that colours itself for a light background keeps a light surface in dark mode, so its own ink stays readable", () => {
  for (const html of [
    "<style>body{font-family:Inter;color:#1a1a1a}.card{background:#fff}</style><h1>Quarterly plan</h1>",
    '<p style="color: #333">inline ink</p>',
    '<table bgcolor="#ffffff"><tr><td>legacy</td></tr></table>',
    '<link rel="stylesheet" href="https://cdn.example/site.css"><p>external</p>',
    '<script src="https://cdn.tailwindcss.com"></script><p class="text-gray-900">utility classes</p>',
  ]) {
    const page = artifact(html, true);
    assert.equal(page.dark, false, html);
    assert.match(page.html, /color-scheme:light/, html);
    assert.match(page.html, new RegExp("background:" + SURFACES.light.bg), html);
  }
});

test("a page with its own dark styles sits on the surface the computer's setting picks, as its own media query does", () => {
  for (const html of [
    "<style>body{color:#111}@media (prefers-color-scheme: dark){body{background:#000;color:#eee}}</style>",
    "<style>:root{color-scheme:light dark;color:#111}</style>",
    '<meta name="color-scheme" content="dark light"><style>body{color:#111}</style>',
  ]) {
    // The page's prefers-color-scheme follows the computer, so the base under it must too, whatever the app shows.
    for (const app of [true, false]) {
      const dark = artifact(html, app, true);
      assert.equal(dark.dark, true, html);
      assert.match(dark.html, /color-scheme:dark/, html);
      const light = artifact(html, app, false);
      assert.equal(light.dark, false, html);
      assert.match(light.html, /color-scheme:light/, html);
    }
  }
  // A page with no dark styles ignores the computer's setting: the app's theme, or light under its own colours.
  assert.equal(artifact("<p>plain</p>", true, false).dark, true);
  assert.equal(artifact("<p>plain</p>", false, true).dark, false);
  assert.equal(artifact("<style>p{color:#222}</style>", true, true).dark, false);
});

test("a page that fails to load is reported with why; a replaced load or a frame inside it is not", () => {
  assert.deepEqual(failure(-102, "ERR_CONNECTION_REFUSED", "http://localhost:5173/", true), {
    url: "http://localhost:5173/",
    description: "ERR_CONNECTION_REFUSED",
  });
  assert.deepEqual(failure(-105, "", "http://nowhere.test/", true), {
    url: "http://nowhere.test/",
    description: "The page did not load",
  });
  // -3 is a load the next navigation replaced; a frame inside the page failing leaves the page itself on screen.
  assert.equal(failure(-3, "ERR_ABORTED", "http://localhost:5173/", true), null);
  assert.equal(failure(-102, "ERR_CONNECTION_REFUSED", "http://ads.test/frame", false), null);
  // The host hides the dead page and tells the Browser, which draws the failure and a Retry in its place.
  const host = readFileSync(new URL("../main.cjs", import.meta.url), "utf8");
  assert.match(host, /const failed = failure\(code, description, url, mainFrame\);/);
  assert.match(host, /pane\?\.setVisible\(false\);/);
  assert.match(host, /topic: "preview\.failed", \.\.\.failed/);
});

test("a look is answered only for the page the engine recorded and asked about", () => {
  const p = pages();
  // Nothing recorded yet: no answer.
  assert.throws(() => p.check(p.now));
  const first = p.move();
  p.told(first, true);
  p.check(first);
  // The page moves on: a look asked about the last one is refused, and so is the new one until the engine records it.
  const second = p.move();
  assert.throws(() => p.check(first), /changed/);
  assert.throws(() => p.check(second), /not recorded/);
  // A late record of the old page changes nothing; the engine failing to record the page shuts answers off.
  p.told(first, true);
  assert.throws(() => p.check(second), /not recorded/);
  p.told(second, true);
  p.check(second);
  p.told(second, false);
  assert.throws(() => p.check(second), /not recorded/);
  // The host binds its state updates and its answers to the page they are about.
  const main = readFileSync(new URL("../main.cjs", import.meta.url), "utf8");
  assert.match(main, /request\("preview\.state", \{\s*gen,/);
  assert.match(main, /\.then\(\s*\(\) => page\.told\(gen, true\),\s*\(\) => page\.told\(gen, false\),?\s*\)/);
  assert.match(main, /page\.check\(gen\);/);
  assert.match(main, /request\("preview\.answer", \{ id, gen, result, error \}\)/);
  // Any navigation is a new page, a web address or not: one that is not is never answered for as the last one.
  assert.match(main, /const reportUrl = \(_, nextUrl\) => \{\s*source = nextUrl;\s*tell\(true\);/);
  // Every new page, address and close moves the page on; a width change does not.
  for (const call of ["dispose", "reportUrl"]) {
    const body = main.slice(main.indexOf(call === "dispose" ? "function dispose() {" : "const reportUrl = "));
    assert.match(body.slice(0, body.indexOf("\n}") + 1 || 400), /tell\(true\)/, call);
  }
});

const host = createRequire(import.meta.url)("../preview.cjs");
const app = "file:///C:/apps/client/dist/index.html";

test("the app's own window may take the screen for Expand; no other page, frame or permission may", () => {
  assert.equal(host.permits("fullscreen", { requestingUrl: app, isMainFrame: true }, app), true);
  assert.equal(host.permits("fullscreen", { requestingUrl: app + "#/thread/7", isMainFrame: true }, app), true, "a route inside the app is the app");
  // Missing isMainFrame fails closed (Electron always sets isMainFrame: true on top-frame requests).
  assert.equal(host.permits("fullscreen", { requestingUrl: app }, app), false, "missing isMainFrame fails closed");
  for (const requestingUrl of ["https://example.com/", "file:///C:/elsewhere/index.html", "data:text/html,x", "", undefined])
    assert.equal(host.permits("fullscreen", { requestingUrl, isMainFrame: true }, app), false, String(requestingUrl));
  assert.equal(host.permits("fullscreen", { requestingUrl: app, isMainFrame: false }, app), false, "a frame inside the app may not");
  // The build preview's session names no app: it may take nothing, the screen included.
  assert.equal(host.permits("fullscreen", { requestingUrl: app, isMainFrame: true }, undefined), false);
  assert.equal(host.permits("clipboard-sanitized-write", { requestingUrl: "https://example.com/", isMainFrame: true }, undefined), false);
  // The app's top frame may write to the clipboard; unrelated origins and subframes may not.
  assert.equal(host.permits("clipboard-sanitized-write", { requestingUrl: app, isMainFrame: true }, app), true);
  assert.equal(host.permits("clipboard-sanitized-write", { requestingUrl: "https://example.com/", isMainFrame: false }, app), false);
  assert.equal(host.permits("clipboard-sanitized-write", { requestingUrl: app, isMainFrame: false }, app), false);
  for (const permission of ["media", "geolocation", "notifications", "pointerLock", "openExternal", "clipboard-read"])
    assert.equal(host.permits(permission, { requestingUrl: app, isMainFrame: true }, app), false, permission);
});

test("a page opened in the system browser gets a private folder of its own and a file made new", async () => {
  const { mkdtempSync, realpathSync, readFileSync: read, statSync, rmSync } = await import("node:fs");
  const { tmpdir } = await import("node:os");
  const { join, dirname } = await import("node:path");
  const root = realpathSync(mkdtempSync(join(tmpdir(), "pages-")));
  try {
    const a = await host.writePage("<p>one</p>", root);
    const b = await host.writePage("<p>one</p>", root);
    assert.notEqual(dirname(a), dirname(b), "the same page twice is two private folders, never one shared path");
    assert.equal(dirname(dirname(a)), root);
    assert.equal(read(a, "utf8"), "<p>one</p>");
    if (process.platform !== "win32") {
      assert.equal(statSync(dirname(a)).mode & 0o777, 0o700);
      assert.equal(statSync(a).mode & 0o777, 0o600);
    }
    // The cap counts bytes: 11.2 million euro signs are under 32 Mi characters but over 32 MiB.
    const wide = "\u20ac".repeat(11_200_000);
    assert.ok(wide.length < 32 * 1024 * 1024);
    await assert.rejects(host.writePage(wide, root), /Not a page/);
    await assert.rejects(host.writePage(42, root), /Not a page/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("the host opens pages through the private writer and locks both sessions through permits", () => {
  const main = readFileSync(new URL("../main.cjs", import.meta.url), "utf8");
  assert.match(main, /shell\.openPath\(await writePage\(html\)\)/);
  assert.doesNotMatch(main, /nova-artifacts/);
  assert.match(main, /lock\(session\.defaultSession, entry\)/);
  assert.match(main, /lock\(sandbox\)/);
});

// The preview is a sandbox with every permission denied and no passkey prompt, so a passkey page there waits forever.
test("a sign-in page that wants a passkey is one the person finishes in their own browser", () => {
  for (const url of [
    "https://accounts.google.com/v3/signin/challenge/pk?continue=x",
    "https://github.com/login/oauth/authorize?client_id=x",
    "https://github.com/sessions/two-factor/webauthn",
    "https://appleid.apple.com/auth/authorize",
    "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
  ]) assert.equal(needsOwnBrowser(url), true, url);
  for (const url of [
    "http://localhost:3000/login",
    "https://github.com/naidx0/nova/pull/1",
    "https://github.com/login-help",
    "https://accounts.google.com.evil.test/signin",
    "http://accounts.google.com/signin",
    "not a url",
    "",
  ]) assert.equal(needsOwnBrowser(url), false, url);
});
