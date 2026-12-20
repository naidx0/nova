import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";

// The grain, the app's one material (theme.css "The grain", BRAND.md "The grain"): an even grid of soft round dots in
// one ink, laid as a tile four dots a side. Its amount runs from the mark at 0 through every dot lit at a half to one
// solid fill at 1. These tests read the material's rules from the sheet and work out what each dot of the tile draws.
const css = readFileSync(new URL("../src/theme.css", import.meta.url), "utf8").replace(/\r\n/g, "\n").replace(/\/\*[\s\S]*?\*\//g, "");
// Ordered dithering's 4 by 4 matrix, row by row: the order in which a tile's sixteen dots light.
const BAYER = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

// `text` split on `sep` outside brackets.
function split(text: string, sep: string) {
  const out: string[] = [];
  let depth = 0, start = 0;
  for (let i = 0; i < text.length; i++) {
    if (text[i] === "(") depth++;
    else if (text[i] === ")") depth--;
    else if (text[i] === sep && depth === 0) out.push(text.slice(start, i)), (start = i + 1);
  }
  return [...out, text.slice(start)].map((s) => s.trim()).filter(Boolean);
}
// The inside of the at-rule block that `head` opens, braces balanced.
function within(head: string, sheet = css) {
  const at = sheet.indexOf(head + " {");
  assert.ok(at >= 0, head);
  let depth = 0;
  for (let i = sheet.indexOf("{", at); i < sheet.length; i++) {
    depth += sheet[i] === "{" ? 1 : sheet[i] === "}" ? -1 : 0;
    if (!depth) return sheet.slice(sheet.indexOf("{", at) + 1, i);
  }
  throw Error("unbalanced " + head);
}
// The sheet without `@starting-style` blocks: what an element settles on, not where a transition starts.
const settled = css.replace(/@starting-style \{[\s\S]*?\n\}\n/g, "");
// What `scope` gives `selector`: the declarations of every rule whose selector list names it, a later rule winning.
function decls(selector: string, scope = settled) {
  const out: Record<string, string> = {};
  for (const [, head, body] of scope.matchAll(/([^{};]*)\{([^{}]*)\}/g))
    if (split(head, ",").some((s) => s.replace(/\s+/g, " ") === selector))
      for (const d of split(body, ";")) {
        const colon = d.indexOf(":");
        if (colon > 0) out[d.slice(0, colon).trim()] = d.slice(colon + 1).replace(/\s+/g, " ").trim();
      }
  return out;
}
// The custom properties of `rules`.
const custom = (rules: Record<string, string>) => Object.fromEntries(Object.entries(rules).filter(([k]) => k.startsWith("--")));
// The number a CSS math expression comes to with `vars` for its custom properties: a percentage as a fraction, and a
// length in pitches when --span is 1.
function value(expr: string, vars: Record<string, string>): number {
  let js = expr;
  for (let depth = 0; /var\(--/.test(js); depth++) {
    assert.ok(depth < 8, "the custom properties resolve: " + expr);
    js = js.replace(/var\((--[\w-]+)\)/g, (_, name) => {
      assert.ok(name in vars, name + " is declared where it is read");
      return "(" + vars[name] + ")";
    });
  }
  js = js.replace(/\bcalc\(/g, "(").replace(/(\d)%/g, "$1 / 100");
  assert.match(js, /^(?:[\d\s.+\-*/(),]|clamp|min|max)*$/, js);
  return Function("clamp", "min", "max", "return " + js)((lo: number, v: number, hi: number) => Math.max(lo, Math.min(v, hi)), Math.min, Math.max);
}
type Dot = { x: number; y: number; alpha: number; r0: number; r1: number };
// The dots a background-image's radial layers draw, each a soft round dot in the ink: where it sits, how strong its ink
// is and the radii where its solid centre ends and its soft edge fades out.
function dots(layers: string, vars: Record<string, string>): Dot[] {
  return split(layers, ",").filter((l) => l.startsWith("radial-gradient(")).map((layer) => {
    const [at, ink, edge] = split(layer.slice("radial-gradient(".length, -1), ",");
    const [x, y] = split(at.replace(/^circle at /, ""), " ");
    const [colour, r0] = split(ink, " ");
    const alpha = colour.match(/^color-mix\(in srgb, var\(--ink\) (.+), transparent\)$/)?.[1];
    assert.ok(alpha, "every dot is the ink: " + colour);
    assert.match(edge, /^transparent /);
    return { x: value(x, vars), y: value(y, vars), alpha: value(alpha, vars), r0: value(r0, vars), r1: value(edge.slice("transparent ".length), vars) };
  });
}
// How strong the ink is between the dots: the tile's flat bottom layer.
function base(layers: string, vars: Record<string, string>) {
  const flat = split(layers, ",").filter((l) => l.startsWith("linear-gradient("));
  assert.equal(flat.length, 1, "one flat layer under the dots");
  return value(flat[0].match(/^linear-gradient\(color-mix\(in srgb, var\(--ink\) (.+), transparent\) 0 0\)$/)![1], vars);
}
const grain = decls(".grain");
// The grain at `amount`, lengths in pitches.
const at = (amount: number, extra: Record<string, string> = {}) => ({ ...custom(grain), "--amount": String(amount), "--span": "1", ...extra });
const field = (amount: number) => dots(grain["background-image"], at(amount));
// Each tile position, row by row, and the dot drawn there.
const grid = (all: Dot[]) => Array.from({ length: 16 }, (_, i) => {
  const dot = all.filter((d) => d.x === (i % 4) + 0.5 && d.y === Math.floor(i / 4) + 0.5);
  assert.equal(dot.length, 1, "one dot at tile position " + i);
  return dot[0];
});
const near = (a: number, b: number) => Math.abs(a - b) < 1e-9;
// The mark the grain draws at 0, on a field big enough to show it.
const mark = () => decls(".grain::after", within("@container (min-width: 48px) and (min-height: 48px)"));

test("the grain is sixteen soft round dots on an even grid, a tile four dots a side on whole device pixels", () => {
  assert.equal(grain["--span"], "calc(var(--pitch) * var(--cell))");
  assert.equal(grain["background-size"], "calc(4 * var(--span)) calc(4 * var(--span))");
  // Two pitches: 4 cells, and 6 for display; 3 only where the grain is dense, as on the effort track.
  assert.equal(grain["--pitch"], "4");
  for (const amount of [0, 0.25, 0.5]) {
    const tile = grid(field(amount));
    assert.equal(field(amount).length, 16);
    for (const d of tile) assert.ok(d.r0 > 0 && d.r1 > d.r0 && d.r1 < 0.5, "a soft round dot inside its own cell: " + JSON.stringify(d));
    assert.ok(tile.every((d) => near(d.r0, tile[0].r0) && near(d.r1, tile[0].r1)), "every dot the same size");
  }
});

test("to half the grain's dots light in Bayer order, each one whole, over a faint ghost grid", () => {
  const ghost = value(grain["--ghost"], at(0));
  assert.ok(ghost > 0 && ghost <= 0.15, "a faint ghost grid: " + ghost);
  for (let n = 0; n <= 16; n++) {
    const tile = grid(field(n / 32));
    // n of the sixteen are lit, all the way, and they are the first n in Bayer order; the rest are ghosts.
    assert.deepEqual(tile.map((d) => d.alpha), BAYER.map((rank) => (rank < n ? 1 : ghost)), n + "/32");
    assert.ok(near(base(grain["background-image"], at(n / 32)), 0), "nothing between the dots before half");
    assert.ok(near(tile[0].r0, grid(field(0))[0].r0), "no dot grows before half");
  }
  // A quarter lights half the dots, two in every row and every column: an even field, never a clump.
  const quarter = grid(field(0.25)).map((d) => d.alpha === 1);
  for (let i = 0; i < 4; i++) {
    assert.equal(quarter.filter((lit, k) => Math.floor(k / 4) === i && lit).length, 2, "row " + i);
    assert.equal(quarter.filter((lit, k) => k % 4 === i && lit).length, 2, "column " + i);
  }
});

test("past half the dots grow, meet and close: at 1 the grain is one solid fill with no dots", () => {
  let last = { r0: 0, under: 0 };
  for (let k = 0; k <= 10; k++) {
    const amount = 0.5 + k / 20;
    const tile = grid(field(amount));
    const under = base(grain["background-image"], at(amount));
    assert.ok(tile.every((d) => d.alpha === 1), "every dot lit past half");
    assert.ok(tile[0].r0 >= last.r0 && under >= last.under, "the dots only grow and the holes only close: " + amount);
    last = { r0: tile[0].r0, under };
  }
  // Three quarters: neighbours meet. Nine tenths: the holes at the dots' corners still show, filling.
  assert.ok(grid(field(0.75))[0].r1 >= 0.5, "the dots meet at three quarters");
  const late = grid(field(0.9))[0];
  assert.ok(late.r1 < Math.SQRT1_2 && base(grain["background-image"], at(0.9)) < 1, "the holes close only at the end");
  // All the way: the ink between the dots is solid, so the grain is one even fill of the ink and no dot shows.
  assert.equal(base(grain["background-image"], at(1)), 1);
  assert.ok(base(grain["background-image"], at(0.999)) < 1, "solid only at 1");
});

test("at 0 the grain draws the orbital aperture mark, which hands its dots to the field in reverse Bayer order by a quarter", () => {
  assert.ok(field(0).every((d) => d.alpha === value(grain["--ghost"], at(0))), "at 0 the field is only its ghost grid");
  // The mark is the brand's own file, whole and centred: contained, never stretched.
  const drawn = mark();
  assert.equal(drawn.mask, 'url("../../docs/design/v2/brand/orbital-aperture.svg") center / contain no-repeat content-box');
  assert.equal(drawn.content, '""');
  assert.equal(drawn.inset, "0");
  // Its dots are the field's, on the same grid.
  assert.equal(drawn["background-size"], grain["background-size"]);
  const marked = (amount: number) => grid(dots(drawn["background-image"], at(amount)));
  for (const [d, f] of marked(0).map((d, i) => [d, grid(field(0))[i]]))
    assert.ok(near(d.r0, f.r0) && near(d.r1, f.r1), "the mark's dots are the grain's own");
  for (let n = 0; n <= 16; n++)
    assert.deepEqual(marked(n / 64).map((d) => d.alpha), BAYER.map((rank) => (rank < 16 - n ? 1 : 0)), n + "/64");
  // Only a field big enough to show it draws the mark: a meter or a strip at 0 is its ghost grid.
  assert.equal(grain["container-type"], "size");
  const elsewhere = settled.replace(within("@container (min-width: 48px) and (min-height: 48px)"), "");
  assert.deepEqual(decls(".grain::after", elsewhere), {}, "the mark is drawn only inside its container query");
  assert.equal(within("@container (min-width: 48px) and (min-height: 48px)").trim().split("\n")[0], ".grain::after {");
});

test("the grain draws in one ink: --t1 while running, --t3 once finished", () => {
  assert.equal(grain["--ink"], "var(--t1)");
  assert.equal(decls(".grain[data-done]")["--ink"], "var(--t3)");
  for (const layers of [grain["background-image"], mark()["background-image"]])
    for (const colour of layers.match(/color-mix\(in srgb, [^ ]+/g)!) assert.equal(colour, "color-mix(in srgb, var(--ink)");
  assert.equal(decls(".grain[data-done]::before").background, "var(--ink)");
});

// The ripple's bands: how much of each dot's ink a band keeps, out from --ripple, every 6px over one 24px band.
function bands(mask: string, ripple: number, depth: string) {
  const inner = mask.match(/^repeating-radial-gradient\(circle at -10% 320%, (.+)\)$/)?.[1];
  assert.ok(inner, mask);
  return split(inner, ",").map((stop) => {
    const [colour, where] = split(stop, " ");
    const share = colour === "black" ? 1 : value(colour.match(/^color-mix\(in srgb, black (.+), transparent\)$/)![1], { "--depth": depth });
    return [value(where.replace(/(\d)px/g, "$1"), { "--ripple": String(ripple) }), share];
  });
}

test("the grain's ripple runs only while work runs, and done closes its dots into solid in --t-fold on --soft, then holds still", () => {
  assert.equal(grain.animation, undefined, "a grain at rest is still");
  assert.equal(grain["mask-image"], undefined);
  const running = decls(".grain[data-running]");
  assert.equal(running.animation, "ripple 3.2s linear infinite");
  assert.match(css, /@keyframes ripple \{\n  to \{\n    --ripple: 24px;/);
  // 24px bands: a crest, a trough, a crest, each dot eased between them and none switched on or off.
  const wave = bands(running["mask-image"], 0, grain["--depth"]);
  assert.deepEqual(wave.map(([px]) => px), [0, 6, 12, 18, 24]);
  const shares = wave.map(([, share]) => share);
  assert.equal(Math.max(...shares), 1);
  assert.ok(Math.min(...shares) >= 0.6, "a trough eases an ink dot, quietly, never puts it out: " + shares);
  // Done: the ripple stops, the ink turns finished and a solid of it fades up over the dots on the compositor.
  const done = decls(".grain[data-done]");
  assert.equal(done.animation, "none");
  assert.equal(done["mask-image"], "none");
  assert.ok(css.indexOf("\n.grain[data-done] {") > css.indexOf("\n.grain[data-running] {"), "done wins over running");
  const closing = decls(".grain[data-done]::before");
  assert.deepEqual([closing.content, closing.position, closing.inset, closing["border-radius"]], ['""', "absolute", "0", "inherit"]);
  assert.equal(closing.transition, "opacity var(--t-fold) var(--soft)");
  assert.equal(closing.opacity, undefined, "settled, the solid is whole");
  assert.equal(decls(".grain[data-done]::before", within("@starting-style")).opacity, "0");
});

test("with reduced motion the grain holds a still frame: the ripple stands at its start and done closes at once", () => {
  const reduce = within("@media (prefers-reduced-motion: reduce)");
  const all = decls("*::after", reduce);
  for (const selector of ["*", "*::before", "*::after"]) assert.deepEqual(decls(selector, reduce), all, selector);
  assert.equal(all.animation, "none !important");
  assert.equal(all.transition, "none !important");
  // Stopped, --ripple rests at its initial value, and that frame still shows every dot.
  assert.match(css, /@property --ripple \{\n  syntax: "<length>";\n  inherits: false;\n  initial-value: 0px;\n\}/);
  for (const [, share] of bands(decls(".grain[data-running]")["mask-image"], 0, grain["--depth"])) assert.ok(share > 0);
  // No script moves the grain: the ripple and the close are CSS the reduced-motion rule reaches.
  const sources = readdirSync(new URL("../src/", import.meta.url)).filter((f) => /\.tsx?$/.test(f));
  for (const file of sources) assert.doesNotMatch(readFileSync(new URL("../src/" + file, import.meta.url), "utf8"), /--ripple/, file);
});

test("the effort track is the grain at three cells, every dot lit, its ground showing through its fade at 8% to 34%", () => {
  const track = decls(".effortTrack .fill > i::after");
  assert.equal(track["--pitch"], "3");
  assert.equal(track["--amount"], "0.5");
  assert.equal(track["--ink"], "color-mix(in srgb, var(--bg) 34%, transparent)");
  assert.equal(track.animation, "ripple 3.2s linear infinite");
  assert.equal(track["background-image"], grain["background-image"]);
  // In cells, its dots are where and as big as the --dots every other mask tiles: one every three cells, solid to 0.6
  // of a cell and faded out by 1.1.
  const cells = { ...custom(grain), ...custom(track), "--cell": "1" };
  const tile = grid(dots(track["background-image"], { ...cells, "--span": "1" }));
  assert.ok(tile.every((d) => d.alpha === 1), "every dot lit");
  const [dot] = dots(track["background-image"], cells);
  assert.deepEqual([dot.x, dot.y], [1.5, 1.5]);
  const radii = css.match(/\n  --dots: radial-gradient\(circle at center, black calc\(([\d.]+) \* var\(--cell\)\), transparent calc\(([\d.]+) \* var\(--cell\)\)\);/)!;
  assert.ok(near(dot.r0, Number(radii[1])) && near(dot.r1, Number(radii[2])), JSON.stringify(dot));
  // The ground shows through at 34% on a crest and 8% in a trough, as it always has.
  const strengths = bands(track["mask-image"], 0, track["--depth"]).map(([, share]) => Math.round(34 * share));
  assert.deepEqual(strengths, [34, 20, 8, 20, 34]);
});
