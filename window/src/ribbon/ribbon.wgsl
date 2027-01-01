// The ribbon of Nova: one sheet of silk, the same one everywhere, and each place looks at another piece of it. It follows prim.wgsl,
// as every registered paint does, and uses from it only `Prim` and `data`. All names begin with rb_, so that nothing in the kit is
// hidden. It knows no ground: where it is dark it is not there, and what it lies on is seen.
//
// Its record, rows after the header row (data[pr.paint], whose .zw is the top left of the box):
//  0 size: width, height in logical px;  z: device px in one logical px;  w: samples along each edge of a dot (3, while it moves 2)
//  1 focus x, focus y;  z: where the pull ends;  w: how much of the ribbon is still missing (0 whole, 1 threads)
//  2 where words stand: from, to, how much is left there, side (0 down the height, 1 along the width)
//  3 grain, how far away it is seen from, 0, 0

var<private> rb: array<vec4f, 4>;

// turn and lie in radians
const RB_TURN = 0.8028515;
const RB_BOW = -0.4;
const RB_SEED = 5.0;
const RB_LIE = -0.5235988;
const RB_BEND = 0.5;
const RB_FOLD = 0.16;
const RB_BANDS = 4.0;
const RB_ROLL = 0.6;
const RB_FEATHER = 0.36;
const RB_HAIRS = 0.24;
const RB_FROM = -2.6;
const RB_DRY = 0.6;
// its four paints, straight sRGB: 4d1160, d8702a, ffb26c, ffeeda
const RB_DEEP = vec3f(0.3019608, 0.0666667, 0.3764706);
const RB_BODY = vec3f(0.8470588, 0.4392157, 0.1647059);
const RB_SECOND = vec3f(1.0, 0.6980392, 0.4235294);
const RB_LIGHT = vec3f(1.0, 0.9333333, 0.8549020);

struct RbHit { s: f32, z: f32, dy: f32, n: vec3f };

// smoothstep, which may also fall: the built-in one is not defined for that
fn rb_ss(a: f32, b: f32, x: f32) -> f32 {
	let t = clamp((x - a) / (b - a), 0.0, 1.0);
	return t * t * (3.0 - 2.0 * t);
}
fn rb_h2(at: vec2f) -> f32 {
	var p = fract(at * vec2f(0.1031, 0.1030));
	p += dot(p, p.yx + 33.33);
	return fract((p.x + p.y) * p.x * 13.7 + p.y * 7.3);
}
fn rb_n2(p: vec2f) -> f32 {
	var i = floor(p);
	var f = p - i;
	f = f * f * (3.0 - 2.0 * f);
	i += RB_SEED * 17.0;
	return mix(mix(rb_h2(i), rb_h2(i + vec2f(1.0, 0.0)), f.x),
		mix(rb_h2(i + vec2f(0.0, 1.0)), rb_h2(i + vec2f(1.0, 1.0)), f.x), f.y);
}
fn rb_lin(c: vec3f) -> vec3f { return pow(c, vec3f(2.2)); }
fn rb_paint_at(at: f32) -> vec3f {
	let u = clamp(at, 0.0, 1.0) * 3.0;
	let a = mix(rb_lin(RB_DEEP), rb_lin(RB_BODY), rb_ss(0.0, 1.0, u));
	let b = mix(a, rb_lin(RB_SECOND), rb_ss(1.0, 2.1, u));
	return mix(b, rb_lin(RB_LIGHT), rb_ss(2.25, 3.1, u));
}

// A dot of the box, in the measure of the ribbon: x along it, y across.
fn rb_frame(at: vec2f) -> vec2f {
	let c = cos(RB_TURN);
	let s = sin(RB_TURN);
	let p = vec2f(c * at.x - s * at.y, s * at.x + c * at.y);
	let r = 1.0 / RB_BOW;
	let q = p - vec2f(0.0, r);
	let a = atan2(q.x * sign(r), -q.y * sign(r));
	return vec2f(a * abs(r), (abs(r) - length(q)) * sign(r));
}
// The strip cut across at t: the height and the depth of its point s (-1 to 1).
fn rb_cut(s: f32, t: f32) -> vec2f {
	let th = RB_LIE + t + 0.35 * sin(t * 1.9);
	let h = RB_BEND * (s * s - 0.33) + RB_FOLD * sin(RB_BANDS * s + RB_ROLL * t);
	let a = cos(th);
	let b = sin(th);
	return vec2f(s * a - h * b, s * b + h * a);
}
// The light comes from the top left of the box, whatever way the ribbon runs. x: sheen, y: how lit.
// Where the light stands, (-0.45, 0.75, 0.62) at length 1. It has to stand outside: naga 30 fails on it as a `let` in here.
const RB_SUN = vec3f(-0.4197367, 0.6995611, 0.5783039);
fn rb_light(n: vec3f, tang: vec3f) -> vec2f {
	let ca = cos(RB_TURN);
	let sa = sin(RB_TURN);
	let l = vec3f(ca * RB_SUN.x - sa * RB_SUN.y, sa * RB_SUN.x + ca * RB_SUN.y, RB_SUN.z);
	let h = normalize(l + vec3f(0.0, 0.0, 1.0));
	let dif = pow(clamp(dot(n, l) * 0.62 + 0.38, 0.0, 1.0), 1.7);
	let th = dot(tang, h);
	let an = pow(sqrt(max(0.0, 1.0 - th * th)), 18.0) * pow(clamp(dot(n, h), 0.0, 1.0), 14.0);
	let rim = pow(1.0 - clamp(n.z, 0.0, 1.0), 3.2) * clamp(dot(n, l) * 0.8 + 0.45, 0.0, 1.0);
	return vec2f(an * 0.9 + rim, dif);
}
// How much of the strand over this dot is there while the ribbon grows. Each is a thread at first and gets its width in its own
// turn, some here and some there, and with all of them the ribbon is whole.
const RB_STRANDS = 24.0;
fn rb_there(u: f32, t: f32, per: f32) -> f32 {
	let lacks = rb[1].w;
	if lacks <= 0.0 { return 1.0; }
	let x = u + 0.018 * (rb_n2(vec2f(u * 11.0, t * 0.7 + 3.0)) - 0.5);
	let f = x * RB_STRANDS;
	let id = floor(f);
	let turn = fract(id * 0.61803 + 0.37 + RB_SEED * 0.13);
	let wide = clamp((1.0 - lacks) * 1.2 - turn, 0.0, 0.2) / 0.2;
	let edge = 0.10 + per * RB_STRANDS;
	let hair = 0.30 * (rb_n2(vec2f(u * 160.0, t * 1.6)) - 0.5) * (1.0 - wide);
	return 1.0 - rb_ss(wide - edge * (1.0 - wide), wide + edge * (1.0 - wide) + 1e-3, abs(fract(f) - 0.5) * 2.0 + hair);
}
// Hairs along it: they go before they are finer than a dot.
fn rb_fine(s: f32, t: f32, per: f32) -> f32 {
	var v = 0.0;
	var f = 26.0;
	var a = 0.5;
	for (var i = 0; i < 4; i++) {
		let n = f32(i);
		v += (rb_n2(vec2f(s * f + n * 9.1, t * (1.1 + n * 0.55))) - 0.5) * a * rb_ss(0.9, 0.25, f * per);
		f *= 2.35;
		a *= 0.82;
	}
	return v;
}
// A pull of a hand: hairs begin unevenly, and near the end one after the other has no more paint.
fn rb_pull(s: f32, t: f32, per: f32) -> f32 {
	let r = (t - RB_FROM) / (rb[1].z - RB_FROM);
	if r < -0.05 || r > 1.12 { return 0.0; }
	let tuft = rb_n2(vec2f(s * 6.0 + 9.0, t * 0.35));
	let hair = mix(0.5, rb_n2(vec2f(s * 30.0 + 3.0, t * 0.8)), rb_ss(1.0, 0.3, 30.0 * per));
	let thin = mix(0.5, rb_n2(vec2f(s * 84.0 + 5.0, t * 1.5)), rb_ss(1.0, 0.3, 84.0 * per));
	let begins = rb_ss(-0.01, 0.07, r - 0.10 * tuft - 0.07 * hair - 0.035 * thin - 0.03 * s * s);
	let left = 1.0 - rb_ss(RB_DRY, 1.02, r + 0.10 * (tuft - 0.5));
	let gap = rb_ss(-0.16, 0.16, left * 0.92 - (tuft * 0.42 + hair * 0.36 + thin * 0.22) * 0.86 + rb_ss(0.6, 1.0, left) * 0.9);
	return begins * gap * (1.0 - rb_ss(0.98, 1.08, r));
}
// Where the bent sheet passes over this dot, up to five times, the farthest first. What is over it is taken already: the colour is
// as much as there is of it.
fn rb_sheet(q: vec2f, px: f32) -> vec3f {
	let t = q.x;
	let y = q.y;
	let e = 0.012;
	var hs: array<RbHit, 5>;
	var c = 0;
	var s0 = -1.0;
	var f0 = rb_cut(s0, t).x - y;
	for (var i = 1; i <= 44; i++) {
		let s1 = -1.0 + 2.0 * f32(i) / 44.0;
		let f1 = rb_cut(s1, t).x - y;
		if f0 * f1 <= 0.0 && c < 5 {
			var a = s0;
			var b = s1;
			var fa = f0;
			var fb = f1;
			for (var k = 0; k < 3; k++) {
				let m = clamp((a * fb - b * fa) / (fb - fa + 1e-9 * sign(fb - fa + 1e-12)), min(a, b), max(a, b));
				let fm = rb_cut(m, t).x - y;
				if fa * fm <= 0.0 { b = m; fb = fm; } else { a = m; fa = fm; }
			}
			let s = select(b, a, abs(fa) < abs(fb));
			let ds = (rb_cut(s + e, t) - rb_cut(s - e, t)) / (2.0 * e);
			let dt = (rb_cut(s, t + e) - rb_cut(s, t - e)) / (2.0 * e);
			hs[c] = RbHit(s, rb_cut(s, t).y, ds.x, normalize(vec3f(dt.x * ds.y - dt.y * ds.x, -ds.y, ds.x)));
			c++;
		}
		s0 = s1;
		f0 = f1;
	}
	for (var i = 0; i < c; i++) {
		for (var j = i + 1; j < c; j++) {
			if hs[j].z < hs[i].z { let x = hs[i]; hs[i] = hs[j]; hs[j] = x; }
		}
	}
	var col = vec3f(0.0);
	let deep_c = rb_lin(RB_DEEP);
	let body_c = rb_lin(RB_BODY);
	let light_c = rb_lin(RB_LIGHT);
	for (var i = 0; i < c; i++) {
		let h = hs[i];
		let back = step(h.n.z, 0.0);
		let n = select(h.n, -h.n, back > 0.5);
		let per = px / max(abs(h.dy), 0.02);
		let dt = (rb_cut(h.s, t + e) - rb_cut(h.s, t - e)) / (2.0 * e);
		let lit = rb_light(n, normalize(vec3f(1.0, dt)));
		let sheen = lit.x;
		let dif = lit.y;
		let u = h.s * 0.5 + 0.5;
		var over = 1.0;
		if i < c - 1 { over = mix(0.34, 1.0, rb_ss(0.0, 1.1, hs[i + 1].z - h.z)); }
		let fi = rb_fine(h.s, t, per);
		let pull = rb_pull(h.s, t, per) * rb_there(u, t, per);
		let ed = RB_FEATHER;
		let a1 = rb_ss(0.0, 1.0, rb_ss(0.0, ed, u + (rb_n2(vec2f(h.s * 9.0, t * 0.8)) - 0.5) * ed * 0.5 + fi * ed * 0.16)) * rb_ss(0.0, 0.012 + per, 1.0 - u);
		let p = rb_paint_at(u * 0.92 + 0.17 * sin(t * 1.5) + fi * 0.05 + back * 0.14);
		let dim = mix(deep_c * 1.25, body_c, 0.45);
		var q3 = mix(dim, p, rb_ss(0.10, 0.62, dif)) * (0.05 + 1.34 * dif) * (1.0 + fi * RB_HAIRS * 2.2);
		q3 += mix(p, light_c, 0.62) * sheen * (1.0 + fi * 1.2);
		col = mix(col, q3 * over, a1 * mix(0.93, 1.0, dif) * pull);
	}
	return col;
}

fn paint_main(pr: Prim, p: vec2f, fp: vec2f) -> vec4f {
	for (var i = 0; i < 4; i++) { rb[i] = data[pr.paint + 1u + u32(i)]; }
	let css = rb[0].xy;
	let size = css * rb[0].z;
	let px0 = (p - data[pr.paint].zw) * rb[0].z; // device px from the top left of the box, a dot's middle at .5
	let least = min(css.x, css.y);
	let ww = pow(css.x / css.y, 0.72);
	let grown = rb_ss(28.0, 120.0, least);
	let zoom = mix(0.74, 1.0, grown) * rb[3].y;
	let focus = vec2f(rb[1].x * ww, rb[1].y) * mix(0.35, 1.0, grown);
	let n = i32(rb[0].w);
	var sum = vec3f(0.0);
	for (var i = 0; i < n; i++) {
		for (var j = 0; j < n; j++) {
			let at = px0 - 0.5 + (vec2f(f32(i), f32(j)) + 0.5) / f32(n);
			let q = rb_frame(vec2f((at.x / size.x - 0.5) * 2.0 * ww, -(at.y / size.y - 0.5) * 2.0) * zoom - focus);
			let v = rb_sheet(q, 2.0 * zoom / size.y);
			sum += v / (1.0 + max(vec3f(0.0), v - 0.82) * 0.9);
		}
	}
	var v = pow(clamp(sum / f32(n * n), vec3f(0.0), vec3f(1.0)), vec3f(1.0 / 2.2));
	// where words stand it goes, evenly for the eye
	let f = px0 / size;
	let calm = rb[2];
	var m = rb_ss(calm.x, calm.y, f.y);
	if calm.w > 0.5 { m = 1.0 - rb_ss(calm.x, calm.y, f.x); }
	v *= 1.0 - m * (1.0 - calm.z);
	// and it ends before its place does, so that nothing of it is cut
	let far = min(px0, size - px0) / rb[0].z;
	v *= rb_ss(1.0, min(0.34 * css.y, 56.0), far.y) * rb_ss(1.0, min(0.12 * css.x, 56.0), far.x);
	let lum = dot(v, vec3f(0.3, 0.6, 0.1));
	let speck = rb_h2(px0 + RB_SEED * 31.0) + rb_h2(px0 * 1.31 + 7.0) - 1.0;
	let most = max(v.x, max(v.y, v.z));
	v += speck * rb[3].x * (0.35 + rb_ss(0.02, 0.5, lum)) * mix(0.45, 1.0, rb_ss(40.0, 200.0, least)) * rb_ss(0.0, 0.006, most);
	v = clamp(v, vec3f(0.0), vec3f(1.0));
	// As much of it is there as it is light: its dark end is what it lies on.
	return vec4f(v, max(v.x, max(v.y, v.z)));
}
