//! Nova: where a small program draws in place of the whole one, nobody sees it.

use std::{
	borrow::Cow,
	cell::RefCell,
	f32::consts::{FRAC_PI_2, FRAC_PI_4},
	sync::Arc,
};

use parking_lot::Mutex;
use stencil_color::{Rgba, Rgba8};
use stencil_math::{Affine2, Mat4};

use crate::{
	BlendMode, Dash, FillRule, Filter, GlyphEffect, GlyphFormat, GlyphImage, GlyphInstance,
	GlyphKey, GlyphSource, Gpu, Gradient, GradientGeometry, Image, Layer, LineCap, LineJoin, Mask, Paint, PaintDesc, Path, PathBuilder,
	Radii, Rect, Renderer, Scene, Sense, SenseSink, Shadow, Shape, ShapeSet, Stop, StrokeStyle, Vec2,
	register_paint, renderer::Pipe,
};

thread_local! {
	/// Each program that this thread drew with.
	static DREW: RefCell<Vec<Pipe>> = const { RefCell::new(Vec::new()) };
	/// The same of what goes over a whole part.
	static WENT_OVER: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

pub fn drew(pipe: Pipe) {
	DREW.with_borrow_mut(|all| {
		if !all.contains(&pipe) {
			all.push(pipe);
		}
	});
}

pub fn went_over(with: &'static str) {
	WENT_OVER.with_borrow_mut(|all| {
		if !all.contains(&with) {
			all.push(with);
		}
	});
}

/// [`Renderer::draws_whole`] holds for all that is drawn in this process, so one
/// of these draws at a time.
static ALONE: Mutex<()> = Mutex::new(());

/// Two of 255: what is rounded in another order.
const MAY: u8 = 2;
/// Ultra black, Night and Dusk, and what is lighter than all of them.
const GROUNDS: [[u8; 3]; 4] = [[0, 0, 0], [24, 24, 27], [58, 60, 67], [236, 236, 240]];

struct NoGlyphs;

impl GlyphSource for NoGlyphs {
	fn rasterize(&mut self, _: GlyphKey) -> Option<GlyphImage> {
		None
	}
}

/// Letters of 12 by 15 dots with soft edges, and each fourth in colors.
struct Letters;

impl GlyphSource for Letters {
	fn rasterize(&mut self, key: GlyphKey) -> Option<GlyphImage> {
		let many = key.0 % 4 == 3;
		let texel = |x: u64, y: u64| {
			let far = Vec2::new(x as f32 - 5.5, y as f32 - 7.0).length() - 5.0;
			let ink = (1.5 - (far + 0.3 * key.0 as f32 % 2.0).abs()).clamp(0.0, 1.0);
			let tint = [key.0 * 37 % 256, 255 - 9 * y, x * 21, 255];
			tint.map(|it| (it as f32 * ink) as u8)
		};
		let all = (0..15).flat_map(|y| (0..12).map(move |x| (x, y)));
		Some(GlyphImage {
			width: 12,
			height: 15,
			top: 15,
			data: all.flat_map(|(x, y)| texel(x, y).into_iter().skip(if many { 0 } else { 3 })).collect(),
			format: if many { GlyphFormat::Color } else { GlyphFormat::Mask },
			..Default::default()
		})
	}
}

/// Ten letters in a line from here on.
fn word(x: f32, y: f32) -> Vec<GlyphInstance> {
	(0..10).map(|n| GlyphInstance { key: GlyphKey(n), x: x + 16.0 * n as f32, y }).collect()
}

fn color(rgb: u32, alpha: f32) -> Rgba {
	let [_, r, g, b] = rgb.to_be_bytes();
	Rgba::from(Rgba8([r, g, b, (alpha * 255.0) as u8]))
}

fn gradient(geometry: GradientGeometry) -> Paint {
	let stops = [(0.0, 0x8b5cf6, 1.0), (0.35, 0x22d3ee, 0.55), (0.7, 0xf59e0b, 0.9), (1.0, 0x0b0b0c, 0.0)];
	let stops = stops.map(|(offset, rgb, alpha)| Stop { offset, color: color(rgb, alpha) });
	Paint::Gradient(Gradient::new(geometry, stops))
}

/// Linear, round and turning, laid over this box.
fn gradients(at: Rect) -> [Paint; 3] {
	let center = Vec2::new(at.x + at.w * 0.4, at.y + at.h * 0.6);
	[
		GradientGeometry::Linear {
			start: Vec2::new(at.x + 3.3, at.y + 1.7),
			end:   Vec2::new(at.x + at.w, at.y + at.h * 0.8),
		},
		GradientGeometry::Elliptical { center, radius: Vec2::new(at.w * 0.6, at.h * 0.5) },
		GradientGeometry::Conic { center, angle: FRAC_PI_4 },
	]
	.map(gradient)
}

fn paint() -> Paint {
	let kind = register_paint(PaintDesc {
		label:  "nova small test",
		wgsl:   Cow::Borrowed(
			"fn paint_main(pr: Prim, p: vec2f, fp: vec2f) -> vec4f {
				let at = (p - data[pr.paint].zw) / 47.0;
				return vec4f(fract(at.x), fract(at.y), 0.5, 1.0) * (0.35 + 0.6 * fract(at.x * 0.5));
			}",
		),
		encode: None,
	});
	Paint::Custom { kind, data: Arc::new([]), tile: None, offset: Vec2::ZERO }
}

/// A leaf with a hole, as signs and diagrams have them.
fn leaf(at: Vec2, size: f32) -> Path {
	let p = |x: f32, y: f32| Vec2::new(at.x + x * size, at.y + y * size);
	let mut it = PathBuilder::new();
	it.move_to(p(0.05, 0.5));
	it.cubic_to(p(0.1, 0.05), p(0.7, -0.05), p(0.97, 0.2));
	it.line_to(p(0.8, 0.93));
	it.quad_to(p(0.3, 1.05), p(0.05, 0.5));
	it.close();
	it.move_to(p(0.35, 0.4));
	it.line_to(p(0.65, 0.35));
	it.line_to(p(0.5, 0.7));
	it.close();
	it.finish().expect("a path")
}

fn shapes(at: Rect) -> ShapeSet {
	let half = at.w * 0.55;
	let shape = |x, y| Shape {
		rect:     Rect::new(at.x + x, at.y + y, half, at.h * 0.7),
		radii:    Radii::all(9.5),
		exponent: 2.0,
	};
	ShapeSet::new(vec![shape(0.0, 0.0), shape(at.w - half, at.h * 0.3)], 8.0)
}

/// Everything for which there is a small program, at places that lie on no dot.
fn scenes(ground: Rgba8) -> Vec<(&'static str, Scene)> {
	let box_of = |x: usize, y: usize| Rect::new(8.3 + 92.0 * x as f32, 7.6 + 74.0 * y as f32, 81.4, 61.7);
	let corners = [Radii::ZERO, Radii::all(7.3), Radii::all(40.0)];
	let mut all = vec![];
	let mut it = |name, draw: &dyn Fn(&mut Scene)| {
		let mut scene = Scene::new(ground);
		// Something lies under all of it.
		scene.fill(Rect::new(0.0, 120.0, 300.0, 44.0), Radii::ZERO, &Paint::Solid(color(0x3b82f6, 0.4)));
		draw(&mut scene);
		all.push((name, scene));
	};
	it("painted boxes", &|scene| {
		for (y, &radii) in corners.iter().enumerate() {
			for (x, paint) in gradients(box_of(0, y)).iter().enumerate() {
				let (at, from) = (box_of(x, y), box_of(0, y));
				let mut paint = paint.clone();
				paint.translate(at.x - from.x, 0.0);
				scene.fill(at, radii, &paint);
			}
		}
	});
	it("painted boxes in a round window", &|scene| {
		scene.push_clip(Rect::new(20.4, 17.2, 241.3, 190.9), Radii::all(31.0));
		for (x, paint) in gradients(Rect::new(8.0, 8.0, 280.0, 210.0)).iter().enumerate() {
			scene.fill(Rect::new(8.3 + 70.0 * x as f32, 8.3, 120.0, 205.0), Radii::all(12.0), paint);
		}
		scene.pop_clip();
	});
	it("painted edges", &|scene| {
		for (y, &radii) in corners.iter().enumerate() {
			for (x, paint) in gradients(box_of(0, y)).iter().enumerate() {
				let (at, from) = (box_of(x, y), box_of(0, y));
				let mut paint = paint.clone();
				paint.translate(at.x - from.x, 0.0);
				scene.ring(at, radii, [1.0, 1.0, 3.6][x], &paint);
			}
		}
	});
	it("a paint of its own", &|scene| {
		for (y, &radii) in corners.iter().enumerate() {
			scene.fill(box_of(y, y), radii, &paint());
		}
	});
	it("paths", &|scene| {
		for (x, rule) in [FillRule::NonZero, FillRule::EvenOdd].into_iter().enumerate() {
			let path = leaf(Vec2::new(11.3 + 130.0 * x as f32, 9.4), 88.0);
			scene.fill_path(&path, rule, Affine2::IDENTITY, &Paint::Solid(color(0xe5e7eb, 0.9)));
			let below = leaf(Vec2::new(11.3 + 130.0 * x as f32, 109.4), 88.0);
			scene.fill_path(&below, rule, Affine2::IDENTITY, &gradients(Rect::new(10.0, 100.0, 220.0, 90.0))[x]);
		}
	});
	it("paths in a path", &|scene| {
		scene.push_path_clip(&leaf(Vec2::new(12.2, 9.7), 200.0), FillRule::EvenOdd, Affine2::IDENTITY);
		for (n, rgb) in [0xe5e7eb, 0xf97316, 0x22c55e].into_iter().enumerate() {
			let path = leaf(Vec2::new(8.3 + 50.0 * n as f32, 12.4 + 40.0 * n as f32), 110.0);
			scene.fill_path(&path, FillRule::NonZero, Affine2::IDENTITY, &Paint::Solid(color(rgb, 0.85)));
		}
		scene.pop_clip();
	});
	it("lines", &|scene| {
		for n in 0..6 {
			let (x, y) = (14.3 + 95.0 * (n % 3) as f32, 12.7 + 100.0 * (n / 3) as f32);
			let points = [[0.0, 70.0], [18.0, 8.0], [41.0, 55.0], [70.0, 3.0], [74.0, 82.0]]
				.map(|[dx, dy]| Vec2::new(x + dx, y + dy));
			let dash = (n % 2 == 1).then(|| Dash { pattern: vec![7.0, 4.5], offset: 2.0 });
			let paint = Paint::Solid(color(0x93c5fd, 0.8));
			scene.stroke(&points, [1.0, 1.5, 6.0][n % 3], &paint, dash, n < 3);
		}
	});
	it("shadows", &|scene| {
		for n in 0..6 {
			let (soft, inset) = ([0.0, 9.0, 28.0][n % 3], n > 2);
			let at = Rect::new(24.3 + 92.0 * (n % 3) as f32, 20.6 + 110.0 * (n / 3) as f32, 61.4, 72.7);
			let shadow = Shadow {
				offset: Vec2::new(0.0, soft * 0.3),
				blur: soft,
				spread: 1.0,
				color: color(0x101014, 0.7),
				inset,
			};
			scene.fill(at, Radii::all(8.5), &Paint::Solid(color(0x3b82f6, 0.3)));
			// One of each kind is cut by a round window.
			if n == 1 {
				scene.push_clip(Rect::new(90.0, 10.0, 90.0, 90.0), Radii::all(12.0));
			}
			scene.shadow(at, Radii::all(8.5), &shadow);
			if n == 1 {
				scene.pop_clip();
			}
		}
	});
	it("words with a light over them", &|scene| {
		for (n, paint) in gradients(Rect::new(8.0, 20.0, 170.0, 150.0)).iter().enumerate() {
			scene.glyphs(&word(8.0, 40.0 + 40.0 * n as f32), paint);
		}
		scene.push_clip(Rect::new(20.4, 150.2, 131.3, 40.9), Radii::all(14.0));
		scene.glyphs(&word(12.0, 180.0), &gradients(Rect::new(8.0, 150.0, 170.0, 40.0))[0]);
		scene.pop_clip();
	});
	it("words that move", &|scene| {
		let effect = |n: usize| GlyphEffect {
			offset: Vec2::new(0.0, [0.0, 3.4, -5.1][n % 3]),
			scale: Vec2::new([1.0, 0.8, -1.0][n / 2 % 3], [1.0, 1.3][n % 2]),
			opacity: [1.0, 0.6, 0.0][n / 3 % 3],
			blur: [0.0, 0.0, 1.2, 2.5][n % 4],
		};
		// The last letters of each have no effect of their own.
		let effects: Vec<_> = (0..8).map(effect).collect();
		for n in 0..3 {
			let paint = Paint::Solid(color([0xe5e7eb, 0xf97316, 0x22c55e][n], [1.0, 0.8, 0.5][n]));
			scene.glyphs_effects(&word(8.0, 40.0 + 40.0 * n as f32), &effects[n..], &paint);
		}
	});
	it("boxes in shapes", &|scene| {
		let at = Rect::new(20.3, 14.8, 240.0, 180.0);
		let mut layer = Layer::new(at);
		layer.shape = Some(shapes(at));
		scene.push_layer(layer);
		scene.fill(at, Radii::ZERO, &Paint::Solid(color(0x16a34a, 0.8)));
		scene.fill(Rect::new(60.0, 40.0, 120.0, 90.0), Radii::all(13.0), &Paint::Solid(color(0xfafafa, 0.5)));
		scene.pop_layer();
	});
	let modes = [
		("laid over", BlendMode::Normal),
		("screen", BlendMode::Screen),
		("exclusion", BlendMode::Exclusion),
		("added", BlendMode::Plus),
		("cut out", BlendMode::DestinationOut),
		("cut to", BlendMode::DestinationIn),
		("either", BlendMode::Xor),
	];
	for (name, mode) in modes {
		it(name, &|scene| {
			for (n, mask) in [false, true, false, false].into_iter().enumerate() {
				let at = Rect::new(8.4 + 70.0 * n as f32, 14.3, 64.0, 170.0);
				let mut layer = Layer::new(at);
				layer.opacity = 0.7;
				layer.blend = mode;
				layer.clip = Some((at, Radii::all(11.0)));
				layer.mask = mask.then(|| Mask::Linear {
					start:     Vec2::ZERO,
					end:       Vec2::new(0.0, at.h),
					stops:     vec![(0.0, 1.0), (1.0, 0.1)],
					repeating: false,
				});
				layer.shape = (n == 2).then(|| shapes(at));
				if n == 3 {
					layer.filters = vec![Filter::Blur(1.5)];
				}
				scene.push_layer(layer);
				// Within shapes that flow together only one colour is drawn with a small one: Nova has no other there.
				let paint = if n == 2 { Paint::Solid(color(0x8b5cf6, 0.9)) } else { gradients(at)[n % 3].clone() };
				scene.fill(at, Radii::all(5.0), &paint);
				scene.fill(at.outset(-14.0), Radii::all(8.0), &Paint::Solid(color(0xf43f5e, 0.8)));
				scene.pop_layer();
			}
		});
	}
	it("glass in shapes", &|scene| {
		for n in 0..6 {
			scene.fill(box_of(n % 3, n / 3), Radii::all(6.0), &Paint::Solid(color(0x0ea5e9 + 7919 * n as u32, 0.8)));
		}
		let at = Rect::new(40.3, 30.8, 200.0, 150.0);
		let mut layer = Layer::new(at);
		layer.backdrop = vec![Filter::Blur(9.0), Filter::Saturate(1.4)];
		layer.shape = Some(shapes(at));
		layer.opacity = 0.9;
		scene.push_layer(layer);
		scene.fill(at, Radii::ZERO, &Paint::Solid(color(0xffffff, 0.08)));
		scene.pop_layer();
	});
	all
}

/// By how much two pictures differ at most, and where.
fn differs(one: &Image, other: &Image) -> (u8, [usize; 2]) {
	assert_eq!([one.width, one.height], [other.width, other.height]);
	let of = |n: usize| {
		let (a, b) = (one.pixels[n].0, other.pixels[n].0);
		a.iter().zip(b).map(|(a, b)| a.abs_diff(b)).max().unwrap_or(0)
	};
	let n = (0..one.pixels.len()).max_by_key(|&n| of(n)).unwrap();
	(of(n), [n % one.width as usize, n / one.width as usize])
}

/// Each of them draws here, and two of 255 are between it and the whole one at most.
#[test]
fn nova_a_small_program_draws_what_the_whole_one_draws() {
	let _alone = ALONE.lock();
	let gpu = Gpu::new().unwrap();
	if !gpu.device.info().uses_compact_pipelines() {
		return;
	}
	let mut renderer = Renderer::new(&gpu);
	let (mut wrong, mut most) = (vec![], 0);
	// What the small ones draw, and what is drawn in their place.
	let mut drew = [vec![], vec![]];
	for [r, g, b] in GROUNDS {
		let ground = Rgba8([r, g, b, 255]);
		for (name, scene) in scenes(ground) {
			for scale in [1.0_f32, 1.25, 2.0] {
				let [w, h] = [300.0, 230.0].map(|it| (it * scale) as u32);
				let mut draw = |whole| {
					renderer.draws_whole(&gpu, whole);
					let it = renderer.render_to_image(&gpu, &scene, &mut Letters, w, h, scale, ground.into());
					drew[usize::from(whole)].extend(DREW.take());
					it
				};
				let (small, whole) = (draw(false), draw(true));
				let (by, at) = differs(&small, &whole);
				most = most.max(by);
				if by > MAY {
					wrong.push(format!("{name} on {ground:?} at {scale}: {by} at {at:?}"));
				}
			}
		}
	}
	renderer.draws_whole(&gpu, false);
	let modes = [
		BlendMode::Normal,
		BlendMode::Screen,
		BlendMode::Exclusion,
		BlendMode::Plus,
		BlendMode::DestinationOut,
		BlendMode::DestinationIn,
		BlendMode::Xor,
	];
	let all = [
		Pipe::PaintedFill(None),
		Pipe::ShapeFill,
		Pipe::SolidPath,
		Pipe::PaintedPath,
		Pipe::ClippedPath,
		Pipe::SolidStroke,
		Pipe::PaintedText,
		Pipe::MovingText,
	];
	let all: Vec<_> = all.into_iter().chain(modes.map(Pipe::CompactComp)).collect();
	let [small, whole] = drew;
	let is = |it: &Pipe| all.contains(it) || matches!(it, Pipe::PaintedFill(_));
	let never: Vec<_> = all.iter().filter(|it| !small.contains(it)).collect();
	assert!(never.is_empty(), "nothing here draws with {never:?}");
	assert!(small.iter().any(|it| matches!(it, Pipe::PaintedFill(Some(_)))));
	assert!(!whole.iter().any(is), "a small one stood beside itself");
	// One for all shadows. A window has a soft one from its first picture on, and
	// that program draws the others too.
	let shadows = [Pipe::ShadowSharp, Pipe::ShadowSimple];
	assert!(shadows.iter().all(|it| whole.contains(it)));
	let more: Vec<_> = shadows.iter().filter(|it| small.contains(it)).collect();
	assert!(more.is_empty() && small.contains(&Pipe::Shadow), "{more:?} as well");
	assert!(wrong.is_empty(), "{}", wrong.join("\n"));
	println!("{most} of 255 at most");
}

/// While an agent works a light goes over its words, and the digits of its clock
/// roll. For both Windows without a card translated the largest program of all,
/// 85 pieces, and in the middle of a movement.
#[test]
fn nova_words_that_move_need_no_large_program() {
	let _alone = ALONE.lock();
	let gpu = Gpu::new().unwrap();
	if !gpu.device.info().uses_compact_pipelines() {
		return;
	}
	let mut renderer = Renderer::new(&gpu);
	let [r, g, b] = GROUNDS[1];
	let ground = Rgba8([r, g, b, 255]);
	let mut words = 0;
	for (name, scene) in scenes(ground).into_iter().filter(|it| it.0.starts_with("words")) {
		renderer.render_to_image(&gpu, &scene, &mut Letters, 300, 230, 1.0, ground.into());
		let drew = DREW.take();
		assert!(!drew.iter().any(|it| matches!(it, Pipe::Prim | Pipe::PrimPathless)), "{name}: {drew:?}");
		words += 1;
	}
	assert_eq!(words, 2);
}

/// A sign that turns is cut at its own edge, as each drawing of a page is. Where
/// nothing of it lies beyond, no dot is asked how much of it shows: for that
/// Windows without a card translated a program of 45 pieces, for one arrow.
#[test]
fn nova_a_sign_that_turns_is_cut_only_where_it_reaches_over_its_edge() {
	let _alone = ALONE.lock();
	let gpu = Gpu::new().unwrap();
	if !gpu.device.info().uses_compact_pipelines() {
		return;
	}
	let mut renderer = Renderer::new(&gpu);
	let ground = Rgba8([24, 24, 27, 255]);
	let sign = Rect::new(20.0, 20.0, 9.0, 9.0);
	let mut draw = |turned: f32, cut: Option<Rect>, filled: bool| {
		let mut it = PathBuilder::new();
		it.move_to(sign.origin() + Vec2::new(1.5, 3.0));
		it.line_to(sign.origin() + Vec2::new(4.5, 6.0));
		it.line_to(sign.origin() + Vec2::new(7.5, 3.0));
		let path = it.finish().unwrap();
		let mut scene = Scene::new(ground);
		let center = sign.center().extend(0.0);
		let mut layer = Layer::new(cut.unwrap_or(sign.outset(20.0)));
		layer.transform = Mat4::from_translation(center)
			* Mat4::from_rotation_z(turned)
			* Mat4::from_translation(-center);
		scene.push_layer(layer);
		if let Some(cut) = cut {
			scene.push_clip(cut, Radii::ZERO);
		}
		let paint = Paint::Solid(color(0xe5e7eb, 1.0));
		if filled {
			scene.fill_path(&path, FillRule::NonZero, Affine2::IDENTITY, &paint);
		} else {
			let (cap, join) = (LineCap::Round, LineJoin::Round);
			let line = StrokeStyle { width: 1.5, cap, join, ..StrokeStyle::default() };
			scene.stroke_path(&path, &line, Affine2::IDENTITY, &paint);
		}
		if cut.is_some() {
			scene.pop_clip();
		}
		scene.pop_layer();
		let it = renderer.render_to_image(&gpu, &scene, &mut NoGlyphs, 50, 50, 1.0, ground.into());
		(DREW.take(), it)
	};
	for turned in [FRAC_PI_2, 0.4] {
		for filled in [false, true] {
			let (with, free) = draw(turned, None, filled);
			assert_eq!(with, [Pipe::SolidPath]);
			let (with, whole) = draw(turned, Some(sign), filled);
			assert_eq!(with, [Pipe::SolidPath], "turned by {turned}");
			assert_eq!(differs(&whole, &free).0, 0, "turned by {turned}");
			let (with, part) = draw(turned, Some(Rect::new(20.0, 20.0, 4.5, 9.0)), filled);
			assert_eq!(with, [Pipe::ClippedPath], "turned by {turned}");
			assert!(differs(&part, &free).0 > 100, "turned by {turned}");
		}
	}
}

/// Nine boxes, one of them where it says, and what asks how bright it is behind
/// it.
fn boxes(ground: Rgba8, one: Rect, asks: Option<&SenseSink>) -> Scene {
	let mut scene = Scene::new(ground);
	for n in 0..8 {
		let it = Rect::new(20.0 + 30.0 * n as f32, 90.0, 20.0, 40.0 + n as f32);
		scene.fill(it, Radii::all(4.0), &Paint::Solid(color(0x3050ff >> n, 0.9)));
	}
	scene.fill(one, Radii::ZERO, &Paint::Solid(color(0xff8000, 1.0)));
	if let Some(sink) = asks {
		let over = Rect::new(60.0, 80.0, 120.0, 70.0);
		let mut layer = Layer::new(over);
		layer.sense = Some(Sense { id: 1, revision: 0, sink: sink.clone() });
		scene.push_layer(layer);
		scene.fill(over, Radii::ZERO, &Paint::Solid(color(0xffffff, 0.1)));
		scene.pop_layer();
	}
	scene
}

/// What changed is emptied before it is drawn anew, and a menu asks how bright
/// it is behind it. Both are a few lines of the program of all filters, and
/// Windows without a card translated all of that for them, four times over.
#[test]
fn nova_a_part_is_emptied_and_measured_without_the_program_of_all_filters() {
	let _alone = ALONE.lock();
	let gpu = Gpu::new().unwrap();
	if !gpu.device.info().uses_compact_pipelines() {
		return;
	}
	let mut renderer = Renderer::new(&gpu);
	let told = Arc::new(Mutex::new(Vec::new()));
	let sink = SenseSink::new({
		let told = Arc::clone(&told);
		move |it| told.lock().push(it.stats)
	});
	let [r, g, b] = GROUNDS[1];
	let ground = Rgba8([r, g, b, 255]);
	let mut frames = |whole| {
		renderer.draws_whole(&gpu, whole);
		[(20.0, None), (90.0, None), (90.0, Some(&sink))].map(|(at, asks)| {
			let scene = boxes(ground, Rect::new(at, 20.0, 40.0, 30.0), asks);
			let it = renderer
				.render_to_premul_rgba(&gpu, &scene, &mut NoGlyphs, [300, 230], 1.0, ground.into())
				.unwrap();
			while sink.pending() > 0 {
				std::thread::yield_now();
			}
			(WENT_OVER.take(), it)
		})
	};
	let (small, whole) = (frames(false), frames(true));
	let with = |all: &[(Vec<&'static str>, _)]| all.iter().map(|it| it.0.clone()).collect::<Vec<_>>();
	assert_eq!(with(&whole), [vec![], vec!["all filters"], vec!["all filters"]]);
	assert_eq!(with(&small), [vec![], vec!["one color"], vec!["how bright"]]);
	for n in 0..3 {
		assert!(small[n].1 == whole[n].1, "picture {n} is another one");
	}
	let told = told.lock();
	assert!(told.len() == 2 && told[0].is_some() && told[0] == told[1], "{told:?}");
}

/// A star with so many points: many lines on little room.
fn star(at: Vec2, size: f32, points: usize) -> Path {
	let mut it = PathBuilder::new();
	for n in 0..2 * points {
		let (sin, cos) = (n as f32 * std::f32::consts::PI / points as f32).sin_cos();
		let to = at + Vec2::new(cos, sin) * size * if n % 2 == 0 { 0.5 } else { 0.3 };
		if n == 0 {
			it.move_to(to);
		} else {
			it.line_to(to);
		}
	}
	it.close();
	it.finish().expect("a path")
}

/// The outlines that more than one picture draws lie on the card. That store
/// begins small and grows with them, and meanwhile every picture is the same as
/// one of a card that never saw them.
#[test]
fn nova_outlines_that_outgrow_their_store_look_the_same() {
	let _alone = ALONE.lock();
	let gpu = Gpu::new().unwrap();
	let draws = |renderer: &mut Renderer, picture: usize| {
		let mut scene = Scene::new(Rgba8([236, 236, 240, 255]));
		for n in 0..300_u32 {
			let at = Vec2::new(30.0 + (n % 20) as f32 * 30.3, 30.0 + (n / 20) as f32 * 26.7);
			let paint = Paint::Solid(color(0x3050ff >> (n % 16), 0.9));
			scene.fill_path(&star(at, 50.0 + n as f32 * 0.03, 80), FillRule::EvenOdd, Affine2::IDENTITY, &paint);
		}
		// No picture is the one before.
		let at = Rect::new(12.0 * picture as f32, 1.0, 9.0, 9.0);
		scene.fill(at, Radii::ZERO, &Paint::Solid(color(0xff8000, 1.0)));
		renderer
			.render_to_premul_rgba(&gpu, &scene, &mut NoGlyphs, [640, 440], 1.0, Rgba::WHITE)
			.unwrap()
	};
	let mut renderer = Renderer::new(&gpu);
	let mut sizes = vec![renderer.memory(0).outlines];
	if sizes[0] < 1 << 10 {
		// This card reads none of its own in a picture.
		return;
	}
	for picture in 0..8 {
		let (it, fresh) = (draws(&mut renderer, picture), draws(&mut Renderer::new(&gpu), picture));
		let most = it.iter().zip(&fresh).flat_map(|(a, b)| (0..4).map(|i| a.0[i].abs_diff(b.0[i]))).max();
		assert!(most <= Some(1), "picture {picture} is off by {most:?} of 255");
		sizes.push(renderer.memory(0).outlines);
	}
	sizes.dedup();
	assert!(sizes.len() > 2 && sizes.is_sorted(), "{sizes:?} bytes");
}

/// Glass on an opaque page lies over it as it is. Only where something comes
/// through the window it takes that part of the page out first. CSS says how
/// bright it is and how rich in colors as a matrix, and nobody knew that this
/// one leaves the page opaque: so each glass of a window was drawn twice.
#[test]
fn nova_glass_on_an_opaque_page_is_drawn_once() {
	let _alone = ALONE.lock();
	let gpu = Gpu::new().unwrap();
	let mut renderer = Renderer::new(&gpu);
	let [r, g, b] = GROUNDS[1];
	let ground = Rgba8([r, g, b, 255]);
	let times = |by: f32, alpha: f32| {
		let row = |n, by| std::array::from_fn(|i| if i == n { by } else { 0.0 });
		Filter::ColorMatrix([row(0, by), row(1, by), row(2, by), row(3, alpha)])
	};
	let mut draws = |alpha, hole| {
		let mut scene = boxes(ground, Rect::new(90.0, 20.0, 40.0, 30.0), None);
		if hole {
			// One that is shut again at once, so nobody sees it.
			let at = Rect::new(2.0, 2.0, 9.0, 9.0);
			scene.push_mask(at, BlendMode::DestinationOut, false);
			scene.fill(at, Radii::ZERO, &Paint::Solid(Rgba::BLACK));
			scene.pop_layer();
			scene.fill(at, Radii::ZERO, &Paint::Solid(ground.into()));
		}
		for x in [30.3, 160.0] {
			let at = Rect::new(x, 30.8, 110.0, 150.0);
			let mut glass = Layer::new(at);
			glass.backdrop = vec![Filter::Blur(9.0), times(1.8, 1.0), times(0.5, alpha)];
			glass.backdrop_shape = Some((at, Radii::all(12.0)));
			glass.mask = (x > 100.0).then(|| Mask::Linear {
				start:     Vec2::ZERO,
				end:       Vec2::new(0.0, at.h),
				stops:     vec![(0.0, 1.0), (1.0, 0.1)],
				repeating: false,
			});
			scene.push_layer(glass);
			scene.fill(at, Radii::all(12.0), &Paint::Solid(color(0xffffff, 0.08)));
			scene.pop_layer();
		}
		let it = renderer.render_to_image(&gpu, &scene, &mut Letters, 300, 230, 1.0, ground.into());
		(DREW.take().into_iter().filter(|it| it.lowers_alpha()).collect::<Vec<_>>(), it)
	};
	let (once, twice) = (draws(1.0, false), draws(1.0, true));
	assert!(once.0.is_empty(), "{:?} took something out of the page", once.0);
	assert!(!twice.0.is_empty());
	let (by, at) = differs(&once.1, &twice.1);
	assert!(by <= 1, "another picture, by {by} of 255 at {at:?}");
	// One that lets half of the page through takes it out first.
	assert!(!draws(0.5, false).0.is_empty());
}

/// How many pieces of 64 KB stand alone in the memory of this program: Windows
/// without a card keeps one for about each 1,100 bytes of a program that it
/// translated.
#[cfg(windows)]
fn pieces() -> usize {
	use windows::Win32::System::Memory::{
		MEM_COMMIT, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, VirtualQuery,
	};
	let (mut at, mut all) = (0_usize, stencil_hash::HashMap::<usize, usize>::default());
	let mut it = MEMORY_BASIC_INFORMATION::default();
	// SAFETY: it only asks, and writes no more than the one record.
	while unsafe { VirtualQuery(Some(at as *const _), &raw mut it, size_of_val(&it)) } != 0 {
		if it.State == MEM_COMMIT && it.Type == MEM_PRIVATE {
			*all.entry(it.AllocationBase as usize).or_default() += it.RegionSize;
		}
		at = it.BaseAddress as usize + it.RegionSize;
	}
	all.values().filter(|&&size| size == 1 << 16).count()
}

/// All that is drawn above, once. With the whole programs that was three times
/// as much. Shadows and words came to it later, and have a limit of their own.
#[cfg(windows)]
#[test]
fn nova_what_windows_translates_without_a_card_is_little() {
	let _alone = ALONE.lock();
	let gpu = Gpu::new().unwrap();
	let info = gpu.device.info();
	if info.api != crate::gpu::Api::Direct3D11 || info.kind != crate::gpu::AdapterKind::Cpu {
		return;
	}
	let mut renderer = Renderer::new(&gpu);
	let [r, g, b] = GROUNDS[1];
	let ground = Rgba8([r, g, b, 255]);
	let later = ["shadows", "words with a light over them", "words that move"];
	let (mut before, mut takes) = (pieces() as isize, [0; 2]);
	for (name, scene) in scenes(ground) {
		renderer.render_to_image(&gpu, &scene, &mut Letters, 300, 230, 1.0, ground.into());
		let now = pieces() as isize;
		println!("{} pieces for {name}", now - before);
		takes[usize::from(later.contains(&name))] += now - before;
		before = now;
	}
	assert!(takes[0] < 500 && takes[1] < 80, "{takes:?} pieces of 64 KB");
}

/// Parts of several sizes, one after the other, as a window has them from its
/// first second on. With the program of all filters that was 80 after two of
/// them, and 160 in the end.
#[cfg(windows)]
#[test]
fn nova_what_windows_translates_for_a_part_without_a_card_is_little() {
	let _alone = ALONE.lock();
	let gpu = Gpu::new().unwrap();
	let info = gpu.device.info();
	if info.api != crate::gpu::Api::Direct3D11 || info.kind != crate::gpu::AdapterKind::Cpu {
		return;
	}
	let mut renderer = Renderer::new(&gpu);
	let sink = SenseSink::new(|_| ());
	let [r, g, b] = GROUNDS[1];
	let ground = Rgba8([r, g, b, 255]);
	let mut before = None;
	for (x, y, w, h, asks) in [
		(20.0, 20.0, 40.0, 30.0, false),
		(90.0, 20.0, 40.0, 30.0, false),
		(0.0, 10.0, 300.0, 64.0, false),
		(3.0, 5.0, 7.0, 190.0, false),
		(100.0, 20.0, 1.0, 1.0, true),
		(0.0, 0.0, 256.0, 64.0, true),
	] {
		let scene = boxes(ground, Rect::new(x, y, w, h), asks.then_some(&sink));
		renderer
			.render_to_premul_rgba(&gpu, &scene, &mut NoGlyphs, [300, 230], 1.0, ground.into())
			.unwrap();
		let before = *before.get_or_insert_with(pieces);
		println!("{} pieces after {w} by {h}", pieces() - before);
	}
	let takes = pieces() - before.unwrap();
	assert!(takes < 30, "{takes} pieces of 64 KB");
}
