// Port of native/kit/src/marks/shapes.rs: the twelve Pilot shapes as outlines in the 0..100 box.
const { PI, cos, sin, abs, sqrt, hypot, atan2, tan, acos, max, min } = Math; const TAU = 2 * PI;
const SOLID = PI * 43 * 43, EXTENT = 90, MAX_EXTENT = 96, N = 720;
const polar = (r) => Array.from({ length: N }, (_, i) => { const t = (i / N) * TAU; return [r(t) * cos(t), r(t) * sin(t)]; });
const squircle = (t, n) => (abs(cos(t)) ** n + abs(sin(t)) ** n) ** (-1 / n);
const softPoly = (t, n, face, p, puff) => { let reach = 0; for (let k = 0; k < n; k++) reach += max(0, cos(t - face - (k * TAU) / n)) ** p; return reach ** (-1 / p) * (1 + (puff * (1 + cos(n * (t - face)))) / 2); };
function heart([qx, qy]) { const C = [50, 60], HALF = 25, POINT = 7, BLEND = 9, R = Math.SQRT1_2; const x = qx - C[0], y = qy - C[1]; const u = (x + y) * R, v = (y - x) * R; const du = abs(u) - (HALF - POINT), dv = abs(v) - (HALF - POINT); const sq = hypot(max(du, 0), max(dv, 0)) + min(max(du, dv), 0) - POINT; const off = HALF * R; const lobe = (cx) => hypot(qx - cx, qy - (C[1] - HALF * R)) - HALF; const lobes = min(lobe(C[0] - off), lobe(C[0] + off)); const k = max(BLEND - abs(sq - lobes), 0) / BLEND; return min(sq, lobes) - (k * k * BLEND) / 4; }
function outlineOf(inside, c) { const n = N * 2; return Array.from({ length: n }, (_, i) => { const t = (i / n) * TAU; const at = (r) => [c[0] + r * cos(t), c[1] + r * sin(t)]; let r = 80; while (r > 0 && inside(at(r)) > 0) r -= 0.5; let lo = max(r, 0), hi = r + 0.5; for (let j = 0; j < 24; j++) { const m = (lo + hi) / 2; if (inside(at(m)) > 0) hi = m; else lo = m; } return at(lo); }); }
function rounded(pts, radii) { const n = pts.length, out = []; for (let i = 0; i < n; i++) { const a = pts[(i + n - 1) % n], v = pts[i], b = pts[(i + 1) % n]; const la = hypot(a[0] - v[0], a[1] - v[1]), lb = hypot(b[0] - v[0], b[1] - v[1]); const u1 = [(a[0] - v[0]) / la, (a[1] - v[1]) / la], u2 = [(b[0] - v[0]) / lb, (b[1] - v[1]) / lb]; const half = acos(Math.min(1, Math.max(-1, u1[0] * u2[0] + u1[1] * u2[1]))) / 2; const d = min(radii[i] / tan(half), la / 2, lb / 2); const r = d * tan(half); const t1 = [v[0] + u1[0] * d, v[1] + u1[1] * d], t2 = [v[0] + u2[0] * d, v[1] + u2[1] * d]; const bis = [u1[0] + u2[0], u1[1] + u2[1]]; const bl = hypot(...bis); const c = [v[0] + (bis[0] / bl) * r / sin(half), v[1] + (bis[1] / bl) * r / sin(half)]; const a1 = atan2(t1[1] - c[1], t1[0] - c[0]), a2 = atan2(t2[1] - c[1], t2[0] - c[0]); let sw = a2 - a1; while (sw > PI) sw -= TAU; while (sw < -PI) sw += TAU; const steps = max(Math.ceil((abs(sw) * N) / TAU), 2); for (let s = 0; s <= steps; s++) { const an = a1 + (sw * s) / steps; const q = [c[0] + r * cos(an), c[1] + r * sin(an)]; const l = out[out.length - 1]; if (!l || hypot(l[0] - q[0], l[1] - q[1]) > 1e-4) out.push(q); } } return out; }
function reach(p, c, t) { const d = [cos(t), sin(t)]; if (p[0] === 'disc') { const [, q, r] = p; const ox = q[0] - c[0], oy = q[1] - c[1]; const along = ox * d[0] + oy * d[1]; const disc = r * r - (ox * ox + oy * oy) + along * along; if (disc < 0) return null; const f = along + sqrt(disc); return f > 0 ? f : null; } const [, a, b] = p; let lo = -Infinity, hi = Infinity; for (const [o, dd, mn, mx] of [[c[0], d[0], a[0], b[0]], [c[1], d[1], a[1], b[1]]]) { if (abs(dd) < 1e-6) { if (o < mn || o > mx) return null; } else { const t0 = (mn - o) / dd, t1 = (mx - o) / dd; lo = max(lo, min(t0, t1)); hi = min(hi, max(t0, t1)); } } return hi >= max(lo, 0) ? hi : null; }
function union(prims, c) { const n = N * 2, out = []; for (let i = 0; i < n; i++) { const t = (i / n) * TAU; const r = prims.reduce((m, p) => { const f = reach(p, c, t); return f == null ? m : max(m, f); }, 0); if (r > 0) out.push([c[0] + r * cos(t), c[1] + r * sin(t)]); } return out; }
const bounds = (p) => p.reduce(([a, b, c, d], q) => [min(a, q[0]), min(b, q[1]), max(c, q[0]), max(d, q[1])], [1e9, 1e9, -1e9, -1e9]);
const area = (p) => abs(p.reduce((s, q, i) => { const r = p[(i + 1) % p.length]; return s + q[0] * r[1] - r[0] * q[1]; }, 0)) / 2;
function centroid(p) { let a = 0, cx = 0, cy = 0; p.forEach((q, i) => { const r = p[(i + 1) % p.length]; const cr = q[0] * r[1] - r[0] * q[1]; a += cr; cx += (q[0] + r[0]) * cr; cy += (q[1] + r[1]) * cr; }); return [cx / (3 * a), cy / (3 * a)]; }
function fitOf(p) { const [x0, y0, x1, y1] = bounds(p); const across = max(x1 - x0, y1 - y0); const k = min(sqrt(sqrt(SOLID / area(p)) * (EXTENT / across)), MAX_EXTENT / across); const c = [(x0 + x1) / 2, (y0 + y1) / 2]; return (q) => [50 + (q[0] - c[0]) * k, 50 + (q[1] - c[1]) * k]; }
const RAW = {
  circle: () => polar(() => 1), squircle: () => polar((t) => squircle(t, 4.5)), octagon: () => polar((t) => softPoly(t, 8, 0, 40, 0.03)),
  leaf: () => rounded([[0, 0], [100, 0], [100, 100], [0, 100]], [46, 10, 46, 10]),
  cloud: () => union([['disc', [50, 32], 28], ['disc', [26, 60], 22], ['disc', [74, 60], 22], ['rect', [26, 60], [74, 82]]], [50, 56]),
  blob: () => polar((t) => squircle(t, 2.6) * (1 + 0.05 * sin(2 * t + 0.9) + 0.03 * cos(3 * t))),
  hexagon: () => polar((t) => softPoly(t, 6, 0, 24, 0.04)), heart: () => outlineOf(heart, [50, 58]),
  diamond: () => polar((t) => softPoly(t, 4, PI / 4, 5, 0.06)).map(([x, y]) => [0.92 * x, y]),
  burst: () => polar((t) => 1 + 0.075 * cos(10 * t + PI)),
  star: () => rounded(Array.from({ length: 10 }, (_, i) => { const r = i % 2 ? 0.62 : 1; const a = -PI / 2 + (i * PI) / 5; return [r * cos(a), r * sin(a)]; }), Array.from({ length: 10 }, (_, i) => (i % 2 ? 0.16 : 0.22))),
  flower: () => union([...Array.from({ length: 5 }, (_, i) => { const a = -PI / 2 + (i * TAU) / 5; return ['disc', [50 + 26 * cos(a), 50 + 26 * sin(a)], 22]; }), ['disc', [50, 50], 26]], [50, 50]),
};
const out = {};
for (const [k, f] of Object.entries(RAW)) {
  const raw = f(); const fit = fitOf(raw); const pts = raw.map(fit);
  const step = Math.max(1, Math.floor(pts.length / 160)); const keep = pts.filter((_, i) => i % step === 0);
  const [cx, cy] = centroid(pts);
  out[k] = { d: 'M' + keep.map((p) => p.map((v) => v.toFixed(2)).join(' ')).join('L') + 'Z', eye: [+cx.toFixed(2), +cy.toFixed(2)] };
}
require('fs').writeFileSync(__dirname + '/shapes.json', JSON.stringify(out));
const B = (s) => { const k = Math.floor(s / 72) % 13; return k; };
console.log('seed shapes (0 = legacy):', { lead: B(0x5e5ea2c4), scout: B(0x5c07), shipper: B(0xa71a5), reviewer: B(0x1217) }, 'legacy design idx', [0x5e5ea2c4, 0x5c07, 0xa71a5, 0x1217].map((s) => (s % 72) % 9));
