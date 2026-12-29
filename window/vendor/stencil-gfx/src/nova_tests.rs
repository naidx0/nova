//! Nova: tests of what its copy of this crate does in another way.

use std::{cell::Cell, ptr::NonNull, time::Duration};

use objc2::{AllocAnyThread, DefinedClass, Message, define_class, msg_send, rc::Retained};
use objc2_core_foundation::CFRetained;
use objc2_foundation::NSObject;
use objc2_io_surface::IOSurfaceRef;
use objc2_quartz_core::CAMetalLayer;
use stencil_color::{Rgba, Rgba8};
use web_time::Instant;

use crate::{
	BlendMode, Filter, Fragment, FragmentId, GlyphImage, GlyphKey, GlyphSource, Gpu, ImageData,
	ImageFormat, ImageId, ImageRegion, Layer, Paint, PresentationMode, Presented, Radii, Rect,
	Renderer, Sampling, Scene, Surface, canvas::LARGE_AGE, gpu::COPIES,
};

struct NoGlyphs;

impl GlyphSource for NoGlyphs {
	fn rasterize(&mut self, _: GlyphKey) -> Option<GlyphImage> {
		None
	}
}

const MB: u64 = 1 << 20;
const SIZE: [u32; 2] = [900, 640];

/// The next number of a row that is always the same.
fn next(seed: &mut u64, below: u64) -> u64 {
	*seed = seed
		.wrapping_mul(6_364_136_223_846_793_005)
		.wrapping_add(1_442_695_040_888_963_407);
	(*seed >> 33) % below
}

fn color(n: u64) -> Rgba {
	Rgba::from(Rgba8([(n * 73 % 256) as u8, (n * 151 % 256) as u8, (n * 199 % 256) as u8, 255]))
}

/// Squares of these colors, twelve in a row and well inside the window.
fn squares(colors: &[u64]) -> Scene {
	let mut scene = Scene::new(Rgba8::TRANSPARENT);
	for (i, &n) in colors.iter().enumerate() {
		let at = Rect::new((i % 12) as f32 * 70.0 + 5.0, (i / 12) as f32 * 90.0 + 5.0, 40.0, 30.0);
		scene.fill(at, Radii::ZERO, &Paint::Solid(color(n)));
	}
	scene
}

/// Those squares, a part of the window that scrolls, and glass over both while
/// `pane` says where.
fn crowded(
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
fn list() -> std::sync::Arc<Fragment> {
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

define_class!(
	// SAFETY: NSObject has no subclassing requirements, and `View` does not
	// implement `Drop`.
	#[unsafe(super(NSObject))]
	#[ivars = Cell<bool>]
	/// Stands for the view of the layer and for its window at once, which
	/// others can lie over.
	struct View;

	impl View {
		#[unsafe(method_id(window))]
		fn window(&self) -> Retained<Self> {
			self.retain()
		}

		#[unsafe(method(occlusionState))]
		fn occlusion_state(&self) -> usize {
			if self.ivars().get() { 0 } else { 1 << 1 }
		}
	}
);

/// A window's layer with a surface on it, which no screen shows.
struct Window {
	surface: Surface,
	layer:   Retained<CAMetalLayer>,
	view:    Retained<View>,
	size:    [u32; 2],
	scale:   f32,
}

impl Window {
	fn new(gpu: &Gpu) -> Self {
		let layer = CAMetalLayer::new();
		let view = View::alloc().set_ivars(Cell::new(false));
		// SAFETY: NSObject's `init`, and a layer keeps its delegate weakly.
		let view: Retained<View> = unsafe { msg_send![super(view), init] };
		// SAFETY: as above.
		let () = unsafe { msg_send![&*layer, setDelegate: &*view] };
		// SAFETY: a live layer, which the struct drops after the surface.
		let surface =
			unsafe { Surface::from_metal_layer(gpu, NonNull::from(&*layer).cast()) }.unwrap();
		let mut window = Self { surface, layer, view, size: SIZE, scale: 1.0 };
		window.becomes(gpu, SIZE, 1.0);
		window
	}

	/// Of this size in device pixels, on a screen of this scale.
	fn becomes(&mut self, gpu: &Gpu, size: [u32; 2], scale: f32) {
		self.layer.setContentsScale(scale.into());
		self.surface.configure(gpu, size[0], size[1]);
		(self.size, self.scale) = (size, scale);
	}

	/// On another screen, which has the same size and scale.
	fn moves(&mut self) {
		self.surface.reset_backing();
		self
			.surface
			.set_presentation_mode(PresentationMode::AsyncCourier);
	}

	/// Whether others lie over all of it.
	fn hides(&self, all: bool) {
		self.view.ivars().set(all);
	}

	fn draws(&mut self, gpu: &Gpu, renderer: &mut Renderer, scene: &Scene) -> Presented {
		let scale = self.scale;
		renderer.render_surface(gpu, &mut self.surface, scene, &mut NoGlyphs, scale, Rgba::WHITE)
	}

	/// What it shows now.
	fn front(&self) -> CFRetained<IOSurfaceRef> {
		self.surface.settle();
		// SAFETY: nobody changes the sublayers meanwhile.
		let shows = unsafe { self.layer.sublayers() }.unwrap().objectAtIndex(0);
		// SAFETY: as above.
		let contents = unsafe { shows.contents() }.expect("a frame shows");
		// SAFETY: the pool shows IOSurfaces and nothing else.
		unsafe { CFRetained::retain(NonNull::from(&*contents).cast::<IOSurfaceRef>()) }
	}

	/// It shows the same as this scene drawn whole, dot by dot. Returns what
	/// it shows.
	fn is_whole(
		&self,
		gpu: &Gpu,
		whole: &mut Renderer,
		scene: &Scene,
		when: &str,
	) -> CFRetained<IOSurfaceRef> {
		// It keeps nothing of the one before. It is on the same queue, so the
		// surface is done when this is.
		whole.release_side_canvases();
		let ([w, h], scale) = (self.size, self.scale);
		let expected = whole
			.render_to_premul_rgba(gpu, scene, &mut NoGlyphs, self.size, scale, Rgba::WHITE)
			.unwrap();
		let front = self.front();
		assert_eq!([front.width(), front.height()], [w as usize, h as usize], "{when}");
		for y in 0..h as usize {
			for x in 0..w as usize {
				// SAFETY: a texel of the surface that nothing writes now.
				let [b, g, r, a] = unsafe { *texel(&front, x, y) };
				assert_eq!([r, g, b, a], expected[y * w as usize + x].0, "{when}, at {x},{y}");
			}
		}
		front
	}
}

/// The four bytes of a texel. The GPU is done with the surface.
fn texel(surface: &IOSurfaceRef, x: usize, y: usize) -> *mut [u8; 4] {
	assert!(x < surface.width() && y < surface.height());
	let at = y * surface.bytes_per_row() + 4 * x;
	// SAFETY: inside the surface.
	unsafe { surface.base_address().cast::<u8>().add(at).cast().as_ptr() }
}

/// All that a surface holds. The GPU is done with it.
fn dots(surface: &IOSurfaceRef) -> Vec<[u8; 4]> {
	let all = (0..surface.height()).flat_map(|y| (0..surface.width()).map(move |x| (x, y)));
	// SAFETY: a texel of a surface that nothing writes now.
	all.map(|(x, y)| unsafe { *texel(surface, x, y) }).collect()
}

/// Every surface that shows holds the same as one that was drawn whole, however
/// far it was behind: after small changes, large ones, none, frames that were
/// drawn and never shown or given up, another size and another screen. What
/// somebody reads meanwhile stays as it is, also while the next frame is made
/// from it.
#[test]
fn a_surface_brought_up_to_date_shows_the_same_as_a_whole_one() {
	let gpu = Gpu::new().unwrap();
	let mut window = Window::new(&gpu);
	let (mut renderer, mut whole) = (Renderer::new(&gpu), Renderer::new(&gpu));
	let mut colors: Vec<u64> = (0..84).collect();
	let (list, mut scrolled, mut pane) = (list(), 0.0, None);
	let (mut seed, mut frame) = (7, 0);
	let mut held: Vec<(CFRetained<IOSurfaceRef>, Vec<[u8; 4]>, u64)> = vec![];
	for step in 0..160 {
		// A few frames in a row go through several surfaces.
		for _ in 0..=next(&mut seed, 3) {
			let changes = match next(&mut seed, 12) {
				0 => 0,
				1 => 84,
				n => n / 3 + 1,
			};
			for _ in 0..changes {
				colors[next(&mut seed, 84) as usize] = next(&mut seed, 1000);
			}
			match next(&mut seed, 6) {
				0 => scrolled = next(&mut seed, 2400) as f32,
				1 => scrolled += 7.0,
				2 => pane = Some(next(&mut seed, 400) as f32),
				3 => pane = None,
				_ => {},
			}
			let scene = crowded(&colors, &list, scrolled, pane);
			match next(&mut seed, 20) {
				0 | 1 => {
					// Drawn, and the next one is drawn over it.
					renderer.draw(&gpu, &window.surface, &scene, &mut NoGlyphs, 1.0, Rgba::WHITE);
					colors[3] = next(&mut seed, 1000);
				},
				2 => renderer.forget_screen(),
				3 | 4 => {
					// The same canvas draws something else between two frames.
					renderer.render_offscreen(
						&gpu,
						&squares(&[1]),
						&mut NoGlyphs,
						90,
						64,
						1.0,
						Rgba::BLACK,
					);
				},
				5 => window.moves(),
				6 => {
					let size = if window.size == SIZE {
						[860, 700]
					} else {
						SIZE
					};
					window.becomes(&gpu, size, 1.0);
				},
				7 | 8 if frame > 0 => {
					colors[5] = 1000 + frame;
					let scene = crowded(&colors, &list, scrolled, pane);
					window.hides(true);
					assert_eq!(window.draws(&gpu, &mut renderer, &scene), Presented::Hidden);
					window.hides(false);
					colors[6] = 1000 + frame;
				},
				_ => {},
			}
			let scene = crowded(&colors, &list, scrolled, pane);
			let shown = window.draws(&gpu, &mut renderer, &scene);
			assert_eq!(shown, Presented::Shown, "step {step}");
			frame += 1;
			held.retain(|(surface, was, until)| {
				if *until <= frame {
					assert!(dots(surface) == *was, "step {step}: written while somebody read it");
					surface.decrement_use_count();
				}
				*until > frame
			});
			// The system reads some for longer than others: they are further
			// behind when it is their turn.
			if held.len() < 2 && next(&mut seed, 3) == 0 {
				let front = window.is_whole(&gpu, &mut whole, &scene, &format!("held at {step}"));
				front.increment_use_count();
				let was = dots(&front);
				held.push((front, was, frame + 2 + next(&mut seed, 10)));
			}
		}
		let scene = crowded(&colors, &list, scrolled, pane);
		window.is_whole(&gpu, &mut whole, &scene, &format!("step {step}"));
	}
	assert_eq!(gpu.failures(), 0);
}

/// A frame that nobody could see, or that found every surface out, is given up.
/// The next one is drawn whole, in the middle of small changes and where the
/// window has another size, scale or screen since, and the one after that
/// draws only what changed again.
#[test]
fn after_a_frame_that_was_given_up_the_next_is_drawn_whole() {
	let gpu = Gpu::new().unwrap();
	for how in ["as it was", "another size", "another scale", "another screen"] {
		for why in ["nobody sees it", "every surface is out"] {
			let when = format!("{how}, {why}");
			let mut window = Window::new(&gpu);
			let (mut renderer, mut whole) = (Renderer::new(&gpu), Renderer::new(&gpu));
			let mut colors: Vec<u64> = (0..84).collect();
			let mut n = 1000;
			let mut change = |colors: &mut Vec<u64>| {
				n += 1;
				// One that the window shows at every size and scale.
				colors[n as usize % 4] = n;
				squares(colors)
			};
			for _ in 0..4 {
				let scene = change(&mut colors);
				assert_eq!(window.draws(&gpu, &mut renderer, &scene), Presented::Shown);
			}
			match how {
				"another size" => window.becomes(&gpu, [700, 900], 1.0),
				"another scale" => window.becomes(&gpu, SIZE, 2.0),
				"another screen" => window.moves(),
				_ => {},
			}
			if why == "nobody sees it" {
				window.hides(true);
				let scene = change(&mut colors);
				assert_eq!(window.draws(&gpu, &mut renderer, &scene), Presented::Hidden, "{when}");
				window.hides(false);
			} else {
				let mut held = vec![];
				while {
					let scene = change(&mut colors);
					window.draws(&gpu, &mut renderer, &scene) == Presented::Shown
				} {
					let front = window.front();
					front.increment_use_count();
					held.push(front);
					assert!(held.len() < 20, "{when}: there is always one more");
				}
				assert!(held.len() >= 3, "{when}: {} surfaces", held.len());
				held.iter().for_each(|it| _ = it.decrement_use_count());
			}
			let scene = change(&mut colors);
			assert_eq!(window.draws(&gpu, &mut renderer, &scene), Presented::Shown, "{when}");
			assert!(renderer.frame_timings().full_redraw, "{when}");
			window.is_whole(&gpu, &mut whole, &scene, &when);
			let scene = change(&mut colors);
			assert_eq!(window.draws(&gpu, &mut renderer, &scene), Presented::Shown, "{when}");
			assert!(!renderer.frame_timings().full_redraw, "{when}: small changes again");
			window.is_whole(&gpu, &mut whole, &scene, &when);
		}
	}
	assert_eq!(gpu.failures(), 0);
}

/// Red at the left and blue at the right.
fn flag(scene: &mut Scene, at: Rect) {
	let half = Rect::new(at.x, at.y, at.w / 2.0, at.h);
	scene.fill(half, Radii::ZERO, &Paint::Solid(Rgba::from(Rgba8([255, 0, 0, 255]))));
	let half = Rect::new(at.x + at.w / 2.0, at.y, at.w / 2.0, at.h);
	scene.fill(half, Radii::ZERO, &Paint::Solid(Rgba::from(Rgba8([0, 0, 255, 255]))));
}

/// The targets of a Mac are BGRA, and pictures come and go as RGBA. Red stays
/// at the left and blue at the right whatever way they take.
#[test]
fn red_and_blue_change_places_on_no_way() {
	let gpu = Gpu::new().unwrap();
	let mut renderer = Renderer::new(&gpu);
	let all = Rect::new(0.0, 0.0, 80.0, 40.0);
	let is = |left: [u8; 4], right: [u8; 4], way: &str| {
		assert!(left[0] > 200 && left[2] < 60, "{way}: {left:?} at the left");
		assert!(right[2] > 200 && right[0] < 60, "{way}: {right:?} at the right");
	};
	let seen = |renderer: &mut Renderer, scene: &Scene, way: &str| {
		let it = renderer
			.render_to_image(&gpu, scene, &mut NoGlyphs, 80, 40, 1.0, Rgba::WHITE)
			.pixels;
		is(it[20 * 80 + 10].0, it[20 * 80 + 70].0, way);
	};
	let shows = |id: ImageId| {
		let mut scene = Scene::new(Rgba8::TRANSPARENT);
		scene.image(all, Radii::ZERO, id, 1.0, Sampling::default());
		scene
	};
	let mut scene = Scene::new(Rgba8::TRANSPARENT);
	flag(&mut scene, all);
	seen(&mut renderer, &scene, "read back");

	let mut window = Window::new(&gpu);
	let mut large = Scene::new(Rgba8::TRANSPARENT);
	flag(&mut large, Rect::new(0.0, 0.0, SIZE[0] as f32, SIZE[1] as f32));
	assert_eq!(window.draws(&gpu, &mut renderer, &large), Presented::Shown);
	let front = window.is_whole(&gpu, &mut Renderer::new(&gpu), &large, "in a window");
	// SAFETY: texels of the surface that nothing writes now.
	let [left, right] = [100, 800].map(|x| unsafe { *texel(&front, x, 300) });
	let rgba = |[b, g, r, a]: [u8; 4]| [r, g, b, a];
	is(rgba(left), rgba(right), "in a window");

	let size = [80, 40];
	let drawn = renderer.render_to_texture(&gpu, &scene, &mut NoGlyphs, 80, 40, 1.0, Rgba::WHITE);
	seen(&mut renderer, &shows(drawn), "a picture of it");
	let theirs = Renderer::new(&gpu)
		.prepare_image(&gpu, &scene, &mut NoGlyphs, size, 1.0, Rgba::WHITE)
		.unwrap();
	let theirs = renderer.adopt_image(&gpu, theirs).unwrap();
	seen(&mut renderer, &shows(theirs.id()), "a picture that another one made");
	let bytes: Vec<u8> = (0..40 * 80)
		.flat_map(|n| {
			if n % 80 < 40 {
				[255, 0, 0, 255]
			} else {
				[0, 0, 255, 255]
			}
		})
		.collect();
	let given = ImageData { width: 80, height: 40, format: ImageFormat::Rgba8Premul, bytes };
	let id = renderer.upload_image(&gpu, &given);
	seen(&mut renderer, &shows(id), "a picture that was given");
	let mut other = Scene::new(Rgba8::TRANSPARENT);
	other.fill(all, Radii::ZERO, &Paint::Solid(Rgba::WHITE));
	let paper = renderer.render_to_texture(&gpu, &other, &mut NoGlyphs, 80, 40, 1.0, Rgba::WHITE);
	let region = ImageRegion { x: 0, y: 0, width: 80, height: 40 };
	renderer.update_image(&gpu, paper, region, &given.bytes, 320);
	seen(&mut renderer, &shows(paper), "written into a picture of it");

	for blend in [BlendMode::Normal, BlendMode::Multiply] {
		let mut scene = Scene::new(Rgba8::TRANSPARENT);
		scene.fill(all, Radii::ZERO, &Paint::Solid(Rgba::WHITE));
		let mut layer = Layer::new(all);
		layer.opacity = 0.95;
		layer.blend = blend;
		scene.push_layer(layer);
		flag(&mut scene, all);
		scene.pop_layer();
		seen(&mut renderer, &scene, &format!("a layer, {blend:?}"));
	}
	let mut scene = scene;
	let mut glass = Layer::new(all);
	glass.backdrop = vec![Filter::Blur(3.0), Filter::Saturate(1.5), Filter::Brightness(0.95)];
	glass.backdrop_shape = Some((all, Radii::ZERO));
	scene.push_layer(glass);
	scene.pop_layer();
	seen(&mut renderer, &scene, "glass");
}

/// `stencil-model` draws RGBA and nothing else. What others draw is red where
/// they say red, and in the format that they count on.
#[cfg(feature = "custom-gpu")]
#[test]
fn what_others_draw_keeps_the_format_that_they_count_on() {
	use crate::{
		NodeEncode, NodeUpload, RenderNode,
		gpu::{self, Format, Load, PassDesc},
	};

	struct Plain(Rgba);
	impl RenderNode for Plain {
		fn version(&self) -> u64 {
			1
		}

		fn prepare(&self, cx: &mut NodeUpload<'_>) {
			assert_eq!(cx.format, Format::Rgba8);
		}

		fn encode(&self, cx: &mut NodeEncode<'_>, target: &gpu::Texture, _: [u32; 2]) {
			assert_eq!((cx.format, target.format()), (Format::Rgba8, Format::Rgba8));
			drop(
				cx.commands
					.pass(&PassDesc::new("plain", target, Load::Clear(self.0.premultiply()))),
			);
		}
	}
	let gpu = Gpu::new().unwrap();
	let mut scene = Scene::new(Rgba8::TRANSPARENT);
	for (x, color) in [(0.0, [255, 0, 0, 255]), (40.0, [0, 0, 255, 255])] {
		let node: std::sync::Arc<dyn RenderNode> =
			std::sync::Arc::new(Plain(Rgba::from(Rgba8(color))));
		scene.node(Rect::new(x, 0.0, 40.0, 40.0), Radii::ZERO, &node);
	}
	let it =
		Renderer::new(&gpu).render_to_image(&gpu, &scene, &mut NoGlyphs, 80, 40, 1.0, Rgba::WHITE);
	assert_eq!([it.pixels[1610].0, it.pixels[1670].0], [[255, 0, 0, 255], [0, 0, 255, 255]]);
}

/// The GPU has drawn everything it was asked for. On a busy computer it still
/// has the surface of the frame before, and the next one goes into a new one.
fn done(gpu: &Gpu) {
	let scene = squares(&[0]);
	Renderer::new(gpu).render_to_image(gpu, &scene, &mut NoGlyphs, 8, 8, 1.0, Rgba::WHITE);
}

/// Each surface has a mark of its own in a corner that no frame changes. It
/// stays where only the change is drawn and copied, and goes with a frame that
/// draws all.
#[test]
fn a_frame_touches_nothing_but_what_changed() {
	let gpu = Gpu::new().unwrap();
	let mut window = Window::new(&gpu);
	let mut renderer = Renderer::new(&gpu);
	let mut colors: Vec<u64> = (0..84).collect();
	let mut shows = |window: &mut Window, colors: &[u64], clear| {
		let (scene, surface) = (squares(colors), &mut window.surface);
		let shown = renderer.render_surface(&gpu, surface, &scene, &mut NoGlyphs, 1.0, clear);
		assert_eq!(shown, Presented::Shown);
		done(&gpu);
		window.front()
	};
	let corner = [SIZE[0] as usize - 1, SIZE[1] as usize - 1];
	let mut all: Vec<(CFRetained<IOSurfaceRef>, [u8; 4])> = vec![];
	let mut stayed = 0;
	for n in 0..12_u8 {
		colors[usize::from(n % 5)] = 500 + u64::from(n);
		let front = shows(&mut window, &colors, Rgba::WHITE);
		let at = texel(&front, corner[0], corner[1]);
		// SAFETY: a texel of a surface that nobody reads or writes now.
		unsafe {
			if let Some((_, mark)) = all.iter().find(|(it, _)| **it == *front) {
				assert_eq!(*at, *mark, "frame {n} touched the corner");
				stayed += 1;
			} else {
				let from = all.last().map_or([255; 4], |(_, mark)| *mark);
				assert_eq!(*at, from, "frame {n}: a new surface gets everything");
				*at = [n + 1, 2, 3, 4];
				all.push((front, *at));
			}
		}
	}
	assert!(stayed >= 6, "{stayed} of 12 frames went into a surface that was there");
	let front = shows(&mut window, &colors, Rgba::BLACK);
	// SAFETY: as above.
	assert_eq!(unsafe { *texel(&front, corner[0], corner[1]) }, [0, 0, 0, 255], "another ground");
}

/// The window's picture and the one that is drawn on are one.
#[test]
fn a_window_draws_into_the_surface_that_it_shows() {
	let gpu = Gpu::new().unwrap();
	let mut window = Window::new(&gpu);
	let mut renderer = Renderer::new(&gpu);
	for n in 0..4 {
		let scene = squares(&[n]);
		renderer.render_surface(&gpu, &mut window.surface, &scene, &mut NoGlyphs, 1.0, Rgba::WHITE);
		done(&gpu);
	}
	renderer.trim_fragments();
	let timings = renderer.frame_timings();
	assert_eq!((timings.passes, timings.created), (1, 0), "one pass and no target");
	assert_eq!(renderer.memory(0).root.frames, u64::from(SIZE[0] * SIZE[1] * 4));
}

/// The first copy makes the driver of a Mac's chip hold memory for copies, for
/// a second after the last. So what a surface lacks is drawn into it.
#[test]
fn a_surface_gets_what_it_lacks_without_a_copy() {
	let gpu = Gpu::new().unwrap();
	let mut window = Window::new(&gpu);
	let mut renderer = Renderer::new(&gpu);
	let mut colors: Vec<u64> = (0..84).collect();
	let (before, mut behind) = (COPIES.get(), 0);
	for n in 0..12 {
		// Another place each time.
		colors[n * 7] = 500 + n as u64;
		assert_eq!(window.draws(&gpu, &mut renderer, &squares(&colors)), Presented::Shown);
		behind += usize::from(renderer.frame_timings().passes == 2);
		done(&gpu);
	}
	assert!(behind >= 9, "{behind} of 12 frames found a surface that lacked something");
	assert_eq!(COPIES.get() - before, 0, "copies");
}

fn weights(rows: [[f32; 3]; 3], bias: f32) -> Filter {
	let row = |r: [f32; 3], bias| [r[0], r[1], r[2], 0.0, bias];
	Filter::ColorMatrix([row(rows[0], bias), row(rows[1], 0.0), row(rows[2], 0.0), [
		0.0, 0.0, 0.0, 1.0, 0.0,
	]])
}

/// Glass blurs and then weights the colors. It keeps the small picture the blur
/// leaves, and shows the same as one that is blown up first.
#[test]
fn colors_weighted_after_a_blur_need_no_full_size() {
	let gpu = Gpu::new().unwrap();
	// It changes no color that one could see, but has to have the full size.
	let barely = weights([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], 1e-5);
	let draw = |chain: &[Filter]| {
		let mut scene = Scene::new(Rgba8::TRANSPARENT);
		for i in 0..60_u64 {
			let bar = Rect::new(i as f32 * 10.0, 0.0, 10.0, 400.0);
			scene.fill(bar, Radii::ZERO, &Paint::Solid(color(i * 5)));
		}
		scene.fill(Rect::new(0.0, 0.0, 600.0, 90.0), Radii::ZERO, &Paint::Solid(Rgba::WHITE));
		let pane = Rect::new(40.0, 30.0, 500.0, 340.0);
		let mut glass = Layer::new(pane);
		glass.backdrop = chain.to_vec();
		glass.backdrop_shape = Some((pane, Radii::all(16.0)));
		scene.push_layer(glass);
		scene.pop_layer();
		let mut renderer = Renderer::new(&gpu);
		let size = [1200, 800];
		let image =
			renderer.render_to_premul_rgba(&gpu, &scene, &mut NoGlyphs, size, 2.0, Rgba::WHITE);
		(image.unwrap(), renderer.memory(0).scratch.backdrops, renderer.frame_timings().created)
	};
	let nova = [Filter::Blur(18.0), Filter::Saturate(1.5), Filter::Brightness(0.51)];
	let page = [Filter::Blur(24.0), Filter::Brightness(0.66)];
	for (name, chain) in [("glass", &nova[..]), ("glass over a page", &page[..])] {
		let full: Vec<_> = chain.iter().cloned().chain([barely.clone()]).collect();
		let ((small, atlas, made), (reference, full_atlas, full_made)) = (draw(chain), draw(&full));
		assert!(full_atlas > MB, "{name}: the reference has the full size, not {full_atlas}");
		assert!(atlas * 50 < full_atlas, "{name}: keeps {atlas} of {full_atlas} bytes");
		assert!(made < full_made, "{name}: {made} targets, {full_made} with the full size");
		let most = small
			.iter()
			.zip(&reference)
			.flat_map(|(a, b)| a.0.into_iter().zip(b.0))
			.map(|(a, b)| a.abs_diff(b))
			.max();
		assert!(most <= Some(2), "{name}: a color is off by {most:?}");
	}
}

fn part(id: FragmentId, version: u64, high: f32) -> std::sync::Arc<Fragment> {
	let mut scene = Scene::new(Rgba8::TRANSPARENT);
	scene.fill(Rect::new(0.0, 0.0, 800.0, high), Radii::ZERO, &Paint::Solid(color(version)));
	let size = crate::Size::new(800.0, high);
	std::sync::Arc::new(Fragment { id, version, size, origin: crate::Vec2::ZERO, scene })
}

/// A part that was much higher for a moment goes back to the size it has.
#[test]
fn a_part_that_shows_whole_keeps_no_room_it_once_had() {
	let gpu = Gpu::new().unwrap();
	let mut renderer = Renderer::new(&gpu);
	let id = FragmentId::next();
	let mut held = vec![];
	for (n, high) in [96.0, 900.0, 96.0, 96.0, 96.0].into_iter().enumerate() {
		if n == 4 {
			std::thread::sleep(LARGE_AGE);
		}
		let mut scene = Scene::new(Rgba8::TRANSPARENT);
		scene.fragment(Rect::new(0.0, 0.0, 800.0, high), &part(id, n as u64 + 1, high));
		renderer.render_offscreen(&gpu, &scene, &mut NoGlyphs, 900, 1000, 1.0, Rgba::WHITE);
		held.push(renderer.memory(0).shown.frames);
	}
	assert!(held[1] > 8 * held[0], "{held:?}");
	assert!(held[3] < 2 * held[0], "{held:?}");
	assert_eq!(held[4], held[0], "once it stands: {held:?}");
}

/// The picture of a window is little larger than the window. While its size
/// changes it goes in large steps, and once it stands it moves into one that
/// fits, which shows the same.
#[test]
fn the_picture_of_a_window_that_stands_fits_it() {
	let gpu = Gpu::new().unwrap();
	let mut renderer = Renderer::new(&gpu);
	let mut draw = |[w, h]: [u32; 2]| {
		renderer.render_offscreen(&gpu, &squares(&[1, 2, 3]), &mut NoGlyphs, w, h, 1.0, Rgba::WHITE);
		let held = renderer.memory(0).root.frames;
		(held * 100 / u64::from(w * h * 4), renderer.frame_timings(), renderer.offscreen_texels(&gpu))
	};
	assert!(draw([3600, 2182]).0 <= 106, "the first one");
	let sizes = [[2560, 1600], [2572, 1604], [2584, 1608], [2596, 1612]];
	let made: u32 = sizes.into_iter().map(|size| draw(size).1.created).sum();
	assert_eq!(made, 1, "a window that is being resized");
	let size = sizes[3];
	let (loose, _, before) = draw(size);
	assert!(loose > 106, "{loose}");
	std::thread::sleep(LARGE_AGE);
	let (fits, timings, after) = draw(size);
	assert!(fits <= 106, "{fits}");
	assert!(!timings.full_redraw && timings.draws <= 1, "it is copied and not drawn again");
	assert!(before == after, "and shows the same");
	let (still, timings, again) = draw(size);
	assert_eq!((still, timings.created), (fits, 0));
	assert!(again == after);
}

/// Glass that is gone leaves large targets. They go by the clock, also in a
/// window that draws only now and then or not at all.
#[test]
fn large_targets_of_what_is_gone_go_within_a_second_or_two() {
	let gpu = Gpu::new().unwrap();
	let mut renderer = Renderer::new(&gpu);
	let draw = |renderer: &mut Renderer, glass: bool, n: u64| {
		let mut scene = squares(&[n]);
		if glass {
			let pane = Rect::new(40.0, 30.0, 800.0, 600.0);
			let mut layer = Layer::new(pane);
			layer.opacity = 0.5;
			scene.push_layer(layer);
			for i in 0..12 {
				let at = Rect::new(50.0 + i as f32 * 20.0, 50.0, 300.0, 400.0);
				scene.fill(at, Radii::ZERO, &Paint::Solid(color(i)));
			}
			scene.pop_layer();
		}
		let [w, h] = SIZE;
		renderer.render_offscreen(&gpu, &scene, &mut NoGlyphs, w, h, 1.0, Rgba::WHITE);
	};
	let free = |renderer: &Renderer| {
		let held = renderer.memory(0);
		held.root.pool + held.recycler
	};
	draw(&mut renderer, true, 1);
	draw(&mut renderer, true, 2);
	draw(&mut renderer, false, 3);
	assert!(free(&renderer) > MB, "the layer leaves its target");
	let now = Instant::now();
	let tick = Duration::from_millis(1);
	assert!(renderer.trim_pools(now).is_some_and(|due| due <= LARGE_AGE));
	assert!(free(&renderer) > MB, "the next frame may need it");
	renderer.trim_pools(now + LARGE_AGE + tick);
	renderer.trim_spares(now + LARGE_AGE + tick);
	assert_eq!(free(&renderer), 0, "at rest");

	// Frames go on: it goes after a few of them, and not only after thirty.
	draw(&mut renderer, true, 4);
	for n in 5..11 {
		draw(&mut renderer, false, n);
	}
	assert_eq!(renderer.memory(0).root.pool, 0);
	renderer.trim_spares(Instant::now() + LARGE_AGE);
	assert_eq!(free(&renderer), 0, "while frames go on");
}
