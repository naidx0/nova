import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire, register } from "node:module";
import { inflateSync } from "node:zlib";
import { renderToStaticMarkup } from "react-dom/server";

// Pages import a stylesheet and logo files, which only the bundler reads: here each is an empty module.
register(
  "data:text/javascript," +
    encodeURIComponent(
      'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; return next(url, context); }',
    ),
);
const g = globalThis as any;
g.window = g;
g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
const bridge = {
  nova: { call: async () => null, listen: () => () => {}, folder: async () => undefined, preview: async () => {} },
};
Object.assign(g, bridge);

const pages = await import("../src/pages");
const roster = await import("../src/roster");
const api = await import("../src/api");
const logos = await import("../src/connectors_logos");

const file = (rel: string) => readFileSync(new URL("../" + rel, import.meta.url));
const text = (rel: string) => file(rel).toString("utf8");

// product-copy: begin (the app's own icon files)
test("the app ships Nova's own icon: a PNG, a Windows .ico and a macOS .icns", () => {
  const png = file("icons/nova.png");
  assert.equal(png.subarray(1, 4).toString("latin1"), "PNG");
  assert.deepEqual([png.readUInt32BE(16), png.readUInt32BE(20)], [512, 512], "a 512 px square");
  const ico = file("icons/nova.ico");
  assert.deepEqual([ico.readUInt16LE(0), ico.readUInt16LE(2)], [0, 1], "an icon resource");
  const sizes = Array.from({ length: ico.readUInt16LE(4) }, (_, i) => ico[6 + i * 16] || 256);
  for (const s of [16, 32, 48, 256]) assert.ok(sizes.includes(s), "the .ico holds " + s + " px");
  const icns = file("icons/nova.icns");
  assert.equal(icns.subarray(0, 4).toString("latin1"), "icns");
  assert.equal(icns.readUInt32BE(4), icns.length, "the .icns header gives its own length");
  const types: string[] = [];
  for (let at = 8; at < icns.length; at += icns.readUInt32BE(at + 4)) types.push(icns.subarray(at, at + 4).toString("latin1"));
  for (const t of ["ic07", "ic08", "ic09", "ic10"]) assert.ok(types.includes(t), "the .icns holds " + t);
});

/** The box of a PNG's pixels that are not fully clear, as [left, top, right, bottom], and its width. */
function inked(png: Buffer) {
  const chunks: Buffer[] = [];
  let width = 0, height = 0;
  for (let at = 8; at < png.length; at += 12 + png.readUInt32BE(at)) {
    const type = png.subarray(at + 4, at + 8).toString("latin1"), body = png.subarray(at + 8, at + 8 + png.readUInt32BE(at));
    if (type === "IHDR") {
      [width, height] = [body.readUInt32BE(0), body.readUInt32BE(4)];
      assert.deepEqual([body[8], body[9], body[12]], [8, 6, 0], "8-bit RGBA, not interlaced");
    }
    if (type === "IDAT") chunks.push(body);
  }
  const raw = inflateSync(Buffer.concat(chunks)), stride = width * 4;
  let prev = Buffer.alloc(stride);
  const box = [width, height, -1, -1];
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)], line = Buffer.from(raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1)));
    for (let i = 0; i < stride; i++) {
      const a = i >= 4 ? line[i - 4] : 0, b = prev[i], c = i >= 4 ? prev[i - 4] : 0;
      const p = a + b - c, [pa, pb, pc] = [Math.abs(p - a), Math.abs(p - b), Math.abs(p - c)];
      line[i] += [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][filter];
      if (i % 4 === 3 && line[i] > 0) {
        const x = (i - 3) / 4;
        box[0] = Math.min(box[0], x); box[1] = Math.min(box[1], y); box[2] = Math.max(box[2], x); box[3] = Math.max(box[3], y);
      }
    }
    prev = line;
  }
  return { box, width };
}

test("the macOS icon sits inside Apple's icon grid, and the Windows one fills its tile", () => {
  // Drawn edge to edge, the Dock showed the icon a fifth larger than every other app. Apple's grid keeps the squircle to
  // 824 of 1024 px, centred on a clear canvas; Windows adds its own margin, so the .ico stays full bleed.
  const grid = (width: number) => {
    const margin = Math.round((width * (1024 - 824)) / 2048);
    return [margin, margin, width - margin - 1, width - margin - 1];
  };
  const png = inked(file("icons/nova.png"));
  assert.deepEqual(png.box, grid(png.width), "nova.png keeps a clear tenth on each side");
  const icns = file("icons/nova.icns");
  for (let at = 8; at < icns.length; at += icns.readUInt32BE(at + 4)) {
    if (icns.subarray(at, at + 4).toString("latin1") !== "ic10") continue;
    const big = inked(icns.subarray(at + 8, at + icns.readUInt32BE(at + 4)));
    assert.equal(big.width, 1024);
    assert.deepEqual(big.box, grid(1024), "the bundle's 1024 px icon keeps the grid too");
  }
  const ico = file("icons/nova.ico");
  const entry = Array.from({ length: ico.readUInt16LE(4) }, (_, i) => 6 + i * 16).find((e) => ico[e] === 0)!;
  const tile = inked(ico.subarray(ico.readUInt32LE(entry + 12), ico.readUInt32LE(entry + 12) + ico.readUInt32LE(entry + 8)));
  assert.deepEqual(tile.box, [0, 0, 255, 255], "the 256 px .ico image fills its tile");
  // The v2 Dock icon, not the v1 day icon.
  assert.match(text("icon.mjs"), /docs\/design\/v2\/brand\/orbital-aperture-dock-dark\.svg/);
  assert.doesNotMatch(text("icon.mjs"), /nova-icon-day/);
});

test("the window, the Dock and the packaged bundle wear Nova's icon, not Electron's", () => {
  const main = text("main.cjs");
  assert.match(main, /icon:\s*appIcon/, "the window is given the icon (the Windows taskbar shows it)");
  // Only a source run sets it: a packaged Nova.app's Dock reads the bundle's own nova.icns, and setting the PNG over it
  // drew the icon without the system's Dock treatment.
  assert.match(main, /if \(!app\.isPackaged\) app\.dock\?\.setIcon\(/, "the Dock shows it while the app runs from source");
  const pack = text("package.mjs");
  assert.match(pack, /"icons"/, "the icons are staged beside main.cjs");
  assert.match(pack, /CFBundleIconFile:\s*"nova\.icns"/, "the bundle names its own icon");
  assert.match(pack, /Resources", "nova\.icns"/, "and carries it in Resources");
});

// product-copy: end

test("every listed provider has its own logo, drawn in the text colour", () => {
  for (const id of ["claude", "codex", "grok", "cursor", "opencode", "antigravity", "devin", "kiro", "fx", "pi"]) {
    const html = renderToStaticMarkup(<logos.ProviderLogo id={id} />);
    assert.match(html, new RegExp('data-logo="' + id + '"'), id);
    assert.match(html, /bg-current/, id + " is a mask filled with currentColor");
  }
  assert.match(renderToStaticMarkup(<logos.ProviderLogo id="someone-else" />), /<svg/, "an unknown provider keeps the plug");
  assert.doesNotMatch(text("src/connectors_logos.tsx"), /#[0-9a-f]{3,8}\b/i, "no raw colour");
});

const model = (id: string, name: string, label?: string) => ({ id, name, label, efforts: [] as string[] });
// What Claude Code's initialize list gives (tests/fixtures/fake-bins/fake-claude): the `default` alias and `opus` are
// one model, Opus 5.5, so both read "Opus 5.5".
const claudeModels = [
  model("default", "Default", "Opus 5.5"),
  model("opus", "Opus 5.5"),
  model("fable", "Fable 5.2"),
  model("claude-fable-5-1", "Fable 5.1"),
  model("claude-opus-4-8", "Opus 4.8"),
  model("claude-opus-4-7", "Opus 4.7"),
  model("claude-sonnet-4-6", "Sonnet 4.6"),
  model("opusplan", "Opus Plan"),
];

test("two models never share a name: the default alias says it is the default", () => {
  const names = api.modelLabels(claudeModels);
  assert.equal(names.get("default"), "Opus 5.5 (default)");
  assert.equal(names.get("opus"), "Opus 5.5");
  assert.equal(new Set(names.values()).size, claudeModels.length, "every name is distinct");
  const twins = api.modelLabels([model("a", "Same"), model("b", "Same")]);
  assert.notEqual(twins.get("a"), twins.get("b"), "any other pair is told apart too");
});

test("a provider's model list leads with current models and folds the older ones", () => {
  const { current, older } = api.providerModels(claudeModels);
  assert.deepEqual(current.map((m) => m.label), ["Opus 5.5 (default)", "Opus 5.5", "Fable 5.2", "Fable 5.1", "Opus Plan"]);
  assert.deepEqual(older.map((m) => m.label), ["Opus 4.8", "Opus 4.7", "Sonnet 4.6"]);
});

test("a hidden provider leaves the model picker, unless the thread already runs on it", () => {
  const providers = [{ id: "claude" }, { id: "codex" }, { id: "pi" }] as any[];
  assert.deepEqual(api.visibleProviders(providers, ["pi"]).map((p) => p.id), ["claude", "codex"]);
  assert.deepEqual(api.visibleProviders(providers, ["pi"], "pi").map((p) => p.id), ["claude", "codex", "pi"]);
  assert.deepEqual(api.visibleProviders(providers, undefined).map((p) => p.id), ["claude", "codex", "pi"]);
});

const providers = [
  { id: "claude", name: "Claude Code", plan: "", source: "cli", login: ["auth", "login"], models: claudeModels },
  { id: "codex", name: "Codex", plan: "", models: [model("gpt-6.1-sol", "GPT 6.1 Sol")] },
  { id: "kiro", name: "Kiro", plan: "", models: [] },
] as any[];
const accounts = [
  {
    provider: "claude",
    accounts: [
      { id: "acc_work", provider: "claude", name: "Work", identity: "ana@example.com", plan: "Max", is_default: true, sign_in: "signed_in", connected_as: "cli_sign_in" },
      { id: "acc_home", provider: "claude", name: "Home", sign_in: "signed_in", connected_as: "cli_sign_in" },
    ],
  },
];

// These fixtures have added all three providers. A catalog entry on its own no longer makes a row.
const added = providers.map(p => p.id);

// The summary keeps account identities and setup details private until the row is opened.
const rows = (html: string) => [...html.matchAll(/<button type="button" class="providerCard"[^>]*>/g)].map((m) => m[0]);
const order = (html: string) =>
  [...html.matchAll(/class="providerCard"[^>]*data-provider="([^"]+)"|class="providerPanel"[^>]*data-provider="([^"]+)"/g)].map(
    (m) => (m[1] ? m[1] : "panel:" + m[2]),
  );
const efforts = ["low", "medium", "high"];
const withEfforts = [
  { ...providers[0], models: claudeModels.map((m) => (m.id === "fable" ? { ...m, efforts } : m)) },
  providers[1],
  { ...providers[2], models: [model("kiro-1", "Kiro 1")] },
];

test("only local choices reach rows and pickers, even with a retained CLI account and a refreshed catalog", () => {
  const machines = [{ this: true, providers: withEfforts }];
  const check = (configured: string[], extra: string[], hidden: string[], ids: string[]) => {
    const catalog = { providers: withEfforts, configured, accounts, defaults: { default: null, efforts: {} } };
    const local = api.localProviders(catalog, { ...api.initial, added: extra, hidden });
    assert.deepEqual(api.visibleProviders(local, hidden, "claude").map(p => p.id), ids);
    assert.deepEqual(roster.pilotProviders(local, machines, hidden).map(p => p.id), ids);
    const props = { providers: withEfforts, added: [...configured, ...extra], hidden, accounts, refresh() {} };
    const html = renderToStaticMarkup(<pages.ProviderSettings {...props} />);
    assert.deepEqual(order(html), ids);
    assert.match(html, ids.includes("claude") ? /2 signed in/ : /0 signed in/);
    return renderToStaticMarkup(<pages.ProviderSettings {...props} startAdding />);
  };
  assert.match(check([], [], [], []), /aria-label="Add Claude Code"/);
  check(["codex"], ["claude"], [], ["claude", "codex"]);
  assert.match(check(["codex"], ["claude"], ["removed:claude"], ["codex"]), /aria-label="Restore Claude Code"/);
  check([], [], [], []);
});

test("Settings > Providers starts with compact rows and keeps account and model details behind disclosure", () => {
  const html = renderToStaticMarkup(
    <pages.ProviderSettings added={added}
      providers={withEfforts}
      accounts={accounts}
      refresh={() => {}}
      hidden={["codex"]}
      hide={() => {}}
      defaults={{ default: { provider: "claude", model: "fable", effort: "high" }, efforts: {} }}
    />,
  );
  assert.match(html, /class="group providerList"/);
  assert.deepEqual(order(html), ["claude", "codex", "kiro"], "one row per provider, in order, and no detail yet");
  for (const row of rows(html)) assert.match(row, /aria-expanded="false"/, "every row starts closed");
  const [claude, codex] = html.split(/<button type="button" class="providerCard"/).slice(1);
  assert.match(claude, /data-logo="claude"/);
  assert.match(claude, />Claude Code</);
  assert.match(claude, /data-state="ready"/, "Claude has an account that can run");
  assert.match(claude, />Signed in</);
  assert.match(claude, />2 accounts</);
  assert.doesNotMatch(html, /Work|Home|ana@example|Fable|>High<|\d+ models?|Version/);
  const plan = accounts[0].accounts[0].plan;
  assert.ok(plan && !html.includes(plan), "the plan stays in the detail");
  assert.match(codex, /data-state="none"/, "Codex has no account");
  assert.match(codex, />No account</);
  assert.match(codex, />Hidden</, "the row says which provider the model picker leaves out");
  assert.match(codex, /aria-label="Hide Codex from list"/);
  assert.doesNotMatch(html, /\u00b7/, "no middle dots");
  // The header's actions are the same small squarish button as "Add account", not a full-width primary block.
  // Changed expectation: that button was a round pill; the page's actions are one squarish family now.
  assert.match(html, /<button class="sq row"[^>]*><svg[^]*?<\/svg>Add provider<\/button>/);
  assert.match(html, /<button class="sq row"[^>]*><svg[^]*?<\/svg>Refresh models<\/button>/);
  assert.doesNotMatch(html, /class="sq solid"[^>]*>[^]*?Add provider/);
});

test("Remove from list survives a reload in Settings and both model pickers, then Add provider restores it", async () => {
  const { JSDOM } = createRequire(import.meta.url)("jsdom");
  const dom = new JSDOM("<main></main>", { url: "https://example.test" });
  const { document, localStorage } = dom.window as Window;
  const host = document.querySelector("main")!;
  const machines = [{ this: true, providers: withEfforts }];
  const original = ["claude/fable"];
  const load = () => JSON.parse(localStorage.getItem("appearance") || "{}").hidden || original;
  const check = (ids: string[]) => {
    assert.deepEqual(order(host.innerHTML), ids);
    assert.deepEqual(api.visibleProviders(withEfforts, load(), "kiro").map(p => p.id), ids);
    assert.deepEqual(roster.pilotProviders(withEfforts, machines, load()).map(p => p.id), ids);
  };
  const click = async (label: string) => {
    const button = [...host.querySelectorAll("button")].find(b => b.getAttribute("aria-label") === label || b.textContent === label);
    assert.ok(button, label);
    await React.act(async () => button.click());
  };
  const previous = g.window;
  g.window = Object.assign(dom.window, bridge);
  g.document = document;
  g.IS_REACT_ACT_ENVIRONMENT = true;
  const { createRoot } = await import("react-dom/client");
  const root = createRoot(host);
  function Settings({ catalog = withEfforts }) {
    const [hidden, set] = React.useState<string[]>(load);
    return <pages.ProviderSettings added={added} providers={catalog} accounts={accounts} refresh={() => {}} hidden={hidden}
      hide={(hidden) => {
        localStorage.setItem("appearance", JSON.stringify({ hidden }));
        set(hidden);
      }} />;
  }
  try {
    await React.act(async () => root.render(<Settings />));
    check(["claude", "codex", "kiro"]);
    const row = (id: string) => host.querySelector<HTMLButtonElement>(`button[data-provider="${id}"]`)!;
    await React.act(async () => row("claude").click());
    assert.equal(row("claude").getAttribute("aria-expanded"), "true");
    await React.act(async () => row("kiro").click());
    assert.equal(row("claude").getAttribute("aria-expanded"), "false");
    assert.equal(host.querySelector(".providerPanel")?.getAttribute("data-provider"), "kiro");
    await click("Close Kiro");
    assert.ok(document.activeElement === row("kiro"), "Close returns focus to the disclosure");
    await React.act(async () => row("kiro").click());
    await click("Hide Kiro from list");
    check(["claude", "codex"]);
    await React.act(async () => root.render(<Settings key="reload" />));
    check(["claude", "codex"]);
    await click("Add provider");
    await click("Restore Kiro");
    check(["claude", "codex", "kiro"]);
    assert.deepEqual(load(), original, "individual model choices survive");
    await click("Hide Claude Code from list");
    // An account can outlive the CLI that supplied its models.
    await React.act(async () => root.render(<Settings key="account-only" catalog={[]} />));
    assert.deepEqual(order(host.innerHTML), []);
    await click("Add provider");
    await click("Restore " + api.label("claude"));
    assert.deepEqual(order(host.innerHTML), ["claude"]);
    assert.match(host.textContent!, /2 accounts/);
    assert.deepEqual(load(), original);
  } finally {
    await React.act(() => root.unmount());
    dom.window.close();
    g.window = previous;
    delete g.document;
    delete g.IS_REACT_ACT_ENVIRONMENT;
  }
});

test("a row flags a waiting update and leaves versions in the detail", () => {
  const props = { id: "claude", name: "Claude Code", accounts: [], hidden: false, open: false, toggle: () => {} };
  const fresh = renderToStaticMarkup(
    <pages.ProviderCard {...props} cli={{ name: "claude", version: "2.1.0", latest: "2.1.0", available: false, auto: true, can_update: true }} />,
  );
  assert.doesNotMatch(fresh, /Version|2\.1\.0/);
  assert.doesNotMatch(fresh, /Update available/);
  const behind = renderToStaticMarkup(
    <pages.ProviderCard {...props} cli={{ name: "claude", version: "2.1.0", latest: "2.2.0", available: true, auto: false, can_update: true }} />,
  );
  assert.match(behind, />Update available</);
  assert.match(behind, /class="providerChevron"/, "a chevron says the row opens");
  const opened = renderToStaticMarkup(<pages.ProviderCard {...props} open />);
  assert.match(opened, /aria-expanded="true" aria-controls="provider-panel"/);
});

test("the open provider's detail immediately follows its own row", () => {
  const html = (open: string) =>
    renderToStaticMarkup(<pages.ProviderSettings added={added} providers={withEfforts} accounts={accounts} refresh={() => {}} startOpen={open} />);
  assert.deepEqual(order(html("claude")), ["claude", "panel:claude", "codex", "kiro"], "under Claude");
  assert.deepEqual(order(html("codex")), ["claude", "codex", "panel:codex", "kiro"], "under Codex");
  assert.deepEqual(order(html("kiro")), ["claude", "codex", "kiro", "panel:kiro"], "under Kiro");
  assert.deepEqual(order(html("missing")), added, "an id no longer listed opens nothing");
  const [before, panel] = html("codex").split('class="providerPanel"');
  assert.match(before, /aria-expanded="true" aria-controls="provider-panel"[^>]*data-provider="codex"/, "the open row says so");
  assert.equal(before.match(/aria-expanded="true"/g)?.length, 1, "only one row is open");
  assert.match(panel, /^ id="provider-panel"/);
  assert.match(panel, /aria-label="Close Codex"/, "the detail can be closed from inside it too");
});

test("pressing a row opens it, another row switches, and pressing it again closes it", () => {
  assert.equal(pages.toggleProvider("", "claude"), "claude");
  assert.equal(pages.toggleProvider("claude", "codex"), "codex");
  assert.equal(pages.toggleProvider("codex", "codex"), "");
});

test("an open provider's detail keeps its CLI, accounts and models", () => {
  const html = renderToStaticMarkup(
    <pages.ProviderSettings added={added} providers={providers} accounts={accounts} refresh={() => {}} hidden={["codex"]} hide={() => {}} startOpen="claude" />,
  );
  const detail = html.split('class="providerPanel"')[1].split('class="providerCard"')[0];
  assert.ok(detail, "Claude's detail is open");
  assert.doesNotMatch(detail, /data-logo="codex"/, "only the open provider's detail is drawn");
  assert.match(detail, /role="switch" class="[^"]*" aria-label="Show Claude Code in the model picker" aria-checked="true"/);
  // Accounts: this provider's only, which is the default, its plan, and what can be done with each.
  assert.match(detail, /Accounts on this computer/);
  assert.match(detail, />Work<[^]*>Default<[^]*ana@example\.com/);
  assert.match(detail, /aria-label="Refresh Work"/, "each account refreshes on its own");
  assert.match(detail, /aria-label="Refresh Home"/);
  assert.match(detail, /aria-label="Rename Home"/);
  assert.match(detail, /aria-label="Remove Home"/);
  assert.equal(detail.match(/Make default/g)?.length, 1, "the default account is not offered it again");
  assert.match(detail, />Default</);
  assert.match(detail, new RegExp(">" + accounts[0].accounts[0].plan + "<"), "the plan is shown");
  assert.match(detail, /Add account/);
  // Models: one row each, current first with the older folded, each with its own switch, and the default for new chats.
  assert.match(detail, /Default for new chats/);
  assert.match(detail, /aria-label="Show Opus 5\.5 \(default\) in the model picker" aria-checked="true"/);
  assert.match(detail, /Show older models \(3\)/);
  assert.equal(detail.match(/>Opus 5\.5</g)?.length, 1, "Opus 5.5 is listed once by that name");
  assert.doesNotMatch(detail, />Opus 4\.8</, "older models stay folded");
});

// Live testing: an account's actions were round pills, three of them icons alone, and remove was an X that read as close,
// so taking a provider away was hard to find. Every action in a provider's detail is now one squarish washed button,
// 32 px tall with 2 px corners, an icon alone only where a title names it, and remove says "Remove" in the danger colour.
const css = text("src/theme.css").replace(/\r\n/g, "\n");
const rule = (selector: string) => {
  const at = css.indexOf("\n" + selector + " {\n");
  assert.ok(at >= 0, selector);
  return css.slice(at, css.indexOf("\n}", at));
};
test("a provider's detail gives every action the same squarish button, and Remove is labelled and red", () => {
  const html = renderToStaticMarkup(
    <pages.ProviderSettings added={added} providers={providers} accounts={accounts} refresh={() => {}} startOpen="claude" />,
  );
  const detail = html.split('class="providerPanel"')[1].split('class="providerCard"')[0];
  assert.doesNotMatch(detail, /class="pill/, "no round pill left in the detail");
  for (const who of ["Work", "Home"]) {
    assert.match(detail, new RegExp('<button class="sq row icon" title="Refresh sign-in, plan and limits" aria-label="Refresh ' + who + '"'));
    assert.match(detail, new RegExp('<button class="sq row icon" title="Rename" aria-label="Rename ' + who + '"'));
    assert.match(detail, new RegExp('<button class="sq row danger" aria-label="Remove ' + who + '"><svg[^]*?</svg>Remove</button>'));
  }
  assert.match(detail, /<button class="sq row">Make default<\/button>/);
  assert.match(detail, /<button class="sq row"><svg[^]*?<\/svg>Add account<\/button>/);
  // The provider itself goes from beside Add account, with all its accounts.
  assert.match(detail, /<button class="sq row danger"><svg[^]*?<\/svg>Remove Claude Code<\/button>/);
  assert.match(detail, /<button type="button" class="sq ghost" title="Close" aria-label="Close Claude Code">/);
  // A provider with no account has nothing to remove.
  const empty = renderToStaticMarkup(<pages.ProviderSettings added={added} providers={providers} accounts={accounts} refresh={() => {}} startOpen="codex" />);
  assert.doesNotMatch(empty.split('class="providerPanel"')[1], /Remove/);
  // Each confirmation keeps the same family: Cancel washed, Remove solid red, and Save on a rename solid.
  const src = text("src/pages.tsx");
  const panel = src.slice(src.indexOf("function ProviderDetail("), src.indexOf("export function CliUpdateRows("));
  assert.equal(panel.match(/className="sq row solid danger"/g)?.length, 2, "an account's and the provider's Remove");
  // The provider's confirmation shows only while it has accounts, so it never asks to remove "0 accounts".
  assert.match(panel, /\{removing === \x22\*\x22 && !!accounts\.length \? \(/);
  assert.match(panel, /className="sq row solid" disabled=\{!!busy \|\| !draft\.trim\(\)\}>\s*Save/);
  assert.doesNotMatch(panel, /className="(?:pill|sq solid)"/);
  // The family: a compact washed square, an icon alone a 32 px square, danger red at rest and on hover.
  const row = rule("button.sq.row");
  for (const d of ["min-height: 32px", "min-width: 32px", "padding: 0 12px", "font-size: var(--f12)", "backdrop-filter: none", "white-space: nowrap"])
    assert.ok(row.includes(d + ";"), d);
  // Only a button marked as an icon is squared: a selector like svg:only-child also caught "<svg/>Remove", whose
  // label is a text node, and squeezed it into 32 px.
  assert.match(rule("button.sq.row.icon"), /width: 32px;[^]*padding: 0;/);
  assert.doesNotMatch(css, /button\.sq\.row:has/);
  assert.equal(detail.match(/class="sq row icon"/g)?.length, 4, "the two accounts' Refresh and Rename, nothing with a label");
  assert.match(rule("button.sq.danger"), /color: var\(--del-text\);/);
  assert.match(rule("button.sq.danger:not(:disabled):hover"), /background: color-mix\(in srgb, var\(--del-text\) 14%, transparent\);/);
  assert.match(rule("button.sq.solid.danger"), /background: var\(--del-text\);[^]*color: var\(--bg\);/);
});

test("a provider row's account count follows its accounts as they are removed", () => {
  const props = { id: "claude", name: "Claude Code", hidden: false, open: false, toggle: () => {} };
  const [work, home] = accounts[0].accounts;
  assert.match(renderToStaticMarkup(<pages.ProviderCard {...props} accounts={[work, home]} />), />2 accounts</);
  const one = renderToStaticMarkup(<pages.ProviderCard {...props} accounts={[home]} />);
  assert.doesNotMatch(one, /\d+ accounts?</, "no count left over once one account remains");
  assert.match(one, />Signed in</);
  assert.doesNotMatch(one, />Home</);
  const expired = renderToStaticMarkup(<pages.ProviderCard {...props} accounts={[{ ...home, sign_in: "expired" }]} />);
  assert.match(expired, />Needs sign-in</);
  const none = renderToStaticMarkup(<pages.ProviderCard {...props} accounts={[]} />);
  assert.doesNotMatch(none, /\d+ accounts?</);
  assert.match(none, />No account</);
  assert.match(none, /data-state="none"/);
  // A custom provider is listed by its accounts alone: with its last one removed, its row goes. The engine groups
  // accounts from their rows (crates/core/src/accounts.rs by_provider), so a provider with none sends no group at all.
  const lab = [{ provider: "custom:lab", accounts: [{ id: "acc_lab", provider: "custom:lab", name: "Lab", sign_in: "signed_in", connected_as: "api_key" }] }];
  // Only the providers with models are selected in this fixture, plus the account-only custom provider.
  const listed = (groups: any[]) => {
    const ids = [...providers.filter(p => p.models.length).map(p => p.id), ...groups.map(g => g.provider)];
    return order(renderToStaticMarkup(<pages.ProviderSettings added={ids} providers={providers} accounts={groups} refresh={() => {}} />));
  };
  assert.deepEqual(listed(lab), ["claude", "codex", "custom:lab"]);
  assert.deepEqual(listed([]), ["claude", "codex"]);
});

test("a provider's detail names its default model and a hidden model is switched off", () => {
  const html = renderToStaticMarkup(
    <pages.ProviderSettings added={added}
      providers={withEfforts}
      accounts={accounts}
      refresh={() => {}}
      hidden={["claude/claude-fable-5-1"]}
      hide={() => {}}
      defaults={{ default: { provider: "claude", model: "fable", effort: "high" }, efforts: {} }}
      startOpen="claude"
    />,
  );
  assert.match(html, /aria-label="Model and effort"/, "the default model and effort can be changed here");
  assert.match(html, />Fable 5\.2<[^]*>High</);
  assert.match(html, /aria-label="Show Fable 5\.1 in the model picker" aria-checked="false"/);
  assert.match(html, /aria-label="Show Fable 5\.2 in the model picker" aria-checked="true"/);
});

test("a hidden model leaves the model picker, unless the thread already runs on it", () => {
  const providers = [{ id: "claude", models: [model("a", "A"), model("b", "B")] }] as any[];
  const ids = (list: any[]) => list[0].models.map((m: any) => m.id);
  assert.deepEqual(ids(api.visibleProviders(providers, ["claude/b"])), ["a"]);
  assert.deepEqual(ids(api.visibleProviders(providers, ["claude/b"], "claude", "b")), ["a", "b"]);
  assert.equal(api.visibleProviders(providers, ["codex/b"])[0], providers[0], "nothing hidden: the same provider");
});

test("choosing a provider to add lists each with its logo", () => {
  const html = renderToStaticMarkup(<pages.ProviderSettings added={added} providers={providers} accounts={[]} refresh={() => {}} startAdding />);
  assert.match(html, /Choose a provider/);
  for (const id of ["claude", "codex", "kiro"]) assert.match(html, new RegExp('data-logo="' + id + '"'));
});

test("configure explains each shipped provider with its program and actual model availability", () => {
  const registry = JSON.parse(text("../crates/core/src/providers.json"));
  for (const provider of registry.providers) {
    const html = renderToStaticMarkup(<pages.ProviderSetup provider={provider} name="" rename={() => {}}
      busy="" back={() => {}} cancel={() => {}} check={() => {}} connect={() => {}} />);
    assert.ok(html.includes(provider.plan), provider.id);
    assert.ok(html.includes("<code>" + provider.bin[0] + "</code>"), provider.id);
    assert.doesNotMatch(html, /Applications\//);
    if (provider.models.length) assert.ok(html.includes(provider.models[0].label || provider.models[0].name), provider.id);
    else assert.match(html, /after you connect/);
  }
});

test("the configure step names the account, says whether the CLI is ready, and can sign in, go back or cancel", () => {
  const props = { name: "", rename: () => {}, busy: "", back: () => {}, cancel: () => {}, check: () => {}, connect: () => {} };
  const ready = renderToStaticMarkup(
    <pages.ProviderSetup {...props} provider={providers[0]} probe={{ installed: true, version: "2.1.0", auth: { status: "unauthenticated" } }} />,
  );
  assert.match(ready, /data-logo="claude"/);
  assert.match(ready, /aria-label="Account name"/);
  assert.match(ready, /Installed, 2\.1\.0/);
  assert.match(ready, />Sign in</);
  assert.match(ready, />Back</);
  assert.match(ready, />Cancel</);
  const missing = renderToStaticMarkup(<pages.ProviderSetup {...props} provider={providers[2]} probe={{ installed: false }} />);
  assert.match(missing, /Kiro is not installed on this computer/);
  assert.doesNotMatch(missing, />Sign in</, "nothing to sign in to yet");
  assert.match(missing, />Check again</);
  const checking = renderToStaticMarkup(<pages.ProviderSetup {...props} provider={providers[2]} probe={undefined} busy="Checking provider" />);
  assert.match(checking, /Checking Kiro/);
});

// Hiding a sibling model hands the picker a copy of the provider (visibleProviders), so the picker tells its current row
// by id: compared by object, the thread's own model lost its check mark as soon as any other model was hidden.
test("the picker's current model stays marked when a sibling model is hidden", () => {
  const claude = { id: "claude", name: "Claude Code", plan: "", models: [model("a", "A"), model("b", "B")] } as any;
  const [shown] = api.visibleProviders([claude], ["claude/b"], "claude", "a");
  assert.notEqual(shown, claude, "the picker gets a copy");
  assert.ok(api.samePick(claude, claude.models[0], shown, shown.models[0]), "the thread's model is still current");
  assert.ok(!api.samePick(claude, claude.models[0], shown, model("b", "B")), "control: another model is not");
  assert.ok(!api.samePick(claude, claude.models[0], { id: "codex" }, claude.models[0]), "control: nor another provider");
});
