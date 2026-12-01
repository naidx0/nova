/**
 * The Pilot bot marks on the web: the same nine designs, swatches and motion rig the kit draws
 * (native/kit/src/marks/bot_marks.rs, bot_motion.rs, bot_alloc.rs), ported from the owner-approved
 * source the kit was ported from — lanes/design/bots index.html round 3. One filled outline plus an
 * eye pair and at most one feature in a 100-unit box; one pose function drives every mark; a state
 * change blends over MOOD_MS and an eye-shape change swaps inside a blink. Reduced motion holds the
 * rest pose and shows the state by eye shape alone.
 *
 * ---- ported from open-bot-avatar (motion.ts, mood.ts, render.ts) ----
 * MIT License
 *
 * Copyright (c) 2026 Dominik Scholz
 *
 * Permission is hereby granted, free of charge, to any person obtaining a copy
 * of this software and associated documentation files (the "Software"), to deal
 * in the Software without restriction, including without limitation the rights
 * to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 * copies of the Software, and to permit persons to whom the Software is
 * furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in all
 * copies or substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 * AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
 * OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
 * SOFTWARE.
 */

export function hashString(s: string): number {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return h >>> 0;
}

function noise(seed: number, n: number): number {
  let h = (seed ^ Math.imul(n | 0, 0x9e3779b1)) >>> 0;
  h = Math.imul(h ^ (h >>> 16), 0x85ebca6b);
  h = Math.imul(h ^ (h >>> 13), 0xc2b2ae35);
  h ^= h >>> 16;
  return (h >>> 0) / 4294967296;
}
const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v));
const smooth = (u: number) => {
  const x = clamp(u, 0, 1);
  return x * x * (3 - 2 * x);
};
function blinkAt(seed: number, t: number): number {
  const SLOT = 4.2,
    DUR = 0.19;
  const slot = Math.floor(t / SLOT);
  let c = 0;
  for (const s of [slot - 1, slot]) {
    const st = s * SLOT + 0.5 + noise(seed, s * 2) * 2.9;
    const sts = noise(seed, s * 2 + 1) > 0.8 ? [st, st + 0.34] : [st];
    for (const b of sts) {
      const u = (t - b) / DUR;
      if (u > 0 && u < 1) c = Math.max(c, Math.sin(Math.PI * u));
    }
  }
  return c;
}
function wanderAt(seed: number, t: number): [number, number] {
  const SLOT = 1.9;
  const s = Math.floor(t / SLOT);
  const tg = (k: number): [number, number] =>
    noise(seed, 1000 + k * 3) < 0.4
      ? [0, 0]
      : [(noise(seed, 1001 + k * 3) * 2 - 1) * 0.6, (noise(seed, 1002 + k * 3) * 2 - 1) * 0.35];
  const a = tg(s - 1),
    b = tg(s);
  const e = smooth((t - s * SLOT) / 0.16);
  return [a[0] + (b[0] - a[0]) * e, a[1] + (b[1] - a[1]) * e];
}

export const MOOD_MS = 420;
const HAPPY_ARC = { halfWidth: 0.72, base: 0.1, peak: 0.42, stroke: 0.6 };
const NUM = ['yaw', 'roll', 'lift', 'sx', 'sy', 'gx', 'gy', 'blink', 'sqL', 'sqR', 'lid', 'wig'] as const;

export type EyeShape = 'pill' | 'round' | 'happy';
export interface Pose {
  eye: EyeShape;
  yaw: number;
  roll: number;
  lift: number;
  sx: number;
  sy: number;
  gx: number;
  gy: number;
  blink: number;
  sqL: number;
  sqR: number;
  lid: number;
  wig: number;
}

/* blendPoses: numbers ease; a change of eye shape swaps halfway, inside a blink. */
function blendPoses(a: Pose, b: Pose, t: number): Pose {
  const k = clamp(t, 0, 1);
  const P = { ...b, eye: b.eye };
  for (const n of NUM) (P[n] as number) = a[n] + (b[n] - a[n]) * k;
  if (a.eye !== b.eye) {
    P.eye = k < 0.5 ? a.eye : b.eye;
    P.blink = Math.max(P.blink, 1 - Math.abs(2 * k - 1));
  }
  return P;
}

const TAU = Math.PI * 2;

export type BotState = 'idle' | 'thinking' | 'working' | 'waiting' | 'happy';
export const BOT_STATES: readonly BotState[] = ['idle', 'thinking', 'working', 'waiting', 'happy'];

/** moodPose (open-bot-avatar) flattened to 2D, livelier, plus working and waiting; `rest` freezes it
 *  the way prefers-reduced-motion does. */
export function pose(seed: number, time: number, state: BotState, rest = false): Pose {
  const t = rest ? 0 : time + noise(seed, 7) * 10;
  const wave = (p: number, o = 0) => (rest ? 0 : Math.sin((TAU * t) / p + o));
  const P: Pose = { yaw: 0, roll: 0, lift: 0, sx: 1, sy: 1, gx: 0, gy: 0, blink: 0, sqL: 0, sqR: 0, lid: 0, wig: 0, eye: 'pill' };
  if (state === 'happy') {
    const period = 0.92,
      p = rest ? 0.5 : (((t % period) + period) % period) / period;
    const air = 4 * p * (1 - p),
      land = rest ? 0 : clamp(1 - Math.min(p, 1 - p) / 0.12, 0, 1),
      m = rest ? 0 : 1;
    P.lift = -5.2 * air * m;
    P.sy = 1 - 0.11 * land + 0.05 * air * m;
    P.sx = 1 + 0.09 * land - 0.02 * air * m;
    P.roll = 5.5 * wave(period * 2);
    P.yaw = 0.1 * wave(period * 2, 0.6);
    P.eye = 'happy';
    P.wig = 16 * wave(period, 1.2);
  } else if (state === 'thinking') {
    P.yaw = 0.12 + 0.05 * wave(7.3);
    P.roll = -6 + 1.8 * wave(4.1);
    P.lift = -1.1 * (1 - Math.cos((TAU * t) / 5.2)) * (rest ? 0 : 1);
    P.gx = 0.55 + 0.3 * wave(5.6);
    P.gy = -0.8;
    P.sqL = 0.22;
    P.sqR = 0.32 + 0.1 * wave(3.1);
    if (!rest) P.blink = blinkAt(seed, t * 0.7);
    P.wig = 4 * wave(4.1, 1);
  } else if (state === 'working') {
    const period = 0.62,
      p = rest ? 0.5 : (((t % period) + period) % period) / period;
    const air = Math.sin(Math.PI * p),
      land = rest ? 0 : clamp(1 - Math.min(p, 1 - p) / 0.14, 0, 1);
    P.lift = rest ? 0 : -2.8 * air;
    P.sy = 1 - 0.07 * land;
    P.sx = 1 + 0.05 * land;
    P.roll = 1.6 * wave(period * 2);
    const step = Math.floor(t / 0.55),
      e = smooth((t - step * 0.55) / 0.12);
    const side = (k: number) => (k % 2 === 0 ? -0.6 : 0.6);
    P.gx = rest ? 0 : side(step - 1) + (side(step) - side(step - 1)) * e;
    P.gy = 0.25;
    P.lid = 0.5;
    if (!rest) P.blink = blinkAt(seed ^ 0x55, t * 0.8);
    P.wig = 9 * wave(period / 1.5);
  } else if (state === 'waiting') {
    P.eye = 'round';
    P.roll = rest ? 6 : 6 + 1.5 * wave(3.6);
    P.lift = -0.8 * (1 - Math.cos((TAU * t) / 4.6)) * (rest ? 0 : 1);
    P.gx = -0.35 + 0.1 * wave(5);
    P.gy = -0.55;
    if (!rest) P.blink = blinkAt(seed, t);
    P.wig = 3 * wave(3.6, 0.5);
  } else {
    P.yaw = 0.07 * wave(6.1);
    P.roll = 2.4 * wave(5.3, 2);
    P.lift = rest ? 0 : -1 * (1 - Math.cos((TAU * t) / 3.4));
    const breath = wave(3.4, -Math.PI / 2);
    P.sy = 1 + 0.02 * breath;
    P.sx = 1 - 0.014 * breath;
    P.wig = 4 * wave(2.6);
    if (!rest) {
      P.blink = blinkAt(seed, t);
      [P.gx, P.gy] = wanderAt(seed, t);
      P.gx *= 1.25;
      P.gy *= 1.25;
      // perk: a seeded small hop with a glance, about one slot in three
      const SL = 6.3,
        s = Math.floor(t / SL);
      if (noise(seed, 500 + s) < 0.4) {
        const st = s * SL + 0.6 + noise(seed, 501 + s) * 4.2,
          u = (t - st) / 0.5;
        if (u > 0 && u < 1) {
          const air = 4 * u * (1 - u),
            land = clamp(1 - Math.min(u, 1 - u) / 0.15, 0, 1);
          P.lift -= 4 * air;
          P.sy -= 0.08 * land;
          P.sx += 0.06 * land;
          P.wig += 12 * Math.sin(TAU * u);
          P.gx = noise(seed, 502 + s) < 0.5 ? -0.7 : 0.7;
          P.gy = -0.2;
        }
      }
    }
  }
  return P;
}

/** A state tour for marks that show off (the h1, the roster): idle, thinking, working, waiting,
 *  happy, rest on each, then around again — index.html's CYCLE. */
export const BOT_CYCLE: readonly (readonly [BotState, number])[] = [
  ['idle', 4.2],
  ['thinking', 3.2],
  ['working', 3.2],
  ['waiting', 3.2],
  ['happy', 2.6],
];
const CYC_T = BOT_CYCLE.reduce((a, c) => a + c[1], 0);
export function cycleStateAt(t: number): BotState {
  let x = ((t % CYC_T) + CYC_T) % CYC_T;
  for (const [s, d] of BOT_CYCLE) {
    if (x < d) return s;
    x -= d;
  }
  return 'idle';
}

/** The pose a mark draws at `t` while its state blends over MOOD_MS from `prev`. */
export function poseAt(seed: number, t: number, cur: BotState, prev: BotState, sinceMs: number, nowMs: number, rest = false): Pose {
  const b = pose(seed, t, cur, rest);
  const k = (nowMs - sinceMs) / MOOD_MS;
  if (k >= 1) return b;
  return blendPoses(pose(seed, t, prev, rest), b, smooth(k));
}

/* ---------- palette ---------- */

/** The kit's eight Pilot swatches in `pilot_swatches()` order — no blue, no red (MARKS.md). */
export const SWATCHES = {
  ink: { l: '#2e2e33', d: '#e6e6ea' },
  green: { l: '#079343', d: '#28bc5e' },
  violet: { l: '#886bee', d: '#9f89fe' },
  orange: { l: '#d16100', d: '#f37513' },
  teal: { l: '#0b9488', d: '#0cb6a8' },
  magenta: { l: '#c74fb3', d: '#e06dca' },
  amber: { l: '#b37903', d: '#d28f09' },
  cyan: { l: '#0090a8', d: '#0eb1cd' },
} as const;
export type SwatchName = keyof typeof SWATCHES;
export const SWATCH_NAMES = Object.keys(SWATCHES) as SwatchName[];
const GROUND = { light: '#ffffff', dark: '#1c1c1e' };

const hexToRgb = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
const toHex = (c: number[]) => '#' + c.map((v) => Math.round(clamp(v, 0, 255)).toString(16).padStart(2, '0')).join('');
const mix = (a: string, b: string, t: number) => toHex(hexToRgb(a).map((v, i) => v + (hexToRgb(b)[i] - v) * t));
const f = (n: number) => +n.toFixed(2);

/* ---------- designs: body outline + eye pair + at most one feature ---------- */

interface Ctx {
  ink: string;
  ec: string;
  size: number;
  dark: boolean;
}
interface Design {
  ex: number;
  ey: number;
  sp: number;
  base: number;
  es?: number;
  glow?: boolean;
  eyeCol?: (c: Ctx) => string;
  maxH: (size: number) => number;
  draw: (c: Ctx, p: Pose) => string;
}

const rr = (x: number, y: number, w: number, h: number, r: number, c: string) =>
  `<rect x="${f(x)}" y="${f(y)}" width="${f(w)}" height="${f(h)}" rx="${f(r)}" fill="${c}"/>`;
const circ = (x: number, y: number, r: number, c: string) => `<circle cx="${f(x)}" cy="${f(y)}" r="${f(r)}" fill="${c}"/>`;
const path = (d: string, c: string) => `<path d="${d}" fill="${c}"/>`;
const rpath = (d: string, c: string, w: number) =>
  `<path d="${d}" fill="${c}" stroke="${c}" stroke-width="${w}" stroke-linejoin="round"/>`;
const line = (d: string, c: string, w: number) =>
  `<path d="${d}" fill="none" stroke="${c}" stroke-width="${f(w)}" stroke-linecap="round"/>`;
const rot = (a: number, x: number, y: number, s: string) => `<g transform="rotate(${f(a)} ${x} ${y})">${s}</g>`;
const minW = (size: number) => 120 / size; // 1.2 px at any size
const darkInset = (c: Ctx) => (c.dark ? GROUND.dark : mix(c.ink, '#000000', 0.5));
const glowEye = (c: Ctx) => (c.dark ? c.ink : mix(c.ink, '#ffffff', 0.86));
const mirror = (d: string) => d.replace(/(-?[\d.]+) (-?[\d.]+)/g, (_m, x, y) => `${f(100 - Number(x))} ${y}`);

const BAT_WING = 'M29 46 C20 35 10 33 3 37 C6 45 6 53 5 61 Q11 56 15 62 Q19 56 27 66 Z';

/** The nine designs the kit keeps (`BotDesign::ALL` order). */
export const DESIGNS = {
  antenna: {
    ex: 50, ey: 62, sp: 26, base: 90, maxH: (s: number) => (s <= 16 ? 26 : 20),
    draw: (c, P) => {
      const sw = Math.max(5, minW(c.size));
      return rot(P.wig * 1.6 - P.roll * 0.8, 56, 38, line('M56 38 L64 22', c.ink, sw) + circ(66, 18, 7.5, c.ink)) + rr(10, 36, 80, 54, 27, c.ink);
    },
  },
  block: {
    ex: 50, ey: 54, sp: 26, base: 85, maxH: (s: number) => (s <= 16 ? 28 : 20),
    draw: (c, P) => {
      const y = P.wig * 0.35;
      return rr(11, 47 + y, 11, 18, 4, c.ink) + rr(78, 47 - y, 11, 18, 4, c.ink) + rr(19, 27, 62, 58, 11, c.ink);
    },
  },
  bat: {
    ex: 50, ey: 57, sp: 22, base: 86, maxH: (s: number) => (s <= 16 ? 24 : 18),
    draw: (c, P) => {
      const a = P.wig * 1.5;
      return (
        rot(a, 29, 50, path(BAT_WING, c.ink)) +
        rot(-a, 71, 50, path(mirror(BAT_WING), c.ink)) +
        rpath('M34 34 L30 13 L44 28 Q50 26 56 28 L70 13 L66 34 Q76 44 75 58 Q73 84 50 86 Q27 84 25 58 Q24 44 34 34Z', c.ink, 2)
      );
    },
  },
  mushroom: {
    ex: 50, ey: 72, sp: 20, base: 89, maxH: (s: number) => (s <= 16 ? 20 : 16),
    draw: (c, P) => {
      const sc = c.dark ? mix(c.ink, GROUND.dark, 0.55) : mix(c.ink, '#ffffff', 0.6),
        r = Math.max(4.5, 60 / c.size);
      return (
        path('M31 52 L69 52 C72 66 72 80 68 86 C64 90 36 90 32 86 C28 80 28 66 31 52Z', c.ink) +
        rot(P.wig * 0.45, 50, 58, path('M8 50 C8 26 28 12 50 12 C72 12 92 26 92 50 C92 56 88 58 82 58 L18 58 C12 58 8 56 8 50Z', c.ink) + circ(30, 36, r + 1, sc) + circ(62, 24, r, sc) + circ(76, 43, r, sc))
      );
    },
  },
  acorn: {
    ex: 50, ey: 60, sp: 22, base: 92, maxH: (s: number) => (s <= 16 ? 22 : 17),
    draw: (c, P) =>
      rot(P.wig * 1.4, 50, 22, rr(45.5, 7, 9, 18, 4.5, c.ink)) +
      path('M22 44 L78 44 C78 66 66 84 50 92 C34 84 22 66 22 44Z', c.ink) +
      path('M14 40 C14 26 30 19 50 19 C70 19 86 26 86 40 C86 45 82 47 77 47 L23 47 C18 47 14 45 14 40Z', c.ink),
  },
  bell: {
    ex: 50, ey: 48, sp: 20, base: 88, maxH: (s: number) => (s <= 16 ? 24 : 18),
    draw: (c, P) =>
      rot(P.wig * 1.8 - P.roll, 50, 62, circ(50, 87, Math.max(6.5, minW(c.size)), c.ink)) +
      path('M50 7 C54.5 7 57 10.5 55.5 14.4 C67 16.5 74 26 74 42 L76 63 C76.5 70 84 72 86 77 C87 80.5 85 82 81.5 82 L18.5 82 C15 82 13 80.5 14 77 C16 72 23.5 70 24 63 L26 42 C26 26 33 16.5 44.5 14.4 C43 10.5 45.5 7 50 7Z', c.ink),
  },
  owl: {
    ex: 50, ey: 54, sp: 30, base: 90, es: 1.1,
    eyeCol: (c) => (c.dark ? GROUND.dark : mix(c.ink, '#000000', 0.55)),
    maxH: (s: number) => (s <= 16 ? 26 : 20),
    draw: (c, P) => {
      const a = P.wig * 0.8,
        dc = c.dark ? mix(c.ink, GROUND.dark, 0.45) : mix(c.ink, '#ffffff', 0.42),
        r = c.size <= 16 ? 17 : 15.5,
        sp = 30 * (c.size <= 16 ? 1.1 : 1) * 1.1 ** 0.5;
      return (
        rot(-a, 24, 32, rpath('M22 36 L8 17 L36 27Z', c.ink, 5)) +
        rot(a, 76, 32, rpath('M78 36 L92 17 L64 27Z', c.ink, 5)) +
        path('M50 22 C74 22 88 36 88 56 C88 77 72 90 50 90 C28 90 12 77 12 56 C12 36 26 22 50 22Z', c.ink) +
        circ(50 - sp / 2, 54, r, dc) +
        circ(50 + sp / 2, 54, r, dc)
      );
    },
  },
  fox: {
    ex: 50, ey: 46, sp: 28, base: 88, maxH: (s: number) => (s <= 16 ? 22 : 17),
    draw: (c, P) => {
      const a = P.wig * 0.9;
      return (
        rot(-a, 28, 30, rpath('M17 33 L21 6 L44 28Z', c.ink, 4)) +
        rot(a * 0.7, 72, 30, rpath('M83 33 L79 6 L56 28Z', c.ink, 4)) +
        path('M14 35 C14 30 18 27 23 27 L77 27 C82 27 86 30 86 35 C84 55 67 79 55 86 C51.5 88.5 48.5 88.5 45 86 C33 79 16 55 14 35Z', c.ink)
      );
    },
  },
  onigiri: {
    ex: 50, ey: 54, sp: 22, base: 89, maxH: (s: number) => (s <= 16 ? 22 : 17),
    draw: (c, _P) =>
      path('M50 11 C56 11 60 15 64 21 L89 69 C93 80 87 89 76 89 L24 89 C13 89 7 80 11 69 L36 21 C40 15 44 11 50 11Z', c.ink) + rr(32, 70, 36, 19, 3, darkInset(c)),
  },
} as const satisfies Record<string, Design>;
export type BotDesignId = keyof typeof DESIGNS;
export const BOT_DESIGNS = Object.keys(DESIGNS) as BotDesignId[];

/* ---------- eyes and the composed svg ---------- */

/* Eye width is 6 units at 56 px, 8 at 28 and 10.5 at 16, interpolated between, clamped outside (the kit's `eye_width`). */
const EW = (s: number) => (s <= 16 ? 10.5 : s <= 28 ? 10.5 - ((s - 16) * 2.5) / 12 : s <= 56 ? 8 - ((s - 28) * 2) / 28 : 6);
function eyesSvg(D: Design, c: Ctx, P: Pose): string {
  const size = c.size,
    w = EW(size) * (D.es || 1),
    h = Math.min(w * 2.5, D.maxH(size));
  const sp = D.sp * (size <= 16 ? 1.1 : 1) * (D.es || 1) ** 0.5,
    k = size <= 16 ? 0.7 : 1;
  const dx = P.gx * 4.5 * k + P.yaw * 16,
    dy = P.gy * 3.5 * k,
    col = D.eyeCol ? D.eyeCol(c) : D.glow ? glowEye(c) : c.ec;
  let out = '';
  for (const i of [-1, 1]) {
    const ex = D.ex + (i * sp) / 2 + dx,
      ey = D.ey + dy;
    if (P.eye === 'happy') {
      const hw = w * HAPPY_ARC.halfWidth,
        base = ey + h * HAPPY_ARC.base;
      out += line(`M${f(ex - hw)} ${f(base)}Q${f(ex)} ${f(ey - h * HAPPY_ARC.peak)} ${f(ex + hw)} ${f(base)}`, col, Math.max(w * HAPPY_ARC.stroke, minW(size)));
    } else if (P.eye === 'round') {
      const r = Math.min(w * 0.8, h / 2);
      out += `<ellipse cx="${f(ex)}" cy="${f(ey)}" rx="${f(r)}" ry="${f(Math.max(r * (1 - P.blink), w * 0.28))}" fill="${col}"/>`;
    } else {
      const sq = i < 0 ? P.sqL : P.sqR;
      const open = Math.max(h * Math.max(0.09, (1 - P.blink) * (1 - sq * 0.4) * (1 - P.lid)), w * 0.55);
      const yy = ey + (h - open) * 0.18;
      out += rr(ex - w / 2, yy - open / 2, w, open, Math.min(w, open) / 2, col);
    }
  }
  return out;
}

/** One instant of one mark, as an svg string (index.html `svgOf`). */
export function botSvg(design: BotDesignId, swatch: SwatchName, size: number, dark: boolean, P: Pose): string {
  const D = DESIGNS[design];
  const ink = SWATCHES[swatch][dark ? 'd' : 'l'];
  const c: Ctx = { ink, ec: dark ? GROUND.dark : mix(ink, '#ffffff', 0.85), size, dark };
  const b = D.base;
  return `<svg width="${size}" height="${size}" viewBox="0 0 100 100" aria-hidden="true"><g transform="translate(0 ${f(P.lift)}) rotate(${f(P.roll)} 50 ${b}) translate(50 ${b}) scale(${f(P.sx)} ${f(P.sy)}) translate(-50 -${b})">${D.draw(c, P)}${eyesSvg(D, c, P)}</g></svg>`;
}

/* ---------- the pair a Pilot's mark draws ---------- */

/** `bot_alloc::pair_of`: seed % 72 names the pair (`p % 9` the design, `p / 9` the swatch). */
export function pairOf(seed: number): [BotDesignId, SwatchName] {
  const p = seed % 72;
  return [BOT_DESIGNS[p % 9], SWATCH_NAMES[Math.floor(p / 9)]];
}

/** The house Pilots' pairs, worked out the way the kit resolves them (the preset's seed carries
 *  the design; its colour pick — graphite, green, violet, orange — carries the swatch). */
export const NAMED = {
  researcher: { design: 'mushroom', swatch: 'ink', seed: 0x5e5ea2c4 },
  scout: { design: 'owl', swatch: 'green', seed: 0x5c07 },
  atlas: { design: 'mushroom', swatch: 'violet', seed: 0xa71a5 },
  iris: { design: 'bell', swatch: 'orange', seed: 0x1217 },
} as const satisfies Record<string, { design: BotDesignId; swatch: SwatchName; seed: number }>;
export type NamedPilot = keyof typeof NAMED;
