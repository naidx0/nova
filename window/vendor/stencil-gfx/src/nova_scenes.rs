//! Nova: what the tests draw into a window, the same on a Mac and on Windows.

use stencil_color::{Rgba, Rgba8};

use crate::{
	Filter, Fragment, FragmentId, GlyphImage, GlyphKey, GlyphSource, Layer, Paint, Radii, Rect, Scene,
};

pub struct NoGlyphs;

impl GlyphSource for NoGlyphs {
	fn rasterize(&mut self, _: GlyphKey) -> Option<GlyphImage> {
		None
	}
}

pub const SIZE: [u32; 2] = [900, 640];

/// The next number of a row that is always the same.
pub fn next(seed: &mut u64, below: u64) -> u64 {
	*seed = seed
		.wrapping_mul(6_364_136_223_846_793_005)
		.wrapping_add(1_442_695_040_888_963_407);
	(*seed >> 33) % below
}

pub fn color(n: u64) -> Rgba {
	Rgba::from(Rgba8([(n * 73 % 256) as u8, (n * 151 % 256) as u8, (n * 199 % 256) as u8, 255]))
}

/// Squares of these colors, twelve in a row and well inside the window.
pub fn squares(colors: &[u64]) -> Scene {
	let mut scene = Scene::new(Rgba8::TRANSPARENT);
	for (i, &n) in colors.iter().enumerate() {
		let at = Rect::new((i % 12) as f32 * 70.0 + 5.0, (i / 12) as f32 * 90.0 + 5.0, 40.0, 30.0);
		scene.fill(at, Radii::ZERO, &Paint::Solid(color(n)));
	}
	scene
}

/// Those squares, a part of the window that scrolls, and glass over both while
/// `pane` says where.
pub fn crowded(
	colors: &[u64],
	list: &std::sync::Arc<Fragment>,
	scrolled: f32,
	pane: Option<f32>,
) -> Scene {
	let mut scene = squares(colors);
	let shows = Rect::new(600.0, 40.0, 240.0, 500.0);
	scene.push_clip(shows, Radii::ZERO);
	scene.fragment(Rect::new(shows.x, shows.y - scrolled, 240.0, 3000.0), list);
	scene.pop_clip();
	if let Some(x) = pane {
		let pane = Rect::new(x, 60.0, 420.0, 300.0);
		let mut glass = Layer::new(pane);
		glass.backdrop = vec![Filter::Blur(18.0), Filter::Saturate(1.5), Filter::Brightness(0.8)];
		glass.backdrop_shape = Some((pane, Radii::all(16.0)));
		glass.opacity = 0.9;
		scene.push_layer(glass);
		scene.fill(Rect::new(x + 30.0, 90.0, 120.0, 40.0), Radii::all(8.0), &Paint::Solid(color(7)));
		scene.pop_layer();
	}
	scene
}

/// A list of stripes, higher than any window.
pub fn list() -> std::sync::Arc<Fragment> {
	let mut scene = Scene::new(Rgba8::TRANSPARENT);
	for i in 0..100_u64 {
		let row = Rect::new(0.0, i as f32 * 30.0, 240.0, 26.0);
		scene.fill(row, Radii::all(6.0), &Paint::Solid(color(i * 3)));
	}
	let size = crate::Size::new(240.0, 3000.0);
	std::sync::Arc::new(Fragment {
		id: FragmentId::next(),
		version: 1,
		size,
		origin: crate::Vec2::ZERO,
		scene,
	})
}
