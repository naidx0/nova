#!/usr/bin/env node
// Writes the Nova brand book, a page-by-page guide, from the values the app ships with:
// colours, sizes and curves from ../tokens.json (equal to desktop/src/theme.css), the Pilots from
// desktop/src/bots.json, the icons from desktop/src/icons.tsx, the mark from the v2 brand folder and the
// wordmark from the homepage. Nothing in the book is typed twice.
//
//   node docs/brand/v2/book/build.mjs          writes index.html beside this file
//   node docs/brand/v2/book/build.mjs --pdf    also prints target/brand/nova-brand-book.pdf
//   node docs/brand/v2/book/build.mjs --out f  writes the page to f instead (scripts/brand-book.test.mjs)
//
// The stills in stills/ are shots of the real app (npm run capture --prefix desktop) and the built site.
import { readFileSync, writeFileSync, existsSync, mkdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, "../../../..");
const read = (p) => readFileSync(join(root, p), "utf8");

const tokens = JSON.parse(read("docs/brand/v2/tokens.json"));
const bots = JSON.parse(read("desktop/src/bots.json"));
const mark = read("docs/design/v2/brand/orbital-aperture.svg").replace(/<svg[^>]*>/, "").replace("</svg>", "");
const tileLight = read("docs/design/v2/brand/orbital-aperture-tile-light.svg");
const tileDark = read("docs/design/v2/brand/orbital-aperture-tile-dark.svg");
const font = (f) => readFileSync(join(root, "desktop/src/fonts", f)).toString("base64");

// The homepage's NOVA wordmark (site/src/landing/Halftone.tsx), drawn on its 400 by 108 drafting grid.
const halftone = read("site/src/landing/Halftone.tsx");
const glyphBlock = /const glyphs = new Path2D\(\[([\s\S]*?)\]\.join/.exec(halftone);
if (!glyphBlock) throw new Error("The wordmark's glyphs moved out of site/src/landing/Halftone.tsx");
const wordmarkD = [...glyphBlock[1].matchAll(/'([^']+)'/g)].map((m) => m[1]).join(" ");

// Phosphor Regular paths as the app draws them (desktop/src/icons.tsx).
const iconSrc = read("desktop/src/icons.tsx");
const icons = Object.fromEntries(
  [...iconSrc.matchAll(/export const (\w+) = glyph\(\s*"([^"]+)"/g)].map((m) => [m[1], m[2]]),
);

const L = tokens.light, D = tokens.dark;
for (const t of ["--bg", "--plan", "--t1", "--add-text", "--del-text", "--mark-azure", "--u0"]) {
  if (!L[t] || !D[t]) throw new Error("tokens.json has no " + t);
}

// ---------- helpers ----------
const esc = (s) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");
const vars = (set) =>
  Object.entries(set)
    .filter(([k]) => k.startsWith("--") && !k.startsWith("--default"))
    .map(([k, v]) => `${k}:${v};`)
    .join("");
const markSvg = (size, extra = "") =>
  `<svg class="mark" viewBox="0 0 100 100" width="${size}" height="${size}" fill="currentColor" aria-hidden="true" ${extra}>${mark}</svg>`;
const wordmark = (h) =>
  `<svg class="wordmark" viewBox="8 16 384 76" height="${h}" fill="currentColor" fill-rule="evenodd" aria-label="NOVA"><path d="${wordmarkD}"/></svg>`;
const lockup = (h) => `<span class="lockup" style="--h:${h}px">${markSvg(h * 1.18)}${wordmark(h)}</span>`;
const icon = (name, size = 20) => {
  if (!icons[name]) throw new Error("No icon " + name + " in desktop/src/icons.tsx");
  return `<svg viewBox="0 0 256 256" width="${size}" height="${size}" fill="currentColor" aria-hidden="true"><path d="${icons[name]}"/></svg>`;
};
// Eye heights and lifts per mood, as eyesOf in desktop/src/roster.tsx.
function eyes(mood, y) {
  if (mood === "waiting") return [[6.4, y - 9], [6.4, y - 9]];
  if (mood === "working") return [[11.2, y - 4.05], [11.2, y - 4.05]];
  if (mood === "thinking") return [[7.2, y - 0.4], [14.3, y - 7.15]];
  return [[14.3, y - 7.15], [14.3, y - 7.15]];
}
function pilot(shape, colour, mood = "idle", size = 56) {
  const s = bots.shapes.find((b) => b.id === shape) || bots.shapes[shape];
  const eyeMarks =
    mood === "happy"
      ? [39, 61].map((x) => `<path d="M${x - 4.5} ${s.eye + 2} Q${x} ${s.eye - 6} ${x + 4.5} ${s.eye + 2}" fill="none" stroke="var(--bg)" stroke-width="3.2" stroke-linecap="round"/>`).join("")
      : eyes(mood, s.eye).map(([h, y], i) => `<rect x="${(i ? 61 : 39) - 2.6}" y="${y}" width="5.2" height="${h}" rx="2.6" fill="var(--bg)"/>`).join("");
  const cue = mood === "waiting" ? `<circle cx="88" cy="12" r="7" fill="var(--plan)" stroke="var(--bg)" stroke-width="3"/>` : "";
  return `<svg viewBox="0 0 100 100" width="${size}" height="${size}" style="color:var(${colour})" aria-hidden="true"><path fill="currentColor" d="${s.d}"/>${eyeMarks}${cue}</svg>`;
}
// A curve token drawn on a unit square: cubic-bezier() or linear() stops.
function curve(value) {
  const W = 120, H = 120, pad = 14;
  const X = (x) => pad + x * (W - 2 * pad), Y = (y) => H - pad - y * (H - 2 * pad) * 0.8;
  let d;
  const bez = /cubic-bezier\(([^)]+)\)/.exec(value);
  if (bez) {
    const [x1, y1, x2, y2] = bez[1].split(",").map(Number);
    d = `M${X(0)} ${Y(0)} C${X(x1)} ${Y(y1)} ${X(x2)} ${Y(y2)} ${X(1)} ${Y(1)}`;
  } else if (value.startsWith("linear(")) {
    const stops = value.slice(7, -1).split(",").map(Number);
    d = stops.map((v, i) => `${i ? "L" : "M"}${X(i / (stops.length - 1)).toFixed(1)} ${Y(v).toFixed(1)}`).join(" ");
  } else {
    d = `M${X(0)} ${Y(0)} L${X(1)} ${Y(1)}`;
  }
  return `<svg viewBox="0 0 ${W} ${H}" width="${W}" height="${H}" aria-hidden="true"><rect x="${pad}" y="${Y(1)}" width="${W - 2 * pad}" height="${Y(0) - Y(1)}" fill="none" stroke="var(--line2)"/><path d="${d}" fill="none" stroke="var(--t1)" stroke-width="2"/></svg>`;
}

// ---------- stills ----------
const STILLS = JSON.parse(readFileSync(join(here, "stills.json"), "utf8"));
for (const s of Object.values(STILLS)) {
  for (const f of [s.light, s.dark].filter(Boolean)) {
    if (!existsSync(join(here, "stills", f))) throw new Error("Missing still stills/" + f);
  }
}
const still = (key, mode = "light", cls = "") => {
  const s = STILLS[key];
  if (!s) throw new Error("No still " + key);
  return `<figure class="still ${cls}"><img src="stills/${s[mode]}" alt="${esc(s.alt)} (${mode})"></figure>`;
};

// ---------- pages ----------
let pageNo = 0;
const chapters = [];
function page(section, body, { dark = false, cls = "", chapter = null, at = null } = {}) {
  if (at === null) pageNo += 1;
  const n = at ?? pageNo;
  if (chapter) chapters.push([n, chapter]);
  const no = String(n).padStart(2, "0");
  return `<section class="page ${dark ? "dark" : ""} ${cls}" id="p${no}">
  <header class="run"><span>${section ? esc(section) : ""}</span><span>Nova brand book</span></header>
  ${body}
  <footer class="run"><span>${no}</span><span>${lockup(10)}</span></footer>
</section>`;
}
const eyebrow = (t) => `<p class="eyebrow">${esc(t)}</p>`;

const pages = [];

// Cover
pages.push(`<section class="page dark cover" id="p00">
  <div class="coverMark">${markSvg(420)}</div>
  <div class="coverText">
    ${wordmark(64)}
    <h1>Brand book</h1>
    <p>How Nova looks, sounds and moves, in the app and on the web.</p>
  </div>
  <footer class="run"><span>Edition 2</span><span>Values from desktop/src/theme.css</span></footer>
</section>`);

// Contents is page 01, filled after every page exists.
pages.push("@@CONTENTS@@");
pageNo = 1;

// 1. Nova
pages.push(page("Nova", `
  <div class="split">
    <div>
      ${eyebrow("What Nova is")}
      <h2 class="display">One workspace.<br>Every agent.</h2>
      <p class="lede">Nova brings a team, its coding agents and its tools into one workspace. People plan in chat, run
      work across their computers and review every change. The brand has one job: keep a calm, exact place to work
      while many agents run at once.</p>
    </div>
    <div class="quote">
      <p>An instrument, not a stage.</p>
      <p class="muted">Neutral ground, exact numbers, one colour that means a person is needed, and a mark built from
      the same geometry as the grid it sits on.</p>
    </div>
  </div>`, { chapter: "Nova" }));

// 2. Principles
const principles = [
  ["Quiet canvas, one accent", "Most of the screen is neutral. Colour means something; it is never decoration."],
  ["Space before lines", "Separate with whitespace first, hairlines second, shadows only for what floats."],
  ["Flat at rest, glass only when it floats", "What sits in the conversation is an opaque card. Only what floats over the window blurs or casts a shadow."],
  ["Motion explains, then gets out of the way", "Short, eased out, and nothing moves while it waits on a person."],
  ["Same thing, same look", "One glyph, one colour, one surface and one word per concept, everywhere it appears."],
];
pages.push(page("Principles", `
  ${eyebrow("Five principles")}
  <h2>When two choices pull apart, these decide.</h2>
  <ol class="principles">${principles.map(([t, d], i) => `<li><span class="num">0${i + 1}</span><h3>${t}</h3><p>${d}</p></li>`).join("")}</ol>`,
  { chapter: "Principles" }));

// 3. The mark
pages.push(page("The mark", `
  <div class="split">
    <div>
      ${eyebrow("The orbital aperture")}
      <h2>Eight blades around an open core.</h2>
      <p>The mark is eight triangular blades turning around a square opening, drawn on a 100 by 100 grid with
      four-fold symmetry. It reads as an aperture opening and as an orbit: many agents, one centre.</p>
      <p>It is always one flat colour, <code>currentColor</code>: ink on light, paper on dark. It is never recoloured
      with an accent, stretched, outlined or given effects.</p>
      <p class="meta">Source: docs/design/v2/brand/orbital-aperture.svg</p>
    </div>
    <div class="construction">
      <svg viewBox="-6 -6 112 112" width="460" height="460" aria-hidden="true">
        <g stroke="var(--line2)" fill="none" stroke-width=".35">
          ${[0, 25, 50, 75, 100].map((v) => `<line x1="${v}" y1="0" x2="${v}" y2="100"/><line x1="0" y1="${v}" x2="100" y2="${v}"/>`).join("")}
          <circle cx="50" cy="50" r="46"/><circle cx="50" cy="50" r="31.14"/>
          <line x1="0" y1="0" x2="100" y2="100"/><line x1="100" y1="0" x2="0" y2="100"/>
          <polygon points="18.86,50 50,18.86 81.14,50 50,81.14" stroke="var(--t3)" stroke-dasharray="1.2 1.2"/>
        </g>
        <g fill="var(--t1)">${mark}</g>
      </svg>
    </div>
  </div>`, { chapter: "The mark" }));

// 4. Mark in use
pages.push(page("The mark", `
  ${eyebrow("In use")}
  <h2>Tiles, sizes and clear space.</h2>
  <div class="tiles">
    <figure><div class="tile">${tileLight}</div><figcaption>Light tile<br><span class="meta">orbital-aperture-tile-light.svg, 1024 px, radius 236</span></figcaption></figure>
    <figure><div class="tile">${tileDark}</div><figcaption>Dark tile, the app icon<br><span class="meta">orbital-aperture-dock-dark.svg feeds desktop/icons</span></figcaption></figure>
    <figure><div class="sizes">${[96, 48, 32, 20, 16].map((s) => `<span>${markSvg(s)}<small>${s}</small></span>`).join("")}</div><figcaption>Sizes<br><span class="meta">16 px is the smallest, the favicon</span></figcaption></figure>
  </div>
  <div class="donts">
    <div><div class="dont">${markSvg(56, 'style="color:var(--plan)"')}</div><p><b>Don't</b> recolour it with the accent.</p></div>
    <div><div class="dont">${markSvg(56, 'style="transform:scaleX(1.5)"')}</div><p><b>Don't</b> stretch it.</p></div>
    <div><div class="dont">${markSvg(56, 'style="filter:drop-shadow(0 6px 6px rgba(0,0,0,.4))"')}</div><p><b>Don't</b> add shadows or effects.</p></div>
    <div><div class="dont">${markSvg(56, 'style="fill:none;stroke:currentColor;stroke-width:2"')}</div><p><b>Don't</b> outline it.</p></div>
    <div><div class="do">${markSvg(56)}</div><p><b>Do</b> keep clear space of one blade, a quarter of its width, on every side.</p></div>
  </div>`));

// 5. Wordmark
pages.push(page("Wordmark", `
  <div class="split">
    <div>
      ${eyebrow("The wordmark")}
      <h2>NOVA, cut on a drafting grid.</h2>
      <p>The wordmark is four custom capitals drawn with chamfered corners on the same grid as the mark. It is
      artwork, not type: never set "NOVA" in Geist to stand in for it.</p>
      <p>The lockup sets the mark at the cap height plus a fifth, then one blade of space, then the word. In running
      text and the interface, the name is just "Nova", in the surrounding type.</p>
      <p class="meta">Source: site/src/landing/Halftone.tsx (Signature)</p>
    </div>
    <div class="wordmarks">
      <div class="wm light">${lockup(56)}</div>
      <div class="wm darkTile">${lockup(56)}</div>
      <div class="wm light">${wordmark(40)}</div>
    </div>
  </div>`, { chapter: "Wordmark" }));

// 6-8. Colour
const sw = (t, label) => `<div class="swatch"><div class="chips"><span style="background:${L[t]}"></span><span style="background:${D[t]}"></span></div>
  <b>${label}</b><code>${t}</code><span class="meta">${L[t]} / ${D[t]}</span></div>`;
pages.push(page("Colour", `
  ${eyebrow("Neutral ground")}
  <h2>White or near black, stepped by tone.</h2>
  <p class="narrow">Surfaces step by tone; a drop shadow is only for what floats above the window. Neutral greys
  only: never cream, blue-grey or pure black. Each chip shows light, then dark.</p>
  <div class="swatches">
    ${sw("--bg", "Window")}${sw("--bg2", "Sidebar")}${sw("--s1", "Raised")}${sw("--s2", "Hover, pressed")}${sw("--s3", "Strongest fill")}
    ${sw("--card18", "List group")}${sw("--t1", "Text")}${sw("--t2", "Second text")}${sw("--t3", "Third text")}${sw("--quiet", "Muted, disabled")}
  </div>`, { chapter: "Colour" }));

pages.push(page("Colour", `
  <div class="split">
    <div>
      ${eyebrow("The one accent")}
      <h2>Violet means a person is needed.</h2>
      <p>A question waiting, an approval, a plan ready for a go-ahead, the count of what waits. It also marks keyboard
      focus and the chosen option. It is never decoration, never a running state, and nothing else competes with it
      for "needs you".</p>
      <div class="accent">
        <div style="background:${L["--plan"]}"><code>--plan</code><span>${L["--plan"]}</span></div>
        <div style="background:${D["--plan"]};color:${D["--bg"]}"><code>--plan</code><span>${D["--plan"]}</span></div>
      </div>
    </div>
    <div>
      ${eyebrow("Status")}
      <table class="status">
        <tr><td><i style="background:var(--add)"></i></td><td>Done, added lines</td><td><code>--add-text</code></td><td class="meta">${L["--add-text"]} / ${D["--add-text"]}</td></tr>
        <tr><td><i style="background:var(--del)"></i></td><td>Failed, removed lines</td><td><code>--del-text</code></td><td class="meta">${L["--del-text"]} / ${D["--del-text"]}</td></tr>
        <tr><td><i style="background:var(--warn)"></i></td><td>Warning, ahead of pace</td><td><code>--warn</code></td><td class="meta">${L["--warn"]} / ${D["--warn"]}</td></tr>
        <tr><td><i class="shim"></i></td><td>Running</td><td><code>--live</code></td><td class="meta">a shimmer on the live line, never a colour</td></tr>
      </table>
      <div class="approvalDemo"><span class="shield">${icon("Shield", 16)}</span><div><b>Run npm test in Studio?</b><span class="muted">Builder asks once</span></div><button class="sq solid">Approve</button></div>
    </div>
  </div>`));

const markTokens = ["--mark-slate", "--mark-azure", "--mark-indigo", "--mark-violet", "--mark-rose", "--mark-ember", "--mark-amber", "--mark-moss", "--mark-jade", "--mark-cyan"];
pages.push(page("Colour", `
  ${eyebrow("Palettes for marks and data")}
  <h2>Colour that names a thing, not a state.</h2>
  <div class="grid2">
    <div>
      <h3>Project marks</h3><p class="muted">One tone per project, tuned per theme.</p>
      <div class="dots">${markTokens.map((t) => `<span><i style="background:${L[t]}"></i><i style="background:${D[t]}"></i><code>${t.slice(7)}</code></span>`).join("")}</div>
    </div>
    <div>
      <h3>Usage, one colour per provider</h3><p class="muted">The same colour wherever its usage shows.</p>
      <div class="usage">
        ${[["Claude", "--u0", 68], ["Codex", "--add-text", 32], ["Gemini", "--mark-azure", 54], ["Antigravity", "--mark-cyan", 12]].map(([n, t, v]) =>
          `<div class="uRow"><span>${n}</span><div class="bar"><i style="width:${v}%;background:var(${t})"></i><b style="left:58%"></b></div><span class="num">${v}% left</span></div>`).join("")}
      </div>
      <h3>Effort</h3><div class="effort"><i></i></div><p class="meta">--effort-start, --effort-mid, --effort-end: rose into violet into indigo</p>
    </div>
  </div>`));

// 9. Type
const typeScale = [
  ["Page title", 26, 550, "-0.04em"], ["Section", 22, 550, "-0.03em"], ["Group", 19, 550, "-0.025em"],
  ["Emphasis", 14, 500, "0"], ["Body", 13, 400, "0"], ["Meta", 12, 400, "0"],
];
pages.push(page("Type", `
  <div class="split">
    <div>
      ${eyebrow("Geist and Geist Mono")}
      <h2 class="specimen">Aa</h2>
      <p>Geist for every interface word. Geist Mono only for code, diffs, paths, commands, model names, terminal
      output and uppercase eyebrows. Both ship inside the app.</p>
      <div class="weights">${[[400, "Body, meta"], [450, "Idle titles, eyebrows"], [500, "Controls, actions"], [550, "Titles"], [600, "Display numbers"]].map(([w, u]) => `<div><b style="font-weight:${w}">${w}</b><span class="meta">${u}</span></div>`).join("")}</div>
      <p class="meta">No Thin, Light, Bold (700) or Black.</p>
    </div>
    <div>
      ${eyebrow("Scale, in the app")}
      <div class="scale">${typeScale.map(([n, s, w, t]) => `<div><span style="font:${w} ${s}px/1.3 var(--sans);letter-spacing:${t}">Review every change</span><span class="meta">${n} ${s} / ${w} / ${t}</span></div>`).join("")}
        <div><span class="mono">npm run capture --prefix desktop</span><span class="meta">Geist Mono 12, never tightened</span></div>
        <div><span class="eyebrow" style="margin:0">Waiting on 2 subagents</span><span class="meta">Eyebrow: Mono 11 / 450 / +0.06em, uppercase</span></div>
      </div>
      <p class="meta">Tracking tightens as type grows. Live and columnar numbers use tabular figures: <span class="num">1,204 / 0:42</span>.</p>
    </div>
  </div>`, { chapter: "Type" }));

// 10. Space and corners
const corners = [[2, "Washed actions, bars"], [4, "Flat cards, glass"], [6, "Rows in a card"], [8, "Rows, buttons"], [12, "List groups, panels"], [14, "The window"], [18, "Settings sheet"], [22, "Thread composer"]];
pages.push(page("Space", `
  ${eyebrow("Space and corners")}
  <h2>Measured, on a 4 px grid.</h2>
  <div class="grid2">
    <div>
      <h3>One corner ladder</h3>
      <div class="corners">${corners.map(([r, u]) => `<div><i style="border-radius:${r}px"></i><b>${r} px</b><span class="meta">${u}</span></div>`).join("")}</div>
      <p class="meta">Nested corners stay concentric: inner = max(4 px, outer minus padding).</p>
    </div>
    <div>
      <h3>Gaps</h3>
      <div class="gaps">${[4, 8, 12, 16, 28].map((g) => `<div><i style="width:${g * 3}px"></i><span>${g} px</span></div>`).join("")}</div>
      <p class="muted">2 to 12 px inside a group, 8 by default. Sections sit 16 to 28 px apart.</p>
      <h3>Widths</h3>
      <div class="widths"><div style="flex:${parseInt(L["--lw"])}"><span>Sidebar ${L["--lw"]}</span></div><div style="flex:${parseInt(L["--cw"])}"><span>Chat column ${L["--cw"]}</span></div><div style="flex:${parseInt(L["--pw"])}"><span>Side panel ${L["--pw"]}</span></div></div>
    </div>
  </div>`, { chapter: "Space and surfaces" }));

// 11. Surfaces
pages.push(page("Surfaces", `
  ${eyebrow("Six surfaces, never mixed")}
  <h2>Pick the surface first; the rest follows.</h2>
  <div class="surfaces">
    <div><div class="demo"><div class="flatCard">${icon("Terminal", 16)}<span>Waiting on <b>npm test</b></span><span class="meta num">0:42</span></div></div><h3>Flat card</h3><p class="meta">4 px, opaque --s1, no edge, no shadow. One thing a turn made or asks for.</p></div>
    <div><div class="demo"><div class="listGroup"><div>General</div><div>Providers</div><div>Approvals</div></div></div><h3>List group</h3><p class="meta">12 px, --card18, hairlines between rows. Settings and the Control Plane.</p></div>
    <div><div class="demo"><button class="sq solid">Install</button><button class="sq">Later</button></div><h3>Washed action</h3><p class="meta">2 px, a 9% ink wash over a 20 px blur. One solid primary per surface.</p></div>
    <div><div class="demo glassGround"><div class="glass"><b>Nova 0.3.9 is ready</b><span class="muted">Restart to update</span></div></div><h3>Glass sheet</h3><p class="meta">4 px, --pop at 52% over a 40 px blur. One decision at a time.</p></div>
    <div><div class="demo"><div class="menu"><div>Rename</div><div>Pin</div><div class="danger">Archive</div></div></div><h3>Floating panel</h3><p class="meta">12 px, opaque --pop, --line2 edge, --pop-shadow. Menus, dialogs.</p></div>
    <div><div class="demo"><div class="pill">Ask Nova to plan the release<span class="send">${icon("ArrowUp", 14)}</span></div></div><h3>Pill</h3><p class="meta">Half its height. The composer at one line, the effort track.</p></div>
  </div>`));

// 12. Motion
const durations = [["--t-press", "a press"], ["--t-out", "exits"], ["--t-hover", "hover, focus"], ["--t-menu", "menus"], ["--t-panel", "panels"], ["--t-fold", "folding"], ["--t-sheet", "sheets"], ["--t-snap", "a split snapping"], ["--t-drawer", "the drawer"]];
const curves = [["--ease", "entrances and exits"], ["--easeout", "the default ease out"], ["--glide", "travel across the screen"], ["--settle", "things that settle"], ["--spring", "one 4% overshoot"], ["--drawer", "the Overview drawer"]];
pages.push(page("Motion", `
  ${eyebrow("Motion")}
  <h2>Short, eased out, and still while it waits on you.</h2>
  <div class="grid2">
    <div>
      <div class="durations">${durations.map(([t, u]) => `<div><code>${t}</code><i style="width:${parseInt(L[t]) / 2.2}px"></i><span class="num">${L[t]}</span><span class="meta">${u}</span></div>`).join("")}</div>
      <p class="meta">The more often it happens, the faster it is. Keyboard menus and tab switches are instant. Nothing eases in; nothing passes 300 ms for something done often.</p>
    </div>
    <div>
      <div class="curves">${curves.map(([t, u]) => `<div>${curve(L[t])}<code>${t}</code><span class="meta">${u}</span></div>`).join("")}</div>
    </div>
  </div>
  <p class="foot">Only running work animates: Ring for working, Wave for thinking, Dots for searching, Ping for waiting on another thread, and a shimmer on the one live line. Reduced motion turns all of it off.</p>`, { chapter: "Motion" }));

// 13. Pilots
const moods = ["idle", "working", "thinking", "waiting", "happy"];
pages.push(page("Pilots", `
  ${eyebrow("Pilots")}
  <h2>One outline, two pill eyes.</h2>
  <p class="narrow">A Pilot is a geometric silhouette on a 100 by 100 grid, never a letter or a photo. Ten shapes,
  ten colours; a Pilot without a chosen shape gets one from its id, so it looks the same everywhere. People keep their
  own avatars and are never drawn as Pilots.</p>
  <div class="pilots">${bots.shapes.map((s, i) => `<figure>${pilot(s.id, tokens.pilots.colours[i].token, "idle", 72)}<figcaption>${s.id}<br><span class="meta">${tokens.pilots.colours[i].name}</span></figcaption></figure>`).join("")}</div>
  <div class="moods">${moods.map((m) => `<figure>${pilot("orb", "--mark-azure", m, 52)}<figcaption>${m}</figcaption></figure>`).join("")}
    <p class="meta">Moods move the eyes and the body, never the colour. Waiting adds the violet cue: the Pilot needs you.</p></div>`,
  { chapter: "Pilots and icons" }));

// 14. Icons
const iconSet = ["SquarePen", "Search", "PanelLeft", "Pin", "GitBranch", "GitPullRequest", "Terminal", "Globe", "Brain", "Computer", "Plug", "Shield", "Palette", "Keyboard", "Archive", "Trash", "Copy", "Clock", "Lightning", "Worktree", "Artifact", "MessageSquare", "Monitor", "Activity"];
pages.push(page("Icons", `
  <div class="split">
    <div>
      ${eyebrow("Icons")}
      <h2>Phosphor Regular, one glyph per idea.</h2>
      <p>Icons come from Phosphor Regular on its 256 grid, drawn in the text colour at 14, 16 or 20 px. One concept
      has one glyph everywhere it appears. Server and command icons stay monochrome: no colour pills around them.</p>
      <p>Icons label; they never decorate. A row that reads well without one goes without.</p>
      <p class="meta">Source: desktop/src/icons.tsx</p>
    </div>
    <div class="icons">${iconSet.map((n) => `<figure>${icon(n, 24)}<figcaption>${n}</figcaption></figure>`).join("")}</div>
  </div>`));

// 15. Voice
pages.push(page("Voice", `
  ${eyebrow("Voice")}
  <h2>Plain words, sentence case.</h2>
  <div class="grid2">
    <div>
      <ul class="rules">
        <li>Say what happened and who did it. "Builder changed 3 files" beats "Changes applied".</li>
        <li>Sentence case everywhere: buttons, titles, menus.</li>
        <li>No jargon the person did not choose. "Computer" is where work runs.</li>
        <li>Errors say what went wrong and what to do next, in place, under the thing that failed.</li>
        <li>No middle dots. Separate with a gap, or <code>/</code> in a path.</li>
        <li>Fictional names in examples, fixtures and screenshots.</li>
      </ul>
    </div>
    <div class="copyPairs">
      ${[["Nothing waiting for you.", "No pending approval requests found"], ["Waiting on 2 subagents", "Processing... please wait"], ["Nova could not reach Mac mini. It is offline.", "Error: ECONNREFUSED"], ["Approve", "OK"]].map(([d, n]) =>
        `<div><span class="do">Do</span><p>${esc(d)}</p><span class="dont">Don't</span><p class="muted"><s>${esc(n)}</s></p></div>`).join("")}
    </div>
  </div>`, { chapter: "Voice" }));

// 16-20. In the product
const productPage = (no, key, title, body, mode = "light") => page(`In the product`, `
  <div class="shot">
    <div class="shotText">${eyebrow(STILLS[key].where)}<h2>${title}</h2><p>${body}</p></div>
    ${still(key, mode)}
  </div>`, { dark: mode === "dark" });
const productPages = JSON.parse(readFileSync(join(here, "pages.json"), "utf8"));
productPages.forEach((p, i) => {
  const html = productPage(String(16 + i).padStart(2, "0"), p.still, p.title, p.body, p.mode);
  if (i === 0) chapters.push([pageNo, "In the product"]);
  pages.push(html);
});

// Checklist
pages.push(page(`Checklist`, `
  ${eyebrow("Before a screen ships")}
  <h2>Eight checks, in light and in dark.</h2>
  <ol class="checks">
    <li>Every colour, size and duration is a token from <code>desktop/src/theme.css</code>.</li>
    <li>The surface comes from the six; no card holds a card, no flat card casts a shadow.</li>
    <li>Violet appears only where a person is needed, or on focus.</li>
    <li>Only running work moves, and at most three live glyphs at once.</li>
    <li>Geist and Geist Mono only, four to six sizes in the view.</li>
    <li>Every text passes WCAG AA on the surface it sits on, in both themes.</li>
    <li>No middle dots, fictional names only.</li>
    <li>Shot light and dark, and somebody looked at both.</li>
  </ol>
  <p class="meta">node --test scripts/brand-v2.test.mjs keeps tokens.json and BRAND.md equal to theme.css.</p>`, { chapter: "Checklist" }));

// Back cover
pages.push(`<section class="page dark back"><div>${lockup(40)}<p class="meta">github.com/naidx0/nova</p></div></section>`);

// Contents
const contents = page("Contents", `
  ${eyebrow("Contents")}
  <h2>Inside</h2>
  <ol class="contents">${chapters.map(([n, t]) => `<li><a href="#p${String(n).padStart(2, "0")}"><span>${t}</span><span class="num">${String(n).padStart(2, "0")}</span></a></li>`).join("")}</ol>`, { at: 1 });
const body = pages.map((p) => (p === "@@CONTENTS@@" ? contents : p)).join("\n");

const css = readFileSync(join(here, "book.css"), "utf8")
  .replace("@@LIGHT@@", vars(L))
  .replace("@@DARK@@", vars(D))
  .replace("@@GEIST@@", font("Geist.woff2"))
  .replace("@@MONO@@", font("GeistMono.woff2"));

const html = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Nova brand book</title>
<meta name="claude:search" content="The Nova brand book: a page-by-page guide to the orbital aperture mark, the NOVA wordmark, colour, type, surfaces, motion, Pilots, icons and voice, with stills of the desktop app and the website. Read it like a printed brand guidelines document or style guide.">
<!-- Generated by docs/brand/v2/book/build.mjs. Edit that, pages.json or book.css, then rebuild. -->
<style>${css}</style>
</head>
<body>
${body}
</body>
</html>
`;
const outArg = process.argv.indexOf("--out");
const outFile = outArg > 0 ? resolve(process.argv[outArg + 1]) : join(here, "index.html");
writeFileSync(outFile, html);
console.log(`brand book: ${pageNo + 2} pages, ${(html.length / 1024).toFixed(0)} KB -> ${outFile}`);

if (process.argv.includes("--pdf")) {
  // Playwright where it is installed globally, else the desktop's playwright-core with SEQ_CHROME (as desktop/icon.mjs).
  const require = createRequire(import.meta.url);
  let chromium, launch = {};
  try {
    ({ chromium } = require("playwright"));
  } catch {
    ({ chromium } = createRequire(join(root, "desktop/package.json"))("playwright-core"));
    launch = { executablePath: process.env.SEQ_CHROME };
  }
  const out = join(root, "target/brand");
  mkdirSync(out, { recursive: true });
  const browser = await chromium.launch(launch);
  const tab = await browser.newPage();
  await tab.goto("file://" + join(here, "index.html"), { waitUntil: "load" });
  await tab.evaluate(() => Promise.all([...document.images].map((i) => (i.complete ? null : new Promise((r) => { i.onload = i.onerror = r; })))));
  await tab.emulateMedia({ media: "print" });
  await tab.pdf({ path: join(out, "nova-brand-book.pdf"), width: "1280px", height: "800px", printBackground: true, preferCSSPageSize: true });
  await browser.close();
  console.log("pdf: target/brand/nova-brand-book.pdf");
}
