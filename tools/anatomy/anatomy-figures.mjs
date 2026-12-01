// Sequence Nova anatomy figures, v3 (authored by the orchestrator at the owner's request: "be creative, something nice, clear and
// different that resembles the real system").
//   memory.svg : a literal isometric knowledge VAULT: shelves of archive boxes, an IN station and an OUT station with stamp presses,
//                a ledger tape that logs every add and extract, and an AUTO-CHECK unit on the back side (scanner + clock) that keeps data current.
//   layers.svg : the six layers, each drawn as its own real object: Voice (desk microphone), Providers (patch panel with failover),
//                Memory (a small vault), Factory (conveyor with a test gate), Pilots (docking pods with the two-pill face),
//                Threads (a pigeonhole mail wall).
// Run: node anatomy-figures.mjs [outDir]  -> layers.svg, memory.svg, preview-dark.html, preview-light.html.
// Animated parts carry classes (nv-stamp, nv-scan, nv-tape, nv-lamp, nv-hand) that the site CSS animates and freezes under reduced motion.
// Geometry and parts are the design: fix only what fails to run or draws wrong, and list each change.
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const KIT = process.env.ANATOMY_KIT || resolve(HERE, "../../.agents/skills/anatomy/kit/iso-kit.mjs");
const k = await import(new URL(`file:///${KIT.replace(/\\/g, "/")}`).href);
const OUT = resolve(process.argv[2] || HERE);
mkdirSync(OUT, { recursive: true });

const S = (paths, style) => k.solidSvg(paths, style);
const L = (d, style) => k.lineSvg(d, style);
const D = (pts, style) => k.dotsSvg(pts, style);
const G = (cls, children, extra = {}) => k.groupSvg(children, { class: cls, ...extra });
const box = (x, y, w, d, r = 1.5) => ({ x, y, w, d, r });
const centred = (cx, cy, w, d, r) => box(cx - w / 2, cy - d / 2, w, d, r ?? Math.min(w, d) / 2 - 0.2);
const far = (P, items) => [...items].sort((a, b) => k.depthOf([a.x, a.y, 0], P) - k.depthOf([b.x, b.y, 0], P)); // far to near
// font-size and currentColor: the kit's page CSS has no .iso-tag rule (the site styles it through .nv-anatomy), so a
// bare class renders default-size black text — invisible in the dark preview and oversized in the light one.
const tagAt = (P, text, x, y, z, anchor = "middle") => {
  const [sx, sy] = k.iso([x, y, z], P);
  return `<text class="iso-tag" x="${sx.toFixed(1)}" y="${sy.toFixed(1)}" text-anchor="${anchor}" font-size="11" fill="currentColor">${text}</text>`;
};
const tagLeft = (P, plan, z, text) => {
  const pts = k.corners(plan).map(([x, y]) => k.iso([x, y, z], P));
  const left = pts.reduce((a, b) => (b[0] < a[0] ? b : a));
  return `<text class="iso-tag" x="${(left[0] - 14).toFixed(1)}" y="${(left[1] + 4).toFixed(1)}" text-anchor="end" font-size="11" fill="currentColor">${text}</text>`;
};
// iso-ground has no rule in the kit or the site CSS, so it draws solid black; iso-halo is the styled soft shadow (same fix as v2).
const ground = (P, cx, cy, z, rw, rd) => {
  const [x, y] = k.iso([cx, cy, z], P);
  return `<ellipse class="iso-halo" cx="${x.toFixed(1)}" cy="${y.toFixed(1)}" rx="${(rw * P.scale).toFixed(1)}" ry="${(rd * P.scale * 0.55).toFixed(1)}"/>`;
};
// an archive box: body, a lid line and a label dot; `hot` boxes are the recent ones (accent)
const archive = (x, y, z, w, d, h, P, hot = false) => [
  S(k.slabOf(box(x, y, w, d, 1), z, h, P, 3, 0.3), { tone: "mid", lit: hot, className: hot ? "nv-accent" : undefined }),
  L(k.lineOnTop([x + 2, y + d / 2], [x + w - 2, y + d / 2], z + h, P), { tone: "faint" }),
  D([k.iso([x + w / 2, y + d / 2, z + h], P)], { size: 0.45, tone: hot ? "hi" : "mid" }),
].join("");

/* ============================================================
   MEMORY: the knowledge vault
   ============================================================ */
function memoryFigure() {
  const W = 760, H = 640;
  const FLOOR = box(-170, -108, 340, 216, 14);
  const CAB = box(-72, -52, 144, 104, 3);        // the vault body footprint
  const WALL = 8, CAB_Z = 12, CAB_H = 118;
  const P = k.fitProjection(
    [...k.boxCorners(FLOOR, 0, 12), ...k.boxCorners(CAB, CAB_Z, CAB_Z + CAB_H + 18)],
    W, H, { pad: 64, azimuth: 40 },
  );
  const at = (x, y, z) => k.iso([x, y, z], P);
  const out = [ground(P, 0, 0, -4, 200, 130)];

  // floor on feet
  [[-150, -90], [150, -90], [-150, 90], [150, 90]].forEach(([x, y]) => out.push(S(k.cylinder(x, y, 9, -6, 6, P, 24, 0.6), { tone: "lo" })));
  out.push(S(k.slabOf(FLOOR, 0, CAB_Z, P, 8, 1.6), { tone: "mid", halo: true }));
  out.push(L(k.planOutline(k.insetPlan(FLOOR, 6), CAB_Z, P), { tone: "faint" }));

  // cutaway: only the two FAR walls are drawn (the near two are left off so the inside reads)
  const walls = [
    { n: "back", ...box(CAB.x, CAB.y, CAB.w, WALL, 2) },
    { n: "front", ...box(CAB.x, CAB.y + CAB.d - WALL, CAB.w, WALL, 2) },
    { n: "left", ...box(CAB.x, CAB.y, WALL, CAB.d, 2) },
    { n: "right", ...box(CAB.x + CAB.w - WALL, CAB.y, WALL, CAB.d, 2) },
  ];
  const farWalls = far(P, walls).slice(0, 2);
  const farNames = farWalls.map((w) => w.n);
  const backWall = walls.find((w) => w.n === (farNames.includes("back") ? "back" : "front"));
  const back = backWall, bx = back.x, by = back.n === "back" ? back.y - 16 : back.y + back.d + 16;
  out.push(S(k.slabOf(k.insetPlan(CAB, 0), CAB_Z, 4, P, 4, 0.6), { tone: "lo" })); // cabinet floor
  // the auto-check rail base sits behind the far wall: painted after the walls it streaked across them (painter order fix)
  out.push(S(k.slabOf(box(bx - 6, by - 4, back.w + 12, 8, 2), CAB_Z, 6, P, 3, 0.4), { tone: "lo" })); // rail base
  farWalls.forEach((w) => out.push(S(k.slabOf(w, CAB_Z, CAB_H, P, 3, 0.8), { tone: "mid", halo: true })));

  // shelves with archive boxes; the newest boxes (hot) sit at the front of each shelf
  const SHELF_Z = [CAB_Z + 34, CAB_Z + 66, CAB_Z + 98];
  SHELF_Z.forEach((sz, row) => {
    const inner = box(CAB.x + WALL, CAB.y + WALL, CAB.w - WALL * 2, CAB.d - WALL * 2, 2);
    out.push(S(k.slabOf(inner, sz, 3, P, 3, 0.4), { tone: "mid" }));
    const items = [];
    for (let c = 0; c < 6; c++) for (let r = 0; r < 2; r++) items.push({ x: inner.x + 6 + c * 19, y: inner.y + 8 + r * 38, h: 12 + ((c * 7 + row * 5 + r * 3) % 4) * 3, hot: row === 0 && c === 5 && r === 1 || row === 1 && c === 0 && r === 1 });
    far(P, items).forEach((it) => out.push(archive(it.x, it.y, sz + 3, 14, 24, it.h, P, it.hot)));
  });

  // top frame (the lid is lifted off so the shelves show): four posts and a thin rim
  const rimZ = CAB_Z + CAB_H + 14;
  k.corners(CAB, 2).forEach(([x, y]) => out.push(L(k.segment([x, y, CAB_Z + CAB_H], [x, y, rimZ], P), { tone: "faint", dashed: true })));
  out.push(L(k.planOutline(CAB, rimZ, P), { tone: "faint", dashed: true }));

  // vault door standing open on the far side: a thin slab with a wheel and bolts on its face
  const leftFar = farNames.includes("left");
  const door = box(leftFar ? CAB.x - 22 : CAB.x + CAB.w + 14, CAB.y + 22, 8, CAB.d - 44, 3);   // swung open on the FAR side so it never hides the shelves
  out.push(S(k.slabOf(door, CAB_Z, CAB_H - 34, P, 4, 0.8), { tone: "mid", halo: true }));
  const dc = [leftFar ? door.x : door.x + door.w, CAB.y + CAB.d / 2, CAB_Z + (CAB_H - 34) / 2];
  out.push(L(k.sideRing(dc, 13, "x", P, 32), { tone: "hi" }), L(k.sideRing(dc, 4, "x", P, 16), { tone: "lo" }));
  [0, 1, 2, 3].forEach((n) => { const a = (n * Math.PI) / 2 + Math.PI / 4; out.push(L(k.segment([dc[0], dc[1], dc[2]], [dc[0], dc[1] + 13 * Math.cos(a), dc[2] + 13 * Math.sin(a)], P), { tone: "lo" })); });
  out.push(D([at(dc[0], dc[1], dc[2])], { size: 1.1, tone: "hi" }));

  // IN station (left): a tray with a paper stack, and a stamp press whose head moves
  const inTray = box(CAB.x - 108, CAB.y + 20, 56, 64, 4);
  out.push(S(k.slabOf(inTray, CAB_Z, 5, P, 4, 0.6), { tone: "mid" }));
  [0, 1, 2].forEach((n) => out.push(S(k.slabOf(box(inTray.x + 8 + n * 1.5, inTray.y + 8 + n * 1.5, 28, 22, 1.5), CAB_Z + 5 + n * 3, 3, P, 3, 0.2), { tone: n === 2 ? "hi" : "mid", lit: n === 2, className: n === 2 ? "nv-accent" : undefined })));
  const pressX = inTray.x + 40, pressY = inTray.y + 44;
  out.push(S(k.cylinder(pressX, pressY, 4, CAB_Z + 5, 44, P, 20, 0.4), { tone: "lo", crease: "none" }));
  out.push(S(k.slabOf(box(pressX - 26, pressY - 4, 32, 8, 3), CAB_Z + 46, 6, P, 4, 0.5), { tone: "mid" }));
  out.push(G("nv-stamp", S(k.cylinder(pressX - 22, pressY, 7, CAB_Z + 36, 10, P, 28, 0.6), { tone: "hi", lit: true, className: "nv-accent" }) + L(k.ring(pressX - 22, pressY, 4, CAB_Z + 36, P), { tone: "lo" })));
  out.push(tagAt(P, "IN", inTray.x + 28, inTray.y + 70, CAB_Z + 2));

  // OUT station (right/front): a tray where an extracted box waits with a stamped tag
  const outTray = box(CAB.x + CAB.w - 4, CAB.y + CAB.d + 6, 64, 40, 4);
  out.push(S(k.slabOf(outTray, CAB_Z, 5, P, 4, 0.6), { tone: "mid" }));
  out.push(archive(outTray.x + 10, outTray.y + 8, CAB_Z + 5, 18, 24, 16, P, true));
  out.push(S(k.cylinder(outTray.x + 44, outTray.y + 20, 8, CAB_Z + 5, 6, P, 28, 0.5), { tone: "mid" }));
  out.push(L(k.ring(outTray.x + 44, outTray.y + 20, 4.5, CAB_Z + 11, P), { tone: "lo" }));
  out.push(tagAt(P, "OUT", outTray.x + 32, outTray.y + 46, CAB_Z + 2));

  // LEDGER: a log tape across the front, one line per add or extract, the newest lines in the accent
  const led = box(CAB.x - 4, CAB.y + CAB.d + 6, 118, 26, 3);
  out.push(S(k.slabOf(led, CAB_Z, 9, P, 4, 0.6), { tone: "mid" }));
  [led.x + 8, led.x + led.w - 8].forEach((x) => out.push(S(k.cylinder(x, led.y + led.d / 2, 6, CAB_Z + 9, 5, P, 24, 0.4), { tone: "lo" })));
  const tape = [];
  for (let n = 0; n < 8; n++) {
    const y = led.y + 5 + n * 2.1, w = 30 + ((n * 37) % 44);
    tape.push(L(k.lineOnTop([led.x + 18, y], [led.x + 18 + w, y], CAB_Z + 9, P), { tone: n >= 6 ? "hi" : "lo" }));
  }
  out.push(G("nv-tape", tape.join("")));
  out.push(tagAt(P, "log", led.x + 22, led.y + led.d + 16, CAB_Z + 2));

  // AUTO-CHECK on the back side: a scanner rail behind the back wall, a sweeping beam, a clock dial and status lamps
  [bx - 2, bx + back.w + 2].forEach((x) => out.push(S(k.cylinder(x, by, 3, CAB_Z + 6, 44, P, 16, 0.3), { tone: "lo", crease: "none" })));
  const beamY = back.n === "back" ? back.y + WALL + 0.5 : back.y - 0.5;
  out.push(G("nv-scan", L(k.segment([bx + 8, beamY, CAB_Z + 40], [bx + back.w - 8, beamY, CAB_Z + 40], P), { tone: "hi", dashed: true }) + S(k.slabOf(box(bx + back.w / 2 - 10, by - 8, 20, 16, 2), CAB_Z + 34, 12, P, 3, 0.5), { tone: "mid", lit: true, className: "nv-accent" })));
  const wallFaceY = back.n === "back" ? back.y - 0.6 : back.y + back.d + 0.6;   // the clock sits ON the wall, not in the air
  const clock = [bx + back.w - 26, wallFaceY, CAB_Z + CAB_H - 22];
  out.push(L(k.sideRing(clock, 14, "y", P, 32), { tone: "hi" }));
  out.push(G("nv-hand", L(k.segment(clock, [clock[0] + 9, clock[1], clock[2] + 7], P), { tone: "hi" })));
  out.push(L(k.segment(clock, [clock[0] - 3, clock[1], clock[2] + 9], P), { tone: "lo" }));
  out.push(D([0, 1, 2].map((n) => at(bx + 12 + n * 10, wallFaceY, CAB_Z + CAB_H - 14)), { size: 1.1, tone: "hi", pulse: true }));
  out.push(tagAt(P, "auto-check", bx + back.w / 2, wallFaceY, CAB_Z + CAB_H + 14));

  // an extract and an add trail: dashed wires from the trays to the shelves
  out.push(k.wireSvg(at(inTray.x + 28, inTray.y + 30, CAB_Z + 16), at(CAB.x + 22, CAB.y + 44, SHELF_Z[0] + 8), { via: [at(inTray.x + 28, CAB.y + 44, CAB_Z + 16)], tone: "hi", flow: true, size: 1.3 }));
  return k.figureSvg({
    width: W, height: H, className: "nv-anatomy nv-anatomy-memory",
    label: "The memory system as a vault: shelves of archive boxes, an IN station and an OUT station with stamp presses, a ledger tape that logs every add and extract, and an auto-check unit on the back side that keeps the data current",
    body: out.join(""),
  });
}

/* ============================================================
   LAYERS: six objects, pulled apart (bottom to top)
   Voice, Providers, Memory, Factory, Pilots, Threads
   ============================================================ */
function layersFigure() {
  const W = 760, H = 940;
  const PLAN = box(-110, -70, 220, 140, 12);
  const T = 9, GAP = 118;
  const z = (i) => i * GAP;
  const top = (i) => z(i) + T;
  const P = k.fitProjection([...k.boxCorners(PLAN, z(0) - 6, z(0)), ...k.boxCorners(PLAN, z(5), top(5) + 58)], W, H, { pad: 70, azimuth: 42 });
  const at = (x, y, zz) => k.iso([x, y, zz], P);
  const out = [ground(P, 0, 0, z(0) - 8, 150, 100)];
  const slab = (i) => S(k.slabOf(PLAN, z(i), T, P, 8, 1.4), { tone: "mid", halo: i > 0 }) + L(k.planOutline(k.insetPlan(PLAN, 5), top(i), P), { tone: "faint" });

  // 0 VOICE: a desk microphone on a weighted base, a pop filter, a level meter and a record lamp
  const voice = () => {
    const o = [slab(0), S(k.cylinder(-50, 0, 24, top(0), 8, P, 44, 0.8), { tone: "mid" }), S(k.cylinder(-50, 0, 3.4, top(0) + 8, 34, P, 20, 0.3), { tone: "lo", crease: "none" })];
    o.push(S(k.cylinder(-50, 0, 9, top(0) + 42, 26, P, 32, 0.8), { tone: "hi" }));
    [48, 54, 60].forEach((zz) => o.push(L(k.ring(-50, 0, 9, top(0) + zz - 6, P), { tone: "faint" })));
    o.push(L(k.ring(-50, 0, 17, top(0) + 34, P), { tone: "lo" }));
    const bars = [6, 14, 24, 16, 30, 20, 10, 26, 14, 8];
    bars.forEach((h, n) => o.push(S(k.slabOf(centred(0 + n * 10.5, 10, 6, 6, 2.5), top(0), h, P, 6, 0.4), { tone: "mid", lit: n === 4, className: n === 4 ? "nv-accent" : undefined })));
    o.push(G("nv-lamp", D([at(78, -40, top(0))], { size: 2, tone: "hi", pulse: true })));
    return o;
  };

  // 1 PROVIDERS: a patch panel with three sockets, cables to a router puck and a failover switch
  const providers = () => {
    const o = [slab(1)];
    const panel = box(-86, -42, 172, 8, 2);
    o.push(S(k.slabOf(panel, top(1), 46, P, 3, 0.8), { tone: "mid", halo: true }));
    [-52, 0, 52].forEach((x, n) => {
      o.push(L(k.sideRing([x, panel.y + panel.d, top(1) + 26], 10, "y", P, 28), { tone: "hi" }));
      o.push(L(k.sideRing([x, panel.y + panel.d, top(1) + 26], 4, "y", P, 14), { tone: "lo" }));
      o.push(D([at(x, panel.y + panel.d, top(1) + 40)], { size: 1.1, tone: n === 1 ? "hi" : "mid", pulse: n === 1 }));
    });
    o.push(S(k.cylinder(0, 28, 20, top(1), 8, P, 40, 0.8), { tone: "mid" }));
    o.push(S(k.cylinder(0, 28, 9, top(1) + 8, 5, P, 28, 0.5), { tone: "hi", lit: true, className: "nv-accent" }));
    [-52, 0, 52].forEach((x, n) => o.push(k.wireSvg(at(x, panel.y + panel.d + 1, top(1) + 6), at(n === 1 ? 0 : n === 0 ? -14 : 14, 28, top(1) + 8), { via: [at(x, 4 + n * 4, top(1) + 2)], tone: n === 1 ? "hi" : "lo", flow: n === 1, size: 1.2 })));
    o.push(S(k.slabOf(centred(78, 30, 22, 14, 3), top(1), 7, P, 4, 0.5), { tone: "mid" }), L(k.lineOnTop([72, 30], [86, 24], top(1) + 7, P), { tone: "hi" }));
    return o;
  };

  // 2 MEMORY: the vault in miniature (door wheel, shelves, a stamp)
  const memory = () => {
    const o = [slab(2)];
    const b = box(-52, -34, 104, 68, 3);
    o.push(S(k.slabOf(b, top(2), 46, P, 4, 0.8), { tone: "mid", halo: true, lit: true, className: "nv-accent" }));
    [14, 26, 38].forEach((zz) => o.push(L(k.lineOnTop([b.x + 4, b.y + b.d], [b.x + b.w - 4, b.y + b.d], top(2) + zz, P), { tone: "lo" })));
    o.push(L(k.sideRing([0, b.y + b.d, top(2) + 24], 17, "y", P, 32), { tone: "hi" }), L(k.sideRing([0, b.y + b.d, top(2) + 24], 6, "y", P, 18), { tone: "lo" }));
    o.push(D([at(0, b.y + b.d, top(2) + 24)], { size: 1.3, tone: "hi" }));
    o.push(G("nv-stamp", S(k.cylinder(78, 0, 8, top(2) + 8, 8, P, 28, 0.5), { tone: "hi" })), S(k.cylinder(78, 0, 4, top(2), 8, P, 20, 0.3), { tone: "lo", crease: "none" }));
    return o;
  };

  // 3 FACTORY: a conveyor with three parts being built and a test gate that lights when a ticket passes
  const factory = () => {
    const o = [slab(3)];
    o.push(S(k.slabOf(box(-92, -18, 184, 36, 4), top(3), 5, P, 4, 0.6), { tone: "lo" }));
    [-88, 88].forEach((x) => o.push(S(k.cylinder(x, 0, 12, top(3) + 5, 4, P, 28, 0.4), { tone: "mid" })));
    [{ x: -56, h: 8 }, { x: -8, h: 14 }, { x: 40, h: 22, ok: true }].forEach(({ x, h, ok }) => {
      o.push(S(k.slabOf(centred(x, 0, 28, 22, 3), top(3) + 5, h, P, 4, 0.7), { tone: "mid", lit: !!ok, className: ok ? "nv-accent" : undefined }));
    });
    const gx = 12;
    [-28, 28].forEach((y) => o.push(S(k.slabOf(centred(gx, y, 8, 8, 1.5), top(3), 46, P, 3, 0.4), { tone: "mid" })));
    o.push(S(k.slabOf(box(gx - 4, -32, 8, 64, 2), top(3) + 46, 8, P, 3, 0.5), { tone: "mid" }));
    o.push(G("nv-lamp", D([at(gx, 0, top(3) + 56)], { size: 2.2, tone: "hi", pulse: true })));
    return o;
  };

  // 4 PILOTS: three docking pods, each with the two-pill face and a status ring
  const pilots = () => {
    const o = [slab(4)];
    [-70, 0, 70].forEach((x, n) => {
      const h = 26 + n * 6;
      o.push(S(k.cylinder(x, 0, 28, top(4), 5, P, 48, 0.8), { tone: "mid" }));
      o.push(L(k.ring(x, 0, 22, top(4) + 5, P), { tone: n === 1 ? "hi" : "lo" }));
      o.push(S(k.slabOf(centred(x, 0, 34, 30, 14), top(4) + 5, h, P, 14, 1), { tone: "mid" }));
      [-8, 8].forEach((dx) => o.push(S(k.slabOf(centred(x + dx, 2, 8, 8, 3.8), top(4) + 5 + h, 14, P, 8, 0.6), { tone: "hi", lit: true, className: "nv-accent" })));
      o.push(G("nv-lamp", D([at(x + 24, 20, top(4) + 5)], { size: 1.4, tone: "hi", pulse: n === 1 })));
    });
    return o;
  };

  // 5 THREADS: a pigeonhole mail wall with speech tokens, one unread
  const threads = () => {
    const o = [slab(5)];
    const wall = box(-80, -28, 160, 56, 2);
    o.push(S(k.slabOf(box(wall.x, wall.y, wall.w, 6, 1), top(5), 58, P, 3, 0.6), { tone: "lo" })); // backboard
    [0, 1, 2].forEach((r) => o.push(S(k.slabOf(box(wall.x, wall.y, wall.w, wall.d, 1), top(5) + r * 20, 3, P, 3, 0.3), { tone: "mid" })));
    [-80, -40, 0, 40, 80].forEach((x) => o.push(S(k.slabOf(box(x - 1.5, wall.y, 3, wall.d, 0.5), top(5), 58, P, 2, 0.2), { tone: "mid", crease: "none" })));
    const tokens = [[-60, 0], [-20, 0], [20, 1], [60, 2], [-20, 2], [20, 0]];
    far(P, tokens.map(([x, r]) => ({ x, y: 0, r }))).forEach(({ x, r }, n) => o.push(S(k.slabOf(centred(x, 6, 24, 14, 6), top(5) + r * 20 + 3, 9, P, 8, 0.5), { tone: "hi", lit: x === 20 && r === 1, className: x === 20 && r === 1 ? "nv-accent" : undefined })));
    return o;
  };

  const layers = [voice, providers, memory, factory, pilots, threads];
  const names = ["Voice", "Providers", "Memory", "Factory", "Pilots", "Threads"];
  out.push([[-100, -62], [100, -62], [-100, 62], [100, 62]].map(([x, y]) => L(k.segment([x, y, z(0) + T], [x, y, top(5) + 6], P), { tone: "faint", dashed: true })).join(""));
  layers.forEach((draw, i) => out.push(`<g class="iso-layer" data-layer="${names[i].toLowerCase()}" style="--i:${i}">${draw().join("")}</g>`));
  names.forEach((n, i) => out.push(tagLeft(P, PLAN, top(i), n)));
  return k.figureSvg({
    width: W, height: H, className: "nv-anatomy nv-anatomy-layers",
    label: "The six layers of Sequence Nova pulled apart, each drawn as its own object: Voice (a desk microphone), Providers (a patch panel with failover), Memory (a small vault), Factory (a conveyor with a test gate), Pilots (docking pods with the two-pill face) and Threads (a pigeonhole mail wall)",
    body: out.join(""),
  });
}

const layers = layersFigure();
const memory = memoryFigure();
writeFileSync(join(OUT, "layers.svg"), layers);
writeFileSync(join(OUT, "memory.svg"), memory);
for (const theme of ["dark", "light"]) writeFileSync(join(OUT, `preview-${theme}.html`), k.pageHtml({ title: "Sequence Nova anatomy figures v3", theme, width: 820, body: `${memory}${layers}` }));
console.log(`wrote layers.svg (${layers.length} B), memory.svg (${memory.length} B) and two preview pages to ${OUT}`);
