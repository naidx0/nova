// The ribbon of Nova: many strands that lie loose at the left, come together before the middle and go on as one warm band. It is the
// same one everywhere, only its place is another one. It follows prim.wgsl, as every registered paint does, and uses from it only
// `Prim` and `data`. All names begin with rb_, so that nothing in the kit is hidden. It knows no ground: where it is dark it is not
// there, and what it lies on is seen.
//
// Its record, rows after the header row (data[pr.paint], whose .zw is the top left of the box), all lengths in logical px:
//  0 width, height;  z: device px in one logical px;  w: samples along each edge of a dot (3, while it moves 2)
//  1 where it begins and ends from the left;  where it begins from above, and how high it is
//  2 where words stand: from, to, how much is left there;  w: how much of the ribbon is still missing (0 whole, 1 threads)
//  3 grain;  y: 1 when it leaves at the right edge, 0 when it ends before it;  0, 0

// Nothing here reaches into an array by a number that it works out. A card keeps such arrays in memory, with room for every thread
// that it can run at once, and never gives it back: the 960 bytes that were here once took 35 MB on a GeForce RTX 2060 Super.
var<private> rb0: vec4f;
var<private> rb1: vec4f;
var<private> rb2: vec4f;
var<private> rb3: vec4f;

const RB_SEED = 5.0;
const RB_STRANDS = 14.0;
// Its way from the beginning to the end, in seven steps: how far down, half its width, how far it is turned (radians), its folds.
const RB_WAY0 = vec4f(0.56, 0.240, 0.00, 0.10);
const RB_WAY1 = vec4f(0.57, 0.225, 0.05, 0.20);
const RB_WAY2 = vec4f(0.56, 0.190, 0.45, 0.45);
const RB_WAY3 = vec4f(0.44, 0.160, 1.60, 0.90);
const RB_WAY4 = vec4f(0.30, 0.170, 2.55, 0.95);
const RB_WAY5 = vec4f(0.50, 0.200, 2.75, 0.90);
const RB_WAY6 = vec4f(0.80, 0.230, 2.85, 0.85);
// Between these two steps the strands come together.
const RB_GATHERS = vec2f(0.10, 0.50);
const RB_FEATHER = 0.30;
// its four paints, straight sRGB: 4d1160, d8702a, ffb26c, ffeeda
const RB_DEEP = vec3f(0.3019608, 0.0666667, 0.3764706);
const RB_BODY = vec3f(0.8470588, 0.4392157, 0.1647059);
const RB_SECOND = vec3f(1.0, 0.6980392, 0.4235294);
const RB_LIGHT = vec3f(1.0, 0.9333333, 0.8549020);

// Nearer than any part of it: nothing is left there.
const RB_GONE = 1e30;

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

// Its way at t, 0 where it begins and 1 where it ends, without a bend that one sees. Its first two lengths are px then.
fn rb_way(t: f32) -> vec4f {
	let x = clamp(t, 0.0, 1.0) * 6.0;
	let i = min(i32(floor(x)), 5);
	let f = x - f32(i);
	// The step before, the two that t is between, and the one after. Beyond both ends it goes straight on.
	var a = 2.0 * RB_WAY0 - RB_WAY1;
	var b = RB_WAY0;
	var c = RB_WAY1;
	var d = RB_WAY2;
	switch i {
		case 1: { a = RB_WAY0; b = RB_WAY1; c = RB_WAY2; d = RB_WAY3; }
		case 2: { a = RB_WAY1; b = RB_WAY2; c = RB_WAY3; d = RB_WAY4; }
		case 3: { a = RB_WAY2; b = RB_WAY3; c = RB_WAY4; d = RB_WAY5; }
		case 4: { a = RB_WAY3; b = RB_WAY4; c = RB_WAY5; d = RB_WAY6; }
		case 5: { a = RB_WAY4; b = RB_WAY5; c = RB_WAY6; d = 2.0 * RB_WAY6 - RB_WAY5; }
		default: {}
	}
	let g = 1.0 - f;
	let w = (g * g * g * a + (3.0 * f * f * f - 6.0 * f * f + 4.0) * b + (3.0 * g * g * g - 6.0 * g * g + 4.0) * c + f * f * f * d) / 6.0;
	return vec4f(rb1.z + w.x * rb1.w, w.y * rb1.w, w.zw);
}
// The sheet cut across there: how far down and how near its point s (-1 to 1) is, in px.
fn rb_cut(s: f32, t: f32, way: vec4f) -> vec2f {
	let h = way.w * (0.5 * (s * s - 0.33) + 0.16 * sin(4.0 * s + 1.2 + t * 5.0));
	let a = cos(way.z);
	let b = sin(way.z);
	return vec2f(way.x + way.y * (s * a - h * b), way.y * (s * b + h * a));
}
// The light comes from the top left. x: sheen, y: how lit. (-0.45, 0.75, 0.62) at length 1. It has to stand outside: naga 30 fails
// on it as a `let` in here.
const RB_SUN = vec3f(-0.4197367, 0.6995611, 0.5783039);
fn rb_light(n: vec3f, along: vec3f) -> vec2f {
	let h = normalize(RB_SUN + vec3f(0.0, 0.0, 1.0));
	let dif = pow(clamp(dot(n, RB_SUN) * 0.62 + 0.38, 0.0, 1.0), 1.7);
	let th = dot(along, h);
	let an = pow(sqrt(max(0.0, 1.0 - th * th)), 18.0) * pow(clamp(dot(n, h), 0.0, 1.0), 14.0);
	let rim = pow(1.0 - clamp(n.z, 0.0, 1.0), 3.2) * clamp(dot(n, RB_SUN) * 0.8 + 0.45, 0.0, 1.0);
	return vec2f(an * 0.9 + rim, dif);
}
fn rb_least(four: vec4f, one: f32) -> f32 { return min(min(min(four.x, four.y), min(four.z, four.w)), one); }
// Hairs along it: they go before they are finer than a dot.
fn rb_fine(s: f32, l: f32, per: f32) -> f32 {
	var v = 0.0;
	var f = 26.0;
	var a = 0.5;
	for (var i = 0; i < 4; i++) {
		let n = f32(i);
		v += (rb_n2(vec2f(s * f + n * 9.1, l * (1.1 + n * 0.55))) - 0.5) * a * rb_ss(0.9, 0.25, f * per);
		f *= 2.35;
		a *= 0.82;
	}
	return v;
}
// Where the bent sheet passes over this dot, up to five times, the farthest first. What is over it is taken already: the colour is
// as much as there is of it. `px` is one dot of the screen.
fn rb_sheet(p: vec2f, px: f32) -> vec3f {
	let long = rb1.y - rb1.x;
	let t = (p.x - rb1.x) / long;
	if t < 0.0 || t > 1.0 { return vec3f(0.0); }
	let way = rb_way(t);
	if abs(p.y - way.x) > way.y * 1.6 { return vec3f(0.0); }
	let e = 0.004;
	let before = rb_way(t - e);
	let after = rb_way(t + e);
	// along it, in the measure of its height
	let l = (p.x - rb1.x) / (rb1.w * 1.75);
	// Of each such place where on the sheet it is, and how near: four of them in the parts of one value, and the fifth.
	var at4 = vec4f(0.0);
	var at5 = 0.0;
	var near4 = vec4f(RB_GONE);
	var near5 = RB_GONE;
	var c = 0;
	var s0 = -1.0;
	var f0 = rb_cut(s0, t, way).x - p.y;
	for (var i = 1; i <= 36; i++) {
		let s1 = -1.0 + 2.0 * f32(i) / 36.0;
		let f1 = rb_cut(s1, t, way).x - p.y;
		if f0 * f1 <= 0.0 && c < 5 {
			var a = s0;
			var b = s1;
			var fa = f0;
			var fb = f1;
			for (var k = 0; k < 3; k++) {
				let m = clamp((a * fb - b * fa) / (fb - fa + 1e-9 * sign(fb - fa + 1e-12)), min(a, b), max(a, b));
				let fm = rb_cut(m, t, way).x - p.y;
				if fa * fm <= 0.0 { b = m; fb = fm; } else { a = m; fa = fm; }
			}
			let s = select(b, a, abs(fa) < abs(fb));
			let near = rb_cut(s, t, way).y;
			let here = vec4i(c) == vec4i(0, 1, 2, 3);
			at4 = select(at4, vec4f(s), here);
			near4 = select(near4, vec4f(near), here);
			if c == 4 { at5 = s; near5 = near; }
			c++;
		}
		s0 = s1;
		f0 = f1;
	}
	var col = vec3f(0.0);
	let dim = mix(rb_lin(RB_DEEP) * 1.25, rb_lin(RB_BODY), 0.45);
	let light = rb_lin(RB_LIGHT);
	let near = rb_ss(RB_GATHERS.x, RB_GATHERS.y, t);
	for (var i = 0; i < c; i++) {
		// The farthest of those that are left.
		let z = rb_least(near4, near5);
		var s = at5;
		if near4.x == z { s = at4.x; near4.x = RB_GONE; }
		else if near4.y == z { s = at4.y; near4.y = RB_GONE; }
		else if near4.z == z { s = at4.z; near4.z = RB_GONE; }
		else if near4.w == z { s = at4.w; near4.w = RB_GONE; }
		else { near5 = RB_GONE; }
		let ds = (rb_cut(s + 0.012, t, way) - rb_cut(s - 0.012, t, way)) / 0.024;
		let dx = (rb_cut(s, t + e, after) - rb_cut(s, t - e, before)) / (2.0 * e * long);
		let turned = normalize(vec3f(ds.y * dx.x - ds.x * dx.y, ds.y, ds.x));
		let back = rb_ss(0.34, -0.34, turned.z);
		let n = normalize(select(turned, -turned, turned.z < 0.0) + vec3f(0.0, 0.0, 0.06));
		let u = s * 0.5 + 0.5;
		let per = px / max(abs(ds.x), 0.02 * way.y);
		let lit = rb_light(n, normalize(vec3f(1.0, -dx.x, dx.y)));
		let sheen = lit.x * rb_ss(0.14, 0.04, per);
		let dif = lit.y;
		let fi = rb_fine(s, l, per);
		// Each strand begins at its own place, comes to the others in its own turn, and while the ribbon grows it gets its width in
		// its own turn, too.
		let at = u * RB_STRANDS;
		let id = clamp(floor(at), 0.0, RB_STRANDS - 1.0);
		let turn = fract(id * 0.61803 + 0.37);
		let has = clamp((1.0 - rb2.w) * 1.08 - fract(turn + 0.284), 0.0, 0.08) / 0.08;
		let g = clamp(near * 1.35 - turn * 0.35, 0.0, 1.0) * has;
		let edge = RB_STRANDS * per * 0.8;
		let hair = 0.24 * (rb_n2(vec2f(u * RB_STRANDS * 7.0, l * 2.4)) - 0.5) * (1.0 - g) * rb_ss(0.1, 0.5, g);
		let wide = max(mix(0.10, 1.02, pow(g, 1.7)), edge * 0.55);
		var is = 1.0;
		if g < 0.995 { is = 1.0 - rb_ss(wide - edge * 0.5, wide + edge * 0.5, abs(fract(at) - 0.5) * 2.0 + hair); }
		let begins = fract(id * 0.41421 + 0.2) * 0.10;
		is *= rb_ss(begins, begins + 0.16, t) * mix(0.6, 1.0, has);
		let soft = RB_FEATHER * near;
		is *= rb_ss(0.0, 1.0, rb_ss(0.0, max(soft, 0.004), u + (rb_n2(vec2f(s * 9.0, l * 0.8)) - 0.5) * 0.47 * soft + fi * 0.05 * near));
		// Where it turns away one dot is much of its width. It goes there, or single dots of its light would stand beside it.
		is *= rb_ss(0.0, 0.012 + per, 1.0 - u) * rb_ss(0.5, 0.1, per);
		var over = 1.0;
		if i < c - 1 { over = mix(0.34, 1.0, rb_ss(0.0, 1.1, (rb_least(near4, near5) - z) / way.y)); }
		let warm = rb_paint_at(u * 0.92 + 0.17 * sin(l * 1.5) + fi * 0.05 + back * 0.14);
		// In half light blue goes first and red last, so cream turns to ember and never to grey.
		let shade = pow(vec3f(1.36 * max(0.0, dif - 0.045)), vec3f(0.84, 1.14, 1.72));
		let shine = pow(vec3f(sheen), vec3f(0.86, 1.14, 1.6));
		let band = mix(dim, warm, rb_ss(0.10, 0.62, dif)) * shade * (1.0 + fi * 0.5) + mix(warm, light, 0.62) * shine * (1.0 + fi * 1.2);
		let strand = rb_paint_at(0.24 + 0.7 * fract(id * 0.7548 + 0.1)) * mix(0.75, 0.16 + 1.05 * dif, g) * (1.0 + fi * 0.5);
		col = mix(col, mix(strand, band, rb_ss(0.30, 0.95, g)) * over, is);
	}
	return col;
}

fn paint_main(pr: Prim, p: vec2f, fp: vec2f) -> vec4f {
	rb0 = data[pr.paint + 1u];
	rb1 = data[pr.paint + 2u];
	rb2 = data[pr.paint + 3u];
	rb3 = data[pr.paint + 4u];
	let css = rb0.xy;
	let size = css * rb0.z;
	let px0 = (p - data[pr.paint].zw) * rb0.z; // device px from the top left of the box, a dot's middle at .5
	let n = i32(rb0.w);
	var sum = vec3f(0.0);
	for (var i = 0; i < n; i++) {
		for (var j = 0; j < n; j++) {
			let at = px0 - 0.5 + (vec2f(f32(i), f32(j)) + 0.5) / f32(n);
			let v = rb_sheet(at / rb0.z, 1.0 / rb0.z);
			sum += v / (1.0 + max(vec3f(0.0), v - 0.82) * 0.9);
		}
	}
	var v = pow(clamp(sum / f32(n * n), vec3f(0.0), vec3f(1.0)), vec3f(1.0 / 2.2));
	// Where words stand it goes, and it ends before its place does, so that nothing of it is cut. Or it leaves where the page ends.
	let f = px0 / size;
	let far = min(px0, size - px0) / rb0.z;
	var left = 1.0 - rb_ss(rb2.x, rb2.y, f.y) * (1.0 - rb2.z);
	left *= rb_ss(0.0, min(0.10 * css.y, 16.0), far.y);
	if rb3.y < 0.5 { left *= rb_ss(1.0, 0.24 * css.x, css.x - px0.x / rb0.z); }
	// As in half light, blue goes first.
	v *= pow(vec3f(left), vec3f(0.85, 1.1, 1.5));
	let lum = dot(v, vec3f(0.3, 0.6, 0.1));
	let speck = rb_h2(px0 + RB_SEED * 31.0) + rb_h2(px0 * 1.31 + 7.0) - 1.0;
	let most = max(v.x, max(v.y, v.z));
	v += speck * rb3.x * (0.35 + rb_ss(0.02, 0.5, lum)) * mix(0.45, 1.0, rb_ss(40.0, 200.0, min(css.x, css.y))) * rb_ss(0.0, 0.006, most);
	v = clamp(v, vec3f(0.0), vec3f(1.0));
	// As much of it is there as it is light: its dark end is what it lies on. But a deep orange has little blue, and may not take away
	// that of its ground: no ground of ours is lighter than a quarter.
	return vec4f(v, min(max(v.x, max(v.y, v.z)), 4.0 * min(v.x, min(v.y, v.z))));
}
