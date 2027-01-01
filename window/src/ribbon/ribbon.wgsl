// The ribbons of Nova: one paint for all four hands. It follows prim.wgsl, as every registered paint does, and uses from it
// only `Prim` and `data`. All names begin with rb_, so that nothing in the kit is hidden.
//
// Its record, rows after the header row (data[pr.paint], whose .zw is the top left of the box):
//  0 size: width, height in logical px;  z: device px in one logical px;  w: the hand, 0 silk 1 stroke 2 lines 3 light
//  1 turn (radians), bow, width, seed
//  2 lie (radians), twist, sway, samples along each edge of a dot (3, while it moves 2)
//  3 bend, fold, bands, phase
//  4 roll, feather, hairs, light
//  5 how many lines, how wide a line is in logical px, grain, how much of the ribbon is still missing (0 whole, 1 threads)
//  6 from, to, dry, 0
//  7 focus x, focus y, 0, 0
//  8 where words stand: from, to, how much is left there, side (0 down the height, 1 along the width)
//  9 to 13 the ground, then the four paints: deep, body, second, light (straight sRGB, .w is not read)

var<private> rb: array<vec4f, 14>;

struct RbHit { s: f32, z: f32, dy: f32, n: vec3f };

// smoothstep, which may also fall: the built-in one is not defined for that
fn rb_ss(a: f32, b: f32, x: f32) -> f32 {
	let t = clamp((x - a) / (b - a), 0.0, 1.0);
	return t * t * (3.0 - 2.0 * t);
}
fn rb_h1(n: f32) -> f32 { return fract(sin(n * 127.1 + rb[1].w * 3.17) * 43758.5453); }
fn rb_h2(at: vec2f) -> f32 {
	var p = fract(at * vec2f(0.1031, 0.1030));
	p += dot(p, p.yx + 33.33);
	return fract((p.x + p.y) * p.x * 13.7 + p.y * 7.3);
}
fn rb_n2(p: vec2f) -> f32 {
	var i = floor(p);
	var f = p - i;
	f = f * f * (3.0 - 2.0 * f);
	i += rb[1].w * 17.0;
	return mix(mix(rb_h2(i), rb_h2(i + vec2f(1.0, 0.0)), f.x),
		mix(rb_h2(i + vec2f(0.0, 1.0)), rb_h2(i + vec2f(1.0, 1.0)), f.x), f.y);
}
fn rb_lin(row: i32) -> vec3f { return pow(rb[row].xyz, vec3f(2.2)); }
fn rb_paint_at(at: f32) -> vec3f {
	let u = clamp(at, 0.0, 1.0) * 3.0;
	let a = mix(rb_lin(10), rb_lin(11), rb_ss(0.0, 1.0, u));
	let b = mix(a, rb_lin(12), rb_ss(1.0, 2.1, u));
	return mix(b, rb_lin(13), rb_ss(2.25, 3.1, u));
}

// A dot of the box, in the measure of the ribbon: x along it, y across.
fn rb_frame(at: vec2f) -> vec2f {
	let c = cos(rb[1].x);
	let s = sin(rb[1].x);
	let p = vec2f(c * at.x - s * at.y, s * at.x + c * at.y);
	let k = rb[1].y;
	if abs(k) < 0.02 { return p; }
	let r = 1.0 / k;
	let q = p - vec2f(0.0, r);
	let a = atan2(q.x * sign(r), -q.y * sign(r));
	return vec2f(a * abs(r), (abs(r) - length(q)) * sign(r));
}
// The strip cut across at t: the height and the depth of its point s (-1 to 1).
fn rb_cut(s: f32, t: f32) -> vec2f {
	let th = rb[2].x + rb[2].y * t + rb[2].z * sin(t * 1.9);
	let h = rb[3].x * (s * s - 0.33) + rb[3].y * sin(rb[3].z * s + rb[3].w + rb[4].x * t);
	let a = cos(th);
	let b = sin(th);
	return rb[1].z * vec2f(s * a - h * b, s * b + h * a);
}
// The light comes from the top left of the box, whatever way the ribbon runs. x: sheen, y: how lit.
// Where the light stands, (-0.45, 0.75, 0.62) at length 1. It has to stand outside: naga 30 fails on it as a `let` in here.
const RB_SUN = vec3f(-0.4197367, 0.6995611, 0.5783039);
fn rb_light(n: vec3f, tang: vec3f) -> vec2f {
	let ca = cos(rb[1].x);
	let sa = sin(rb[1].x);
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
	let lacks = rb[5].w;
	if lacks <= 0.0 { return 1.0; }
	let x = u + 0.018 * (rb_n2(vec2f(u * 11.0, t * 0.7 + 3.0)) - 0.5);
	let f = x * RB_STRANDS;
	let id = floor(f);
	let turn = fract(id * 0.61803 + 0.37 + rb[1].w * 0.13);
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
	let r = (t - rb[6].x) / (rb[6].y - rb[6].x);
	if r < -0.05 || r > 1.12 { return 0.0; }
	let tuft = rb_n2(vec2f(s * 6.0 + 9.0, t * 0.35));
	let hair = mix(0.5, rb_n2(vec2f(s * 30.0 + 3.0, t * 0.8)), rb_ss(1.0, 0.3, 30.0 * per));
	let thin = mix(0.5, rb_n2(vec2f(s * 84.0 + 5.0, t * 1.5)), rb_ss(1.0, 0.3, 84.0 * per));
	let begins = rb_ss(-0.01, 0.07, r - 0.10 * tuft - 0.07 * hair - 0.035 * thin - 0.03 * s * s);
	let left = 1.0 - rb_ss(rb[6].z, 1.02, r + 0.10 * (tuft - 0.5));
	let gap = rb_ss(-0.16, 0.16, left * 0.92 - (tuft * 0.42 + hair * 0.36 + thin * 0.22) * 0.86 + rb_ss(0.6, 1.0, left) * 0.9);
	return begins * gap * (1.0 - rb_ss(0.98, 1.08, r));
}
// The same for one line of many: each has a beginning and an end of its own.
fn rb_pull_line(id: f32, t: f32) -> f32 {
	let r = (t - rb[6].x) / (rb[6].y - rb[6].x);
	let a = 0.16 * rb_h1(id + 11.0);
	let b = mix(rb[6].z, 1.04, pow(rb_h1(id + 23.0), 0.7));
	return rb_ss(a, a + 0.07, r) * (1.0 - rb_ss(b - 0.16, b, r));
}

// Silk, lines and light: where the bent sheet passes over this dot, up to five times, the farthest first.
fn rb_sheet(q: vec2f, px: f32) -> vec4f {
	let t = q.x;
	let y = q.y;
	let e = 0.012;
	let way = rb[0].w;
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
	var al = 0.0;
	let ground = rb_lin(9);
	let deep_c = rb_lin(10);
	let body_c = rb_lin(11);
	let light_c = rb_lin(13);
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
		if i < c - 1 { over = mix(0.34, 1.0, rb_ss(0.0, 1.1 * rb[1].z, hs[i + 1].z - h.z)); }
		if way > 1.5 && way < 2.5 { // lines
			let many = rb[5].x;
			let f = u * many;
			let id = floor(f);
			let step_px = max(abs(h.dy), 1e-4) / px;
			let wpx = rb[5].y * rb[0].z;
			let dp = abs(fract(f) - 0.5) / (many * 0.5) * step_px;
			var line = 1.0 - rb_ss(wpx * 0.5 - 0.35, wpx * 0.5 + 0.55, dp);
			// where they stand so close that they are one
			line = mix(line, min(1.0, (wpx + 0.2) / (step_px * 2.0 / many)), rb_ss(1.4, 0.7, step_px * 2.0 / many));
			let p = rb_paint_at(u + 0.12 * sin(t * 1.2) + 0.05 * (rb_h1(id) - 0.5));
			let deep = rb_ss(-rb[1].z, rb[1].z * 0.9, h.z);
			let ends = rb_ss(0.0, 0.10, u) * rb_ss(0.0, 0.10, 1.0 - u);
			let pull = rb_pull_line(id, t) * rb_there(u, t, per);
			let g = (0.10 + 0.95 * dif * dif + 0.6 * sheen) * mix(0.22, 1.0, deep) * (0.72 + 0.56 * rb_h1(id + 3.0)) * mix(0.5, 1.0, ends) * pull;
			let q3 = mix(mix(mix(deep_c, body_c, 0.6), p, rb_ss(0.08, 0.5, dif)), light_c, clamp(sheen * 0.5, 0.0, 0.7)) * g * 2.05 * line;
			line *= pull;
			col = col * (1.0 - line * 0.55 * deep) + q3;
			al = max(al, line);
		} else {
			let fi = rb_fine(h.s, t, per);
			let pull = rb_pull(h.s, t, per) * rb_there(u, t, per);
			if way < 0.5 { // silk
				let ed = rb[4].y;
				let a1 = rb_ss(0.0, 1.0, rb_ss(0.0, ed, u + (rb_n2(vec2f(h.s * 9.0, t * 0.8)) - 0.5) * ed * 0.5 + fi * ed * 0.16)) * rb_ss(0.0, 0.012 + per, 1.0 - u);
				let p = rb_paint_at(u * 0.92 + 0.17 * sin(t * 1.5) + fi * 0.05 + back * 0.14);
				let dim = mix(deep_c * 1.25, body_c, 0.45);
				var q3 = mix(dim, p, rb_ss(0.10, 0.62, dif)) * (0.05 + 1.34 * dif) * (1.0 + fi * rb[4].z * 2.2);
				q3 += mix(p, light_c, 0.62) * sheen * rb[4].w * (1.0 + fi * 1.2);
				q3 = q3 * over + ground * 0.35 * (1.0 - dif);
				let a = a1 * mix(0.93, 1.0, dif) * pull;
				col = mix(col, q3, a);
				al = mix(al, 1.0, a);
			} else { // light on black
				let a1 = rb_ss(0.0, 0.30, u) * rb_ss(0.0, 0.02 + per, 1.0 - u) * pull * 0.96;
				let tone = mix(vec3f(1.0), light_c * 1.05, 0.10);
				let q3 = ground * (0.72 + 0.28 * dif) + tone * (pow(dif, 3.2) * 0.15 + sheen * 0.62 * rb[4].w) * (1.0 + fi * rb[4].z * 1.5);
				col = mix(col, max(q3 * mix(1.0, over, 0.7), ground * 0.92), a1);
				al = mix(al, 1.0, a1);
			}
		}
	}
	return vec4f(col, al);
}

fn rb_height(x: f32, t: f32, k: vec3f) -> f32 {
	return 0.0120 * rb_n2(vec2f(x * 30.0 + 3.0, t * 0.8)) * k.x + 0.0060 * rb_n2(vec2f(x * 84.0 + 5.0, t * 1.5)) * k.y
		+ 0.0016 * rb_n2(vec2f(x * 210.0, t * 4.0)) * k.z + 0.060 * rb_n2(vec2f(x * 4.0 + 7.0, t * 0.5))
		+ 0.040 * rb_ss(0.80, 0.94, abs(x)) * rb_ss(1.02, 0.94, abs(x)) + 0.20 * (1.0 - x * x);
}
// A stroke of a wide brush: s across it, t along it. The paint is not mixed through, and it runs dry.
fn rb_stroke(q: vec2f, px: f32) -> vec4f {
	let t = q.x;
	let r = (t - rb[6].x) / (rb[6].y - rb[6].x);
	let w = rb[1].z;
	var s = (q.y + w * (0.030 * sin(t * 1.7) + 0.012 * sin(t * 4.1 + rb[2].x))) / w;
	s /= mix(0.86, 1.0, rb_ss(0.0, 0.22, r)) * mix(1.0, 0.93, rb_ss(0.55, 1.0, r));
	if abs(s) > 1.2 || r < -0.1 || r > 1.12 { return vec4f(0.0); }
	let per = px / w;
	let k = vec3f(rb_ss(1.0, 0.3, 30.0 * per), rb_ss(1.0, 0.3, 84.0 * per), rb_ss(1.0, 0.3, 210.0 * per));
	let tuft = rb_n2(vec2f(s * 7.0 + 9.0, t * 0.35));
	let hair = mix(0.5, rb_n2(vec2f(s * 30.0 + 3.0, t * 0.8)), k.x);
	let thin = mix(0.5, rb_n2(vec2f(s * 84.0 + 5.0, t * 1.5)), k.y);
	let dust = mix(0.5, rb_n2(vec2f(s * 210.0, t * 4.0)), k.z);
	let mixed = tuft * 0.40 + hair * 0.30 + thin * 0.20 + dust * 0.10;
	let left = 1.0 - rb_ss(rb[6].z, 1.03, r + 0.05 * (tuft - 0.5)); // 1 full, 0 dry
	let begins = rb_ss(-0.012, 0.045, r - 0.05 * s * s - 0.080 * tuft - 0.075 * hair - 0.035 * thin);
	let soft = 0.10 + 0.05 * (1.0 - left);
	let gap = rb_ss(-soft, soft, left * 0.86 + 0.02 - mixed * 0.86 + select(0.0, 1.0, left > 0.98) + rb_ss(0.75, 1.0, left) * 0.5);
	let side = 1.0 - rb_ss(0.0, 0.045 + per, abs(s) - 0.955 + 0.05 * (hair - 0.5) + 0.035 * (thin - 0.5) - 0.03 * tuft + 0.10 * (1.0 - left));
	let al = begins * gap * side * (1.0 - rb_ss(1.0, 1.07, r)) * rb_there(s * 0.5 + 0.5, t, per);
	let u = 0.46 + 0.40 * s + 0.50 * (rb_n2(vec2f(s * 2.6 + 31.0, t * 0.55)) - 0.5) + 0.24 * (tuft - 0.5) + 0.20 * (hair - 0.5) + 0.08 * (thin - 0.5) + 0.10 * sin(t * 1.3);
	let p = rb_paint_at(u);
	let e = 0.004;
	let g = (rb_height(s + e, t, k) - rb_height(s - e, t, k)) / (2.0 * e);
	let ca = cos(rb[1].x);
	let sa = sin(rb[1].x);
	let l0 = vec2f(-0.45 * ca - 0.75 * sa, -0.45 * sa + 0.75 * ca);
	let cp = cos(rb[1].y * t);
	let sp = sin(rb[1].y * t);
	let l = vec2f(cp * l0.x + sp * l0.y, -sp * l0.x + cp * l0.y);
	let bow = 0.55 * cos(r * 3.4 - 0.5); // the hand turns: the light runs along the stroke
	let n = normalize(vec3f(-bow * 0.5, -g * 1.25, 1.0));
	let ll = normalize(vec3f(l, 0.62));
	let dif = pow(clamp(dot(n, ll) * 0.75 + 0.25, 0.0, 1.0), 1.6);
	let sp2 = pow(clamp(dot(n, normalize(ll + vec3f(0.0, 0.0, 1.0))), 0.0, 1.0), 22.0);
	let fall = mix(1.18, 0.55, rb_ss(0.0, 1.05, r));
	let dim = mix(rb_lin(10) * 1.2, rb_lin(11), 0.5);
	let col = mix(dim, p, rb_ss(0.05, 0.5, dif)) * (0.07 + 1.30 * dif) * fall + mix(p, rb_lin(13), 0.55) * sp2 * 0.40 * rb[4].w * fall;
	return vec4f(col, al);
}

fn paint_main(pr: Prim, p: vec2f, fp: vec2f) -> vec4f {
	for (var i = 0; i < 14; i++) { rb[i] = data[pr.paint + 1u + u32(i)]; }
	let css = rb[0].xy;
	let size = css * rb[0].z;
	let px0 = (p - data[pr.paint].zw) * rb[0].z; // device px from the top left of the box, a dot's middle at .5
	let least = min(css.x, css.y);
	let ww = pow(css.x / css.y, 0.72);
	let grown = rb_ss(28.0, 120.0, least);
	let zoom = mix(0.74, 1.0, grown);
	let focus = vec2f(rb[7].x * ww, rb[7].y) * mix(0.35, 1.0, grown);
	let ground = rb_lin(9);
	let way = rb[0].w;
	let n = i32(rb[2].w);
	var sum = vec3f(0.0);
	for (var i = 0; i < n; i++) {
		for (var j = 0; j < n; j++) {
			let at = px0 - 0.5 + (vec2f(f32(i), f32(j)) + 0.5) / f32(n);
			let q = rb_frame(vec2f((at.x / size.x - 0.5) * 2.0 * ww, -(at.y / size.y - 0.5) * 2.0) * zoom - focus);
			let px = 2.0 * zoom / size.y;
			var v: vec3f;
			if way > 0.5 && way < 1.5 {
				let c = rb_stroke(q, px);
				v = mix(ground, c.rgb, c.a);
			} else {
				let c = rb_sheet(q, px);
				// lines carry their own light, the others cover what is under them
				if way > 1.5 && way < 2.5 { v = ground * (1.0 - 0.35 * c.a) + c.rgb; } else { v = ground * (1.0 - c.a) + c.rgb; }
			}
			sum += v / (1.0 + max(vec3f(0.0), v - 0.82) * 0.9);
		}
	}
	var v = sum / f32(n * n);
	// where words stand it sinks into the ground, evenly for the eye
	let calm = rb[8];
	if calm.z < 1.0 {
		let f = px0 / size;
		var m = rb_ss(calm.x, calm.y, f.y);
		if calm.w > 0.5 { m = 1.0 - rb_ss(calm.x, calm.y, f.x); }
		v = mix(ground, v, pow(1.0 - m * (1.0 - pow(calm.z, 1.0 / 2.2)), 2.2));
	}
	v = pow(clamp(v, vec3f(0.0), vec3f(1.0)), vec3f(1.0 / 2.2));
	let lum = dot(v, vec3f(0.3, 0.6, 0.1));
	let speck = rb_h2(px0 + rb[1].w * 31.0) + rb_h2(px0 * 1.31 + 7.0) - 1.0;
	v += speck * rb[5].z * (0.35 + rb_ss(0.02, 0.5, lum)) * mix(0.45, 1.0, rb_ss(40.0, 200.0, least));
	return vec4f(clamp(v, vec3f(0.0), vec3f(1.0)), 1.0);
}
